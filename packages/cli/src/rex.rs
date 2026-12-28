//! Use Rex's local CLI to identify and split panes. A live block ID alone is insufficient:
//! detached agents can inherit another terminal's environment.
mod agent;

use crate::{
    config::Split,
    failure::{Failure, Kind},
    placement::{Layout, Shown},
    terminal::{self, AccessDenied, Backend, jump},
};
use anyhow::{Context, Result, bail, ensure};
use readback_backend::profile::Profile;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) fn binary() -> Option<PathBuf> {
    terminal::binary("rex")
}

pub(crate) struct Target {
    cli: PathBuf,
    session: String,
    block: String,
    window: String,
    host: String,
    agent: Option<agent::Session>,
    /// How far up the caller's ancestry the pane's process is, when checked.
    depth: Option<usize>,
}

fn call(cli: &Path, block: &str, args: &[&str]) -> Result<Value> {
    let out = Command::new(cli)
        .env("REX_BLOCK", block)
        .args(["--autostart=false", "--timeout=2s"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("Cannot run Rex")?;
    if !out.status.success() {
        if args == ["whoami", "--json"] && terminal::denied(&out.stderr) {
            return Err(AccessDenied(Backend::Rex).into());
        }
        bail!("Rex did not confirm the request");
    }
    serde_json::from_slice(&out.stdout).context("Invalid reply from Rex")
}

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("Missing Rex {key}"))
}

/// Compare the inherited pane with other terminals, without searching for agents.
pub(crate) fn depth() -> Result<usize> {
    let cli = binary().context("Rex is not on PATH")?;
    let id = env::var("REX_BLOCK").context("No Rex pane was specified")?;
    let reply = call(&cli, &id, &["whoami", "--json"])?;
    Target::from_identity(&cli, &reply, None, &id)?
        .depth
        .context("Cannot verify the inherited Rex pane")
}

impl Target {
    pub(crate) fn check() -> Result<()> {
        Self::resolve(None)?.peers().map(|_| ())
    }

    /// An explicit target is a session ID and a block ID.
    pub(crate) fn resolve(explicit: Option<(&str, &str)>) -> Result<Self> {
        let (session, block) = explicit.unzip();
        let cli = binary().context("Rex is not on PATH")?;
        let inherited = env::var("REX_BLOCK").ok();
        let id = block.or(inherited.as_deref()).unwrap_or_default();
        let sessions = agent::sessions();
        ensure!(
            !id.is_empty() || !sessions.is_empty(),
            "No Rex pane was specified"
        );
        let reply =
            call(&cli, id, &["whoami", "--json"]).context("Cannot reach the local Rex server")?;
        if explicit.is_some() || sessions.is_empty() {
            return Self::from_identity(&cli, &reply, session, id);
        }
        // Codex's shared app server inherits both REX_BLOCK and the process
        // ancestry of its first pane. Neither identifies the requesting thread.
        if !sessions.iter().any(agent::Session::is_codex)
            && let Ok(pane) = Self::from_identity(&cli, &reply, None, id)
        {
            return Ok(pane);
        }
        agent::find(&cli, field(&reply, "host_id")?, sessions)
    }

    fn from_identity(cli: &Path, reply: &Value, session: Option<&str>, id: &str) -> Result<Self> {
        ensure!(
            !id.is_empty()
                && reply["block_id"] == id
                && session.is_none_or(|s| reply["session_id"] == s),
            "Rex did not confirm the exact session and pane"
        );
        let mut target = Self {
            cli: cli.into(),
            block: id.into(),
            session: field(reply, "session_id")?.into(),
            window: field(reply, "window_id")?.into(),
            host: field(reply, "host_id")?.into(),
            agent: None,
            depth: None,
        };
        target.depth = target.find_depth()?;
        if session.is_none() && target.depth.is_none() {
            bail!(
                "Cannot verify the inherited Rex pane. Specify --pane rex:SESSION/BLOCK to target a known pane"
            );
        }
        Ok(target)
    }

    /// How far up the caller's ancestry the pane's process is.
    fn find_depth(&self) -> Result<Option<usize>> {
        let process = self.process(&self.block)?;
        let pid = process["child"]["pid"]
            .as_u64()
            .context("The selected Rex terminal is no longer running")?;
        let pid = u32::try_from(pid)?;
        Ok(terminal::ancestors()?.iter().position(|p| *p == pid))
    }

    fn process(&self, id: &str) -> Result<Value> {
        self.block_call(id, "process")
    }

    fn block_call(&self, id: &str, method: &str) -> Result<Value> {
        call(
            &self.cli,
            &self.block,
            &["block", "call", "-s", &self.session, "-b", id, method],
        )
    }

    fn peers(&self) -> Result<BTreeMap<String, String>> {
        let reply = call(
            &self.cli,
            &self.block,
            &["block", "ls", "-s", &self.session, "--json"],
        )?;
        let blocks = reply["blocks"]
            .as_array()
            .context("Missing Rex block list")?;
        let ids: BTreeMap<_, _> = blocks
            .iter()
            .filter(|b| b["host_id"] == self.host && b["placement"] == "placed")
            .filter_map(|b| {
                Some((
                    field(b, "block_id").ok()?.to_owned(),
                    field(b, "window_id").ok()?.to_owned(),
                ))
            })
            .collect();
        ensure!(
            ids.get(&self.block) == Some(&self.window),
            "The Rex anchor is not in the expected window on this host"
        );
        if let Some(session) = &self.agent {
            agent::verify(self, session)?;
        }
        Ok(ids)
    }

    /// Readers in another window must have been opened there by this window.
    /// Labels can be changed and never establish ownership.
    pub(crate) fn present(
        &self,
        prefs: &Split,
        profile: &Profile,
        exe: &Path,
        document: &crate::target::Target,
    ) -> Result<Shown> {
        let path = document.snapshot.path.as_path();
        let readers = terminal::Readers::lock(profile, Backend::Rex.key())?;
        let peers = self.peers()?;
        for (id, origin) in readers.for_file(path) {
            let Some(window) = peers.get(id) else {
                continue;
            };
            if window != &self.window && origin != Some(&self.window) {
                continue;
            }
            let process = self.process(id)?;
            if process["child"]["path"].as_str() != exe.to_str() {
                continue;
            }
            if let Some(slug) = &document.slug {
                let pid = process["child"]["pid"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .context(Failure::new(Kind::App, "Cannot identify the open reader."))?;
                jump::send(&readers.directory, &pid, id, path, slug)?;
            }
            return Ok(Shown::Reused(id.to_owned()));
        }
        let argument = crate::reader::launch_argument(document)?;
        let title = crate::reader::short_path(path);
        let other = readers.others(path).find_map(|(id, origin)| {
            let window = peers.get(id)?;
            if window != &self.window && !prefs.linked_tab(origin, &self.window) {
                return None;
            }
            let process = self.process(id).ok()?;
            (process["child"]["path"].as_str() == exe.to_str()).then_some(id)
        });
        let layout = Layout::choose(Backend::Rex, prefs, self.block.as_str(), other, |id| {
            serde_json::from_value(self.block_call(id, "size").ok()?).ok()
        });
        let percent;
        let label;
        let mut args = match layout {
            Layout::Tab => {
                // The positional window name must never start with an option.
                label = format!("Readback · {title}");
                vec!["window", "new", "-s", &self.session, &label]
            }
            Layout::Pane {
                anchor,
                side,
                ratio,
            } => {
                label = format!("{title} · Readback");
                percent = ratio.to_string();
                vec![
                    "split",
                    "-s",
                    &self.session,
                    "-b",
                    anchor,
                    "--split",
                    side,
                    "--ratio",
                    &percent,
                    "--label",
                    &label,
                ]
            }
        };
        args.extend([
            if prefs.focus {
                "--focus=true"
            } else {
                "--focus=false"
            },
            "--shell=none",
            "--json",
        ]);
        // A reader using a private profile must listen in that same profile.
        let data_dir;
        if profile.isolated {
            data_dir = format!("READBACK_DATA_DIR={}", profile.data_dir.display());
            args.extend(["--env", &data_dir]);
        }
        args.extend([
            "--",
            exe.to_str().context("Invalid executable path")?,
            "read",
            argument.to_str().context("Invalid document path")?,
        ]);
        let reply = call(&self.cli, &self.block, &args)
            .context("Rex did not confirm creation. Check the layout before retrying")?;
        match layout {
            Layout::Pane { anchor, .. } => {
                ensure!(reply["anchor_id"] == anchor, "Unexpected Rex split anchor")
            }
            Layout::Tab => ensure!(
                field(&reply, "window_id")? != self.window,
                "Expected a new Rex tab"
            ),
        }
        let id = reply["block_ids"][0]
            .as_str()
            .filter(|id| !id.is_empty() && !peers.contains_key(*id))
            .context("Missing Rex reader pane ID")?
            .to_owned();
        let origin = layout.origin(&self.window);
        let shown = layout.created(id.clone());
        readers.remember(id, path, origin)?;
        Ok(shown)
    }
}

//! Zellij 0.45 or later through its CLI. It reports no process IDs, so the
//! reader listens on a socket that the handoff names.
use crate::{
    config::Split,
    failure::{Failure, Kind},
    paths,
    placement::{Layout, Shown, Size},
    target,
    terminal::{
        self, AccessDenied, Backend, Readers,
        jump::{self, Name},
    },
};
use anyhow::{Context, Result, bail};
use readback_backend::profile::Profile;
use serde::Deserialize;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

#[derive(Deserialize)]
struct Pane {
    id: u32,
    is_plugin: bool,
    exited: bool,
    tab_id: u32,
    /// The command the pane was opened with, not the one running now.
    terminal_command: Option<String>,
    pane_content_columns: Option<u32>,
    pane_content_rows: Option<u32>,
    #[serde(default)]
    is_fullscreen: bool,
}

/// A pane, and its session when it isn't the current one.
pub(crate) type Explicit<'a> = (Option<&'a str>, u32);

pub(crate) struct Target {
    cli: PathBuf,
    session: String,
    panes: Vec<Pane>,
    pane: u32,
    tab: u32,
    /// How far up the caller's ancestry the pane's process is. Explicit panes have none.
    pub depth: Option<usize>,
}

/// Accept the bare number in ZELLIJ_PANE_ID or the form the CLI prints.
pub(crate) fn pane_id(id: &str) -> Option<u32> {
    let number = id.strip_prefix("terminal_").unwrap_or(id);
    number.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    number.parse().ok()
}

fn message(out: &Output) -> String {
    let error = String::from_utf8_lossy(&out.stderr);
    let line = error.lines().find(|l| !l.trim().is_empty());
    line.unwrap_or("no reason given").trim().to_owned()
}

/// Zellij's server is the parent of every pane's process. Without it among our
/// ancestors, an inherited ZELLIJ_PANE_ID can name any pane.
fn depth() -> Result<Option<usize>> {
    let ancestors = terminal::ancestors()?;
    let ids: Vec<_> = ancestors.iter().map(ToString::to_string).collect();
    let out = Command::new("/bin/ps")
        .args(["-o", "pid=", "-o", "comm=", "-p", &ids.join(",")])
        .output()?;
    let names = String::from_utf8_lossy(&out.stdout);
    let servers: Vec<u32> = names
        .lines()
        .filter_map(|line| line.trim().split_once(' '))
        .filter(|(_, path)| {
            let name = path.rsplit('/').next().unwrap_or_default();
            name.contains("zellij")
        })
        .filter_map(|(pid, _)| pid.parse().ok())
        .collect();
    let server = ancestors.iter().position(|pid| servers.contains(pid));
    Ok(server.and_then(|i| i.checked_sub(1)))
}

impl Target {
    pub(crate) fn resolve(explicit: Option<Explicit<'_>>) -> Result<Self> {
        let cli = terminal::binary("zellij").context("Zellij is not on PATH")?;
        let session = match explicit {
            Some((Some(session), _)) => session.to_owned(),
            _ => env::var("ZELLIJ_SESSION_NAME").context("Not in a Zellij session")?,
        };
        let (pane, depth) = if let Some((_, pane)) = explicit {
            (pane, None)
        } else {
            let depth = depth()?.context(
                "Cannot verify the Zellij pane. Specify --pane zellij:ID to target a known pane",
            )?;
            let id = env::var("ZELLIJ_PANE_ID").ok();
            let id = id.as_deref().and_then(pane_id);
            (id.context("Missing Zellij pane ID")?, Some(depth))
        };
        let mut target = Self {
            cli,
            session,
            panes: Vec::new(),
            pane,
            tab: 0,
            depth,
        };
        let out = target.run(&["action", "list-panes", "--json"])?;
        if !out.status.success() {
            let reason = message(&out);
            // This is also all Zellij says when its socket is blocked, but here
            // the server is our ancestor, so it is running.
            let hidden = depth.is_some() && reason == "There is no active session!";
            if hidden || reason.contains("PermissionDenied") {
                return Err(AccessDenied(Backend::Zellij).into());
            }
            bail!("Zellij did not list its panes: {reason}");
        }
        target.panes = serde_json::from_slice(&out.stdout).context("Invalid reply from Zellij")?;
        target.panes.retain(|p| !p.is_plugin);
        target.tab = target
            .panes
            .iter()
            .find(|p| p.id == pane && !p.exited)
            .with_context(|| format!("No live Zellij pane {pane}"))?
            .tab_id;
        Ok(target)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.cli);
        // Zellij places a new pane beside the one that asked for it.
        command
            .arg(format!("--session={}", self.session))
            .env("ZELLIJ_PANE_ID", self.pane.to_string())
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Result<Output> {
        self.command()
            .args(args)
            .output()
            .context("Cannot run Zellij")
    }

    fn saved_id(&self, pane: u32, name: &Name) -> String {
        format!("zellij:{}:{pane}:{name}", self.session)
    }

    fn reader(&self, saved: &str) -> Option<(&Pane, Name)> {
        let mut fields = saved.rsplitn(3, ':');
        let name = Name::parse(fields.next()?)?;
        let pane = self
            .panes
            .iter()
            .find(|p| self.saved_id(p.id, &name) == saved)?;
        // A new session with the same name can give this ID to another pane.
        let command = pane.terminal_command.as_deref().unwrap_or_default();
        (!pane.exited && command.contains(&name.to_string())).then_some((pane, name))
    }

    /// new-tab prints a tab ID. Find the reader by its unique launch name,
    /// allowing the layout to appear without ever issuing a second launch.
    fn tab_reader(&self, tab: u32, name: &Name) -> Result<u32> {
        let token = format!("{}={name}", Name::VARIABLE);
        for _ in 0..8 {
            let out = self.run(&["action", "list-panes", "--json"])?;
            let panes: Vec<Pane> = serde_json::from_slice(&out.stdout)?;
            if let Some(pane) = panes.iter().find(|p| {
                p.tab_id == tab
                    && !p.is_plugin
                    && !p.exited
                    && p.terminal_command
                        .as_ref()
                        .is_some_and(|cmd| cmd.contains(&token))
            }) {
                return Ok(pane.id);
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        bail!("Cannot identify the reader in Zellij tab {tab}")
    }
}

pub(crate) fn present(
    explicit: Option<Explicit<'_>>,
    prefs: &Split,
    profile: &Profile,
    exe: &Path,
    document: &target::Target,
) -> Result<Shown> {
    let readers = Readers::lock(profile, Backend::Zellij.key())?;
    let target = Target::resolve(explicit)?;
    let path = document.snapshot.path.as_path();
    let origin = target.tab.to_string();
    if let Some((pane, name)) = readers.for_file(path).find_map(|(id, from)| {
        target
            .reader(id)
            .filter(|(p, _)| p.tab_id == target.tab || from == Some(&origin))
    }) {
        if !jump::listening(&readers.directory, &name) {
            return Err(Failure::new(
                Kind::App,
                "Cannot confirm the Zellij reader. Check the pane before retrying.",
            )
            .into());
        }
        let slug = document.slug.as_deref().unwrap_or_default();
        let block = name.to_string();
        jump::send(&readers.directory, &name, &block, path, slug)?;
        return Ok(Shown::Reused(format!("terminal_{}", pane.id)));
    }
    let argument = crate::reader::launch_argument(document)?;
    let name = Name::random()?;
    let other = readers.others(path).find_map(|(saved, from)| {
        let (pane, name) = target.reader(saved)?;
        ((pane.tab_id == target.tab || prefs.linked_tab(from, &origin))
            && jump::listening(&readers.directory, &name))
        .then_some(pane.id)
    });
    let layout = Layout::choose(Backend::Zellij, prefs, target.pane, other, |id| {
        let p = target
            .panes
            .iter()
            .find(|p| p.id == id && !p.is_fullscreen)?;
        Some(Size {
            columns: p.pane_content_columns?,
            rows: p.pane_content_rows?,
        })
    });
    let mut split = target.command();
    let side = match layout {
        Layout::Tab => {
            split.args(["action", "new-tab", "--no-focus", "--close-on-exit"]);
            None
        }
        Layout::Pane { anchor, side, .. } => {
            // Without focus Zellij always opens to the right or below.
            let (direction, moved) = match side {
                "above" => ("down", Some("up")),
                "below" => ("down", None),
                "left" => ("right", Some("left")),
                _ => ("right", None),
            };
            split.env("ZELLIJ_PANE_ID", anchor.to_string()).args([
                "run",
                "--no-focus",
                "--close-on-exit",
                "--direction",
                direction,
            ]);
            moved
        }
    };
    split
        .arg(format!(
            "--name={} · Readback",
            crate::reader::short_path(path)
        ))
        // Zellij has no option for a pane's environment.
        .args(["--", "/usr/bin/env"])
        .arg(format!("{}={name}", Name::VARIABLE));
    if profile.isolated {
        let data = paths::absolute(&profile.data_dir)?;
        let data = data.to_str().context("Invalid profile path")?;
        split.arg(format!("READBACK_DATA_DIR={data}"));
    }
    let out = split
        .arg(exe)
        .arg("read")
        .arg(&argument)
        .output()
        .context("Cannot run Zellij")?;
    if !out.status.success() {
        bail!("Zellij could not open a pane: {}", message(&out));
    }
    let reply = String::from_utf8_lossy(&out.stdout);
    let created = match layout {
        Layout::Tab => {
            let tab = reply
                .trim()
                .parse::<u32>()
                .context("Missing Zellij tab ID")?;
            Some(
                target
                    .tab_reader(tab, &name)
                    .context("Check for a new Zellij tab before retrying")?,
            )
        }
        Layout::Pane { .. } => pane_id(reply.trim()),
    }
    .filter(|id| !target.panes.iter().any(|p| p.id == *id))
    .context("Unexpected Zellij pane. Check the layout before retrying")?;
    let id = format!("terminal_{created}");
    // Neither step can undo a confirmed pane.
    if let Some(side) = side {
        let _ = target.run(&["action", "move-pane", side, "--pane-id", &id]);
    }
    if prefs.focus {
        let _ = target.run(&["action", "focus-pane-id", &id]);
    }
    readers.remember(
        target.saved_id(created, &name),
        path,
        layout.origin(&origin),
    )?;
    Ok(layout.created(id))
}

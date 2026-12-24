//! cmux v2 via the installed CLI, which handles socket discovery and authentication.
//! A surface is a tab within a pane. Never use the currently focused tab as a target.
use crate::{
    config::Split,
    failure::{Failure, Kind},
    paths,
    placement::{Layout, Shown, Size},
    target,
    terminal::{self, AccessDenied, Backend, Readers, jump},
};
use anyhow::{Context, Result, bail, ensure};
use readback_backend::profile::Profile;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use uuid::Uuid;

pub(crate) fn binary() -> Option<PathBuf> {
    // cmux exports its own CLI even when an agent replaces the shell's PATH.
    env::var_os("CMUX_BUNDLED_CLI_PATH")
        .map(PathBuf::from)
        .filter(|p| p.ends_with("cmux") && terminal::executable(p))
        .or_else(|| terminal::binary("cmux"))
}

fn rpc(cli: &Path, method: &str, params: Value) -> Result<Value> {
    let out = Command::new(cli)
        .env("CMUXTERM_CLI_RESPONSE_TIMEOUT_SEC", "3")
        .args(["--json", "rpc", method, &params.to_string()])
        .stdin(Stdio::null())
        .output()
        .context("Cannot run cmux")?;
    if !out.status.success() {
        if method == "system.top" && terminal::denied(&out.stderr) {
            return Err(AccessDenied(Backend::Cmux).into());
        }
        bail!("cmux did not confirm {method}");
    }
    serde_json::from_slice(&out.stdout).context("Invalid reply from cmux")
}

// Request process IDs only. Neither command lines nor terminal contents are needed.
#[derive(Deserialize)]
struct Snapshot {
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct Window {
    workspaces: Vec<Workspace>,
}

#[derive(Deserialize)]
struct Workspace {
    id: Uuid,
    panes: Vec<Pane>,
}

#[derive(Deserialize)]
struct Pane {
    surfaces: Vec<Surface>,
}

#[derive(Deserialize)]
struct Surface {
    id: Uuid,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    top_level_pids: Vec<u32>,
    tty: Option<String>,
    tty_process_pids: Option<Vec<u32>>,
    #[serde(default)]
    cmux_process_pids: Vec<u32>,
}

impl Surface {
    /// How far up the caller's ancestry this terminal's process is, if it owns the caller.
    fn depth(&self, ancestors: &[u32]) -> Option<usize> {
        // A detached process can inherit CMUX_SURFACE_ID and appear as a
        // process root. Corroborate it with the terminal's TTY when reported.
        ancestors.iter().position(|pid| {
            *pid != std::process::id()
                && self.top_level_pids.contains(pid)
                && (self.tty.is_none()
                    || self
                        .tty_process_pids
                        .as_ref()
                        .is_none_or(|pids| pids.contains(pid)))
        })
    }

    fn reader_pid(&self, directory: &Path) -> Result<u32> {
        // A shell wrapper can be the root instead of the reader itself.
        let mut pids = self.top_level_pids.clone();
        pids.extend(&self.cmux_process_pids);
        pids.sort_unstable();
        pids.dedup();
        let mut readers = pids
            .into_iter()
            .filter(|pid| jump::listening(directory, pid));
        readers
            .next()
            .filter(|_| readers.next().is_none())
            .context(Failure::new(
                Kind::App,
                "Cannot confirm the cmux reader. Check the pane before retrying.",
            ))
    }
}

impl Workspace {
    fn terminals(&self) -> impl Iterator<Item = &Surface> {
        self.panes
            .iter()
            .flat_map(|p| &p.surfaces)
            .filter(|s| s.kind == "terminal")
    }
}

/// A cmux tab is a surface inside a pane. Only the selected surface
/// supplies the pane's grid size.
#[derive(Deserialize)]
struct Grid {
    id: Uuid,
    surface_ids: Vec<Uuid>,
    selected_surface_id: Option<Uuid>,
    columns: Option<u32>,
    rows: Option<u32>,
}

pub(crate) struct Target {
    cli: PathBuf,
    workspace: Workspace,
    surface: Uuid,
    /// How far up the caller's ancestry the terminal is. Explicit targets have none.
    pub depth: Option<usize>,
}

fn id(value: &str) -> Result<Uuid> {
    let parsed: Uuid = value.parse().context("Expected a full cmux UUID")?;
    ensure!(
        value.eq_ignore_ascii_case(&parsed.to_string()) && !parsed.is_nil(),
        "Expected a full cmux UUID"
    );
    Ok(parsed)
}

impl Target {
    pub(crate) fn resolve(explicit: Option<(&str, &str)>) -> Result<Self> {
        let cli = binary().context("cmux is not on PATH")?;
        // A relay cannot launch a command in a split. Local PIDs must never
        // be compared with the process table on another machine.
        ensure!(
            !["CMUX_SOCKET_PATH", "CMUX_SOCKET"]
                .iter()
                .any(|key| { env::var(key).is_ok_and(|v| v.contains(':') && !v.starts_with('/')) }),
            "The cmux SSH relay cannot start a reader in a split"
        );
        let (workspace, surface) = match explicit {
            Some((w, s)) => (Some(id(w)?), Some(id(s)?)),
            None => (
                env::var("CMUX_WORKSPACE_ID")
                    .ok()
                    .as_deref()
                    .map(id)
                    .transpose()?,
                env::var("CMUX_SURFACE_ID")
                    .ok()
                    .as_deref()
                    .map(id)
                    .transpose()?,
            ),
        };
        let mut params = json!({"all_windows":true, "include_processes":false});
        if let Some(w) = workspace {
            params["workspace_id"] = json!(w);
        }
        let snapshot: Snapshot = serde_json::from_value(
            rpc(&cli, "system.top", params)
                .context("Cannot inspect the local cmux process tree")?,
        )
        .context("Missing cmux workspace or surface information")?;
        let ancestors = if explicit.is_none() {
            terminal::ancestors()?
        } else {
            Vec::new()
        };
        let mut found = None;
        for ws in snapshot
            .windows
            .into_iter()
            .flat_map(|window| window.workspaces)
        {
            if workspace.is_some_and(|w| w != ws.id) {
                continue;
            }
            let mut anchor = None;
            for tab in ws.terminals() {
                if surface.is_some_and(|s| s != tab.id) {
                    continue;
                }
                let depth = tab.depth(&ancestors);
                if explicit.is_none() && depth.is_none() {
                    continue;
                }
                ensure!(
                    anchor.is_none() && found.is_none(),
                    "Multiple cmux terminals matched this handoff"
                );
                anchor = Some((tab.id, depth));
            }
            if let Some(s) = anchor {
                found = Some((ws, s));
            }
        }
        let (workspace, (surface, depth)) = found.context(
            "Cannot verify the cmux terminal. Specify --pane cmux:WORKSPACE/SURFACE to target a known terminal"
        )?;
        Ok(Self {
            cli,
            workspace,
            surface,
            depth,
        })
    }
}

pub(crate) fn present(
    explicit: Option<(&str, &str)>,
    prefs: &Split,
    profile: &Profile,
    exe: &Path,
    document: &target::Target,
) -> Result<Shown> {
    let readers = Readers::lock(profile, Backend::Cmux.key())?;
    let target = Target::resolve(explicit)?;
    let path = document.snapshot.path.as_path();
    for (recent, _) in readers.for_file(path) {
        let Some(tab) = target
            .workspace
            .terminals()
            .find(|s| s.id.to_string() == recent)
        else {
            continue;
        };
        // A bare process ID or tab name cannot establish that the reader
        // is still showing this document. Require a live acknowledgement.
        jump::send(
            &readers.directory,
            &tab.reader_pid(&readers.directory)?,
            &format!("cmux:{recent}"),
            path,
            document.slug.as_deref().unwrap_or_default(),
        )?;
        return Ok(Shown::Reused(recent.to_owned()));
    }
    let argument = crate::reader::launch_argument(document)?;
    let other = readers.others(path).find_map(|(saved, _)| {
        let s = target
            .workspace
            .terminals()
            .find(|s| s.id.to_string() == saved)?;
        s.reader_pid(&readers.directory).ok().map(|_| s.id)
    });
    let mut reply = rpc(
        &target.cli,
        "pane.list",
        json!({"workspace_id":target.workspace.id}),
    )?;
    ensure!(
        reply["workspace_id"].as_str().and_then(|w| id(w).ok()) == Some(target.workspace.id),
        "Unexpected cmux workspace"
    );
    let grids: Vec<Grid> = serde_json::from_value(reply["panes"].take())?;
    let grid = |surface| {
        grids
            .iter()
            .find(|p| p.surface_ids.contains(&surface) && !p.id.is_nil())
    };
    let agent = grid(target.surface).context("Missing cmux agent pane")?;
    let layout = Layout::choose(Backend::Cmux, prefs, target.surface, other, |anchor| {
        let pane = grid(anchor)?;
        if pane.selected_surface_id != Some(anchor) || (other.is_some() && pane.id == agent.id) {
            return None;
        }
        Some(Size {
            columns: pane.columns?,
            rows: pane.rows?,
        })
    });
    // initial_command replaces the shell. --command / initial_input types
    // into an interactive shell and would leave it open when the reader exits.
    ensure!(
        exe.to_str().is_some() && argument.to_str().is_some(),
        "Invalid executable or document path"
    );
    let command = format!(
        "exec {} read {}",
        paths::quote(exe),
        paths::quote(&argument)
    );
    let mut params = json!({
        "workspace_id": target.workspace.id,
        "type": "terminal", "focus": prefs.focus,
        "initial_command": command,
        "startup_environment": {"READBACK_TERMINAL": "cmux"},
    });
    if profile.isolated {
        params["startup_environment"]["READBACK_DATA_DIR"] = json!(
            paths::absolute(&profile.data_dir)?
                .to_str()
                .context("Invalid profile path")?
        );
    }
    let method = match layout {
        Layout::Tab => {
            let pane = other.and_then(grid).unwrap_or(agent);
            params["pane_id"] = json!(pane.id);
            "surface.create"
        }
        Layout::Pane {
            anchor,
            side,
            ratio,
        } => {
            let (direction, percent) = match side {
                "above" => ("up", ratio),
                "below" => ("down", 100 - ratio),
                "left" => ("left", ratio),
                _ => ("right", 100 - ratio),
            };
            params["surface_id"] = json!(anchor);
            params["direction"] = json!(direction);
            params["initial_divider_position"] = json!(f64::from(percent) / 100.0);
            "surface.split"
        }
    };
    let reply = rpc(&target.cli, method, params)
        .context("cmux did not confirm creation. Check the layout before retrying")?;
    let created: Uuid = serde_json::from_value(reply["surface_id"].clone())
        .context("Missing cmux reader surface. Check the layout before retrying")?;
    ensure!(
        !created.is_nil()
            && !target.workspace.terminals().any(|s| s.id == created)
            && reply["type"] == "terminal"
            && reply["workspace_id"].as_str().and_then(|w| id(w).ok()) == Some(target.workspace.id),
        "Unexpected cmux reader. Check the layout before retrying"
    );
    // Renaming is cosmetic. Its failure cannot undo a confirmed split.
    let _ = rpc(
        &target.cli,
        "tab.action",
        json!({
            "workspace_id": target.workspace.id, "surface_id": created,
            "action":"rename", "title":format!("{} · Readback", crate::reader::short_path(path)),
            "focus":false,
        }),
    );
    readers.remember(created.to_string(), path, None)?;
    Ok(layout.created(created.to_string()))
}

//! Herdr through its socket. A split there can only start a shell. Open the
//! reader directly in a tab of its own, then move that pane beside the agent.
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
use readback_backend::{
    profile::{self, Profile},
    socket::{MAX_REPLY, read_line},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Deserialize)]
struct Pane {
    /// Changes when the pane moves to another workspace. The terminal's ID doesn't.
    pane_id: String,
    terminal_id: String,
    tab_id: String,
    workspace_id: String,
}

#[derive(Deserialize)]
struct Processes {
    /// The pane's own process, even when it isn't a shell.
    shell_pid: Option<u32>,
    #[serde(default)]
    foreground_processes: Vec<Process>,
}

#[derive(Deserialize)]
struct Process {
    argv: Option<Vec<String>>,
}

struct Socket(PathBuf);

impl Socket {
    fn find() -> Result<Self> {
        if let Some(path) = env::var_os("HERDR_SOCKET_PATH") {
            return Ok(Self(path.into()));
        }
        let home = profile::home().context("Set HOME to an absolute path")?;
        Ok(Self(home.join(".config/herdr/herdr.sock")))
    }

    fn connect(&self) -> Result<UnixStream> {
        UnixStream::connect(&self.0).map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied => AccessDenied(Backend::Herdr).into(),
            _ => anyhow::Error::new(error).context("Cannot reach a Herdr server"),
        })
    }

    /// One request per connection. Each reply holds its data under one key.
    fn call<T: DeserializeOwned>(&self, method: &str, params: &Value, key: &str) -> Result<T> {
        let mut stream = self.connect()?;
        let wait = Some(Duration::from_secs(3));
        stream.set_read_timeout(wait)?;
        stream.set_write_timeout(wait)?;
        let request = json!({"id":"readback", "method":method, "params":params});
        writeln!(stream, "{request}")?;
        let reply = read_line(&stream, MAX_REPLY)
            .with_context(|| format!("Herdr did not confirm {method}"))?;
        let mut reply: Value =
            serde_json::from_slice(&reply).context("Invalid reply from Herdr")?;
        if let Some(error) = reply["error"]["message"].as_str() {
            bail!("Herdr refused {method}: {error}");
        }
        serde_json::from_value(reply["result"][key].take())
            .with_context(|| format!("Unexpected Herdr reply to {method}"))
    }

    fn processes(&self, pane: &str) -> Result<Processes> {
        self.call(
            "pane.process_info",
            &json!({"pane_id":pane}),
            "process_info",
        )
    }
}

pub(crate) struct Target {
    socket: Socket,
    pane: Pane,
    /// How far up the caller's ancestry the pane's process is. Explicit panes have none.
    pub depth: Option<usize>,
}

impl Target {
    pub(crate) fn resolve(explicit: Option<&str>) -> Result<Self> {
        let inherited = env::var("HERDR_PANE_ID").ok();
        let id = explicit
            .or(inherited.as_deref())
            .context("Not in a Herdr pane")?;
        let socket = Socket::find()?;
        let process = socket.processes(id)?;
        let depth = if explicit.is_some() {
            None
        } else {
            let depth = terminal::ancestors()?
                .iter()
                .position(|pid| Some(*pid) == process.shell_pid);
            Some(depth.context(
                "Cannot verify the Herdr pane. Specify --pane herdr:ID to target a known pane",
            )?)
        };
        // After a move, Herdr still accepts the old ID and returns the new one.
        let pane = socket.call("pane.get", &json!({"pane_id":id}), "pane")?;
        Ok(Self {
            socket,
            pane,
            depth,
        })
    }

    fn saved(id: &str) -> Option<(&str, Name)> {
        let (terminal, name) = id.strip_prefix("herdr:")?.rsplit_once(':')?;
        Some((terminal, Name::parse(name)?))
    }

    fn other(&self, readers: &Readers, path: &Path, prefs: &Split) -> Result<Option<String>> {
        let mut saved = readers
            .others(path)
            .filter_map(|(id, origin)| Some((Self::saved(id)?, origin)))
            .peekable();
        if saved.peek().is_none() {
            return Ok(None);
        }
        let workspace = json!({"workspace_id": self.pane.workspace_id});
        let panes: Vec<Pane> = self.socket.call("pane.list", &workspace, "panes")?;
        Ok(saved.find_map(|((terminal, name), origin)| {
            let pane = panes.iter().find(|p| {
                (p.tab_id == self.pane.tab_id || prefs.linked_tab(origin, &self.pane.tab_id))
                    && p.terminal_id == terminal
            })?;
            jump::listening(&readers.directory, &name).then(|| pane.pane_id.clone())
        }))
    }

    fn size(&self, id: &str) -> Option<Size> {
        let layout: Value = self
            .socket
            .call("pane.layout", &json!({"pane_id":id}), "layout")
            .ok()?;
        if layout["tab_id"] != self.pane.tab_id || layout["zoomed"] == true {
            return None;
        }
        let pane = layout["panes"]
            .as_array()?
            .iter()
            .find(|p| p["pane_id"] == id)?;
        Some(Size {
            columns: pane["rect"]["width"].as_u64()?.try_into().ok()?,
            rows: pane["rect"]["height"].as_u64()?.try_into().ok()?,
        })
    }

    /// Find a saved reader anywhere in the workspace, since panes are easy to move.
    fn reader(&self, readers: &Readers, path: &Path, exe: &Path) -> Result<Option<(String, Name)>> {
        let saved: Vec<_> = readers
            .for_file(path)
            .filter_map(|(id, _)| Self::saved(id))
            .collect();
        if saved.is_empty() {
            return Ok(None);
        }
        let workspace = json!({"workspace_id":self.pane.workspace_id});
        let panes: Vec<Pane> = self.socket.call("pane.list", &workspace, "panes")?;
        for (terminal, name) in saved {
            let Some(pane) = panes.iter().find(|p| p.terminal_id == terminal) else {
                continue;
            };
            if jump::listening(&readers.directory, &name) {
                return Ok(Some((pane.pane_id.clone(), name)));
            }
            // A restored pane can hold a shell instead. Only a running reader is in doubt.
            let running = self.socket.processes(&pane.pane_id)?.foreground_processes;
            if running
                .iter()
                .filter_map(|p| p.argv.as_ref()?.first())
                .any(|program| Path::new(program) == exe)
            {
                return Err(Failure::new(
                    Kind::App,
                    "Cannot confirm the Herdr reader. Check the pane before retrying.",
                )
                .into());
            }
        }
        Ok(None)
    }

    /// Move a new reader beside the agent. If this fails, it stays open in its own tab.
    fn place(&self, created: &str, anchor: &str, side: &str, ratio: u8) -> Result<bool> {
        let (split, first) = match side {
            "above" => ("down", true),
            "below" => ("down", false),
            "left" => ("right", true),
            _ => ("right", false),
        };
        // Herdr's ratio is the first pane's share.
        let share = if first { ratio } else { 100 - ratio };
        let request = json!({"pane_id":created, "focus":false, "destination":{
            "type":"tab", "tab_id":self.pane.tab_id, "target_pane_id":anchor,
            "split":split, "ratio":f64::from(share) / 100.0,
        }});
        let moved: Value = self.socket.call("pane.move", &request, "move_result")?;
        if moved["changed"] != true {
            return Ok(false);
        }
        // It can only split to the right or below. Swap for the other sides.
        if first {
            let panes = json!({"source_pane_id":anchor, "target_pane_id":created});
            let _ = self.socket.call::<Value>("pane.swap", &panes, "swap");
        }
        Ok(true)
    }
}

pub(crate) fn present(
    explicit: Option<&str>,
    prefs: &Split,
    profile: &Profile,
    exe: &Path,
    document: &target::Target,
) -> Result<Shown> {
    let readers = Readers::lock(profile, Backend::Herdr.key())?;
    let target = Target::resolve(explicit)?;
    let path = document.snapshot.path.as_path();
    if let Some((pane, name)) = target.reader(&readers, path, exe)? {
        let slug = document.slug.as_deref().unwrap_or_default();
        let block = name.to_string();
        jump::send(&readers.directory, &name, &block, path, slug)?;
        return Ok(Shown::Reused(pane));
    }
    let argument = crate::reader::launch_argument(document)?;
    let other = target.other(&readers, path, prefs)?;
    let layout = Layout::choose(
        Backend::Herdr,
        prefs,
        target.pane.pane_id.as_str(),
        other.as_deref(),
        |id| target.size(id),
    );
    let name = Name::random()?;
    let mut environment = json!({(Name::VARIABLE): name.to_string()});
    if profile.isolated {
        let data = paths::absolute(&profile.data_dir)?;
        environment["READBACK_DATA_DIR"] = json!(data.to_str().context("Invalid profile path")?);
    }
    let title = format!("{} · Readback", crate::reader::short_path(path));
    let root = json!({
        "type":"pane", "label":title,
        "env":environment, "command":[
            exe.to_str().context("Invalid executable path")?, "read",
            argument.to_str().context("Invalid document path")?,
        ],
    });
    let reply: Value = target
        .socket
        .call(
            "layout.apply",
            &json!({"workspace_id":target.pane.workspace_id, "tab_label":title,
                "focus":false, "root":root}),
            "layout",
        )
        .context("Check for a new tab before retrying")?;
    let created: Pane = reply["root"]["pane_id"]
        .as_str()
        .context("Missing Herdr reader pane")
        .and_then(|id| {
            target
                .socket
                .call("pane.get", &json!({"pane_id":id}), "pane")
        })
        .context("Check for a new tab before retrying")?;
    let placed = match layout {
        Layout::Tab => false,
        Layout::Pane {
            anchor,
            side,
            ratio,
        } => target
            .place(&created.pane_id, anchor, side, ratio)
            .unwrap_or(false),
    };
    if prefs.focus {
        let pane = json!({"pane_id":created.pane_id});
        let _ = target.socket.call::<Pane>("pane.focus", &pane, "pane");
    }
    readers.remember(
        format!("herdr:{}:{name}", created.terminal_id),
        path,
        (!placed).then_some(target.pane.tab_id),
    )?;
    Ok(if placed {
        Shown::Pane(created.pane_id)
    } else {
        Shown::Tab(created.pane_id)
    })
}

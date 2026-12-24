//! What a handoff and the reader both need from tmux. Pane IDs repeat across
//! servers, so a saved ID also names the server's socket and process.
use super::binary;
use anyhow::{Context, Result};
use std::{
    env,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

pub(crate) struct Tmux {
    cli: PathBuf,
    /// Without one, tmux uses its default socket.
    socket: Option<String>,
}

/// The `socket,process` and session parts of TMUX. A socket path can contain commas.
fn server() -> Option<String> {
    let value = env::var("TMUX").ok()?;
    let (server, _session) = value.rsplit_once(',')?;
    Some(server.to_owned())
}

pub(crate) fn saved_id(server: &str, pane: &str) -> String {
    format!("tmux:{server}:{pane}")
}

/// The pane tmux started this process in.
pub(super) fn own_id() -> Option<String> {
    Some(saved_id(&server()?, &env::var("TMUX_PANE").ok()?))
}

impl Tmux {
    pub(crate) fn find() -> Result<Self> {
        let server = server();
        let socket = server.as_deref().and_then(|s| s.rsplit_once(','));
        Ok(Self {
            cli: binary("tmux").context("tmux is not on PATH")?,
            socket: socket.map(|(path, _)| path.to_owned()),
        })
    }

    /// Only for a process that inherited a tmux server.
    pub(crate) fn inherited() -> Option<Self> {
        Self::find().ok().filter(|tmux| tmux.socket.is_some())
    }

    pub(crate) fn command(&self) -> Command {
        let mut command = Command::new(&self.cli);
        // Without -u, tmux replaces non-ASCII output in a plain C locale.
        command.arg("-u").stdin(Stdio::null());
        if let Some(socket) = &self.socket {
            command.args(["-S", socket]);
        }
        command
    }

    /// Copy through tmux to the terminal showing it. By default tmux ignores
    /// OSC 52 from a program in a pane, but sends its own.
    pub(crate) fn copy(&self, text: &str) -> Result<()> {
        let mut child = self
            .command()
            .args(["load-buffer", "-w", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let written = child
            .stdin
            .take()
            .map(|mut input| input.write_all(text.as_bytes()));
        child.wait()?;
        Ok(written.transpose().map(|_| ())?)
    }
}

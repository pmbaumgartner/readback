//! Common handoff machinery. Keep each terminal's pane identities and state separate.
pub(crate) mod jump;
pub(crate) mod tmux;

use anyhow::{Context, Result, ensure};
use readback_backend::{files, profile::Profile};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

/// A terminal that can open a reader beside an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    Tmux,
    Zellij,
    Herdr,
    Cmux,
    Rex,
}

impl Backend {
    pub(crate) const ALL: [Self; 5] =
        [Self::Tmux, Self::Zellij, Self::Herdr, Self::Cmux, Self::Rex];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Zellij => "Zellij",
            Self::Herdr => "Herdr",
            Self::Rex => "Rex",
            Self::Tmux | Self::Cmux => self.key(),
        }
    }

    /// Names the settings table, the saved readers and the terminal in JSON.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Tmux => "tmux",
            Self::Zellij => "zellij",
            Self::Herdr => "herdr",
            Self::Cmux => "cmux",
            Self::Rex => "rex",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backend| backend.key() == key)
    }

    /// Set inside this terminal, and inherited by anything started there.
    pub(crate) fn variable(self) -> &'static str {
        match self {
            Self::Tmux => "TMUX",
            Self::Zellij => "ZELLIJ_PANE_ID",
            Self::Herdr => "HERDR_PANE_ID",
            Self::Cmux => "CMUX_SURFACE_ID",
            Self::Rex => "REX_BLOCK",
        }
    }
}

/// Safe to retry with access, because only a read-only call was denied.
#[derive(Debug, thiserror::Error)]
#[error("Permission denied connecting to {}. No split was attempted.", .0.name())]
pub(crate) struct AccessDenied(pub Backend);

pub(crate) fn denied(stderr: &[u8]) -> bool {
    let error = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    error.contains("operation not permitted") || error.contains("permission denied")
}

pub(crate) fn binary(name: &str) -> Option<PathBuf> {
    crate::paths::on_path(name)
        .into_iter()
        .find(|p| executable(p))
}

pub(crate) fn executable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

// Works for shells, nested commands and tool processes without a controlling TTY.
// Only read process IDs, never command lines or other users' terminal contents.
// The caller comes first, then each parent in turn.
pub(crate) fn ancestors() -> Result<Vec<u32>> {
    let output = Command::new("/bin/ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output()?;
    ensure!(output.status.success(), "Cannot check process ancestry");
    let parents: std::collections::BTreeMap<u32, u32> = std::str::from_utf8(&output.stdout)?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect();
    let mut ids = Vec::new();
    let mut child = std::process::id();
    for _ in 0..parents.len() {
        if child <= 1 {
            break;
        }
        ids.push(child);
        let Some(parent) = parents.get(&child) else {
            break;
        };
        child = *parent;
    }
    Ok(ids)
}

// Older registries have just the ID and the file. Only readers opened in a
// separate tab need a link back to the window that requested them.
#[derive(Deserialize, Serialize)]
struct Record(
    String,
    PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")] Option<String>,
);

/// Hold the lock across discovery, creation and the atomic registry update.
pub(crate) struct Readers {
    _lock: fs::File,
    pub directory: PathBuf,
    state: PathBuf,
    recent: Vec<Record>,
}

impl Readers {
    pub(crate) fn lock(profile: &Profile, backend: &str) -> Result<Self> {
        let directory = profile.data_dir.join("terminal");
        fs::create_dir_all(&directory)?;
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(directory.join(format!("{backend}.lock")))?;
        lock.try_lock()
            .context("Another Readback handoff is in progress")?;
        let state = directory.join(format!("{backend}.json"));
        let recent = match fs::read(&state) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            _lock: lock,
            directory,
            state,
            recent,
        })
    }

    pub(crate) fn for_file(&self, path: &Path) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.recent
            .iter()
            .filter(move |Record(_, file, _)| file == path)
            .map(|Record(id, _, origin)| (id.as_str(), origin.as_deref()))
    }

    /// Candidates only. Each terminal must verify that the reader still lives
    /// in the agent's layout before using it as a split target.
    pub(crate) fn others(&self, path: &Path) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.recent
            .iter()
            .filter(move |Record(_, file, _)| file != path)
            .map(|Record(id, _, origin)| (id.as_str(), origin.as_deref()))
    }

    pub(crate) fn remember(
        mut self,
        id: String,
        path: &Path,
        origin: Option<String>,
    ) -> Result<()> {
        self.recent.retain(|record| record.0 != id);
        self.recent.insert(0, Record(id, path.to_owned(), origin));
        self.recent.truncate(64);
        files::write_atomic(
            &self.state,
            &serde_json::to_vec(&self.recent)?,
            fs::Permissions::from_mode(0o600),
        )
        .context("A reader was created but Readback could not remember it. Check the layout before retrying")
    }
}

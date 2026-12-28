//! Personal instruction files and the exact text Readback owns inside them.
use anyhow::{Context, Result, ensure};
use readback_backend::{files, profile};
use std::{
    env, fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

const START: &str = "<!-- readback:start -->";
const END: &str = "<!-- readback:end -->";
pub(crate) const GUIDANCE: &str = "## Document review\n\nWhen presenting a plan, proposal, specification or draft for my review, save it as a Markdown file and use the Readback skill to hand it to me with `readback handoff <path>`. Do not use Readback for ordinary repository edits or short conversational answers. Closing a reader is never approval.";

// Only an exact copy of the previous block is safe to update or remove.
const PREVIOUS_GUIDANCE: &str = "## Document review\n\nWhen presenting a plan, proposal, specification or draft for my review, save it as a Markdown file and use the Readback skill to hand it to me with `readback handoff <path>`. Skip ordinary repository edits and short conversational answers. Closing a reader is never approval.";

/// Lets Codex run one command outside its sandbox, which blocks terminal sockets.
pub(crate) const CODEX_RULE: &str = "# Opening a Readback pane needs your terminal's socket, which the sandbox blocks.\nprefix_rule(pattern=[\"readback\", \"handoff\"], decision=\"allow\")\n";

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Agent {
    Codex,
    Claude,
    Other,
}

pub(crate) const SUPPORTED: [Agent; 2] = [Agent::Codex, Agent::Claude];

pub(crate) fn home() -> Result<PathBuf> {
    profile::home()
        .filter(|p| p.is_absolute())
        .context("An absolute HOME is required for agent setup")
}

impl Agent {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Other => "Other (shared skill only)",
        }
    }

    /// Names the agent in `setup --agent` and in JSON.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Other => "other",
        }
    }

    pub(crate) fn root(self) -> Result<PathBuf> {
        let (key, default) = match self {
            Self::Codex => ("CODEX_HOME", ".codex"),
            Self::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
            Self::Other => return Ok(home()?.join(".agents")),
        };
        if let Some(value) = env::var_os(key).filter(|p| !p.is_empty()) {
            let path = PathBuf::from(value);
            ensure!(path.is_absolute(), "{key} must be an absolute path");
            return Ok(path);
        }
        Ok(home()?.join(default))
    }

    pub(crate) fn skills(self) -> Result<PathBuf> {
        if self == Self::Claude {
            Ok(self.root()?.join("skills"))
        } else {
            Ok(home()?.join(".agents/skills"))
        }
    }

    pub(crate) fn detected(self) -> bool {
        let exe = match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Other => return false,
        };
        self.root().is_ok_and(|p| p.is_dir())
            || crate::paths::on_path(exe).iter().any(|p| p.is_file())
    }

    pub(crate) fn instruction(self) -> Result<Instruction> {
        let root = self.root()?;
        let (path, shadowed) = match self {
            Self::Codex => {
                let override_path = root.join("AGENTS.override.md");
                let shadowed = match fs::read_to_string(&override_path) {
                    Ok(text) => !text.trim().is_empty(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                    Err(e) => {
                        return Err(e)
                            .with_context(|| format!("Cannot check {}", override_path.display()));
                    }
                };
                (root.join("AGENTS.md"), shadowed)
            }
            Self::Claude => (root.join("rules/readback.md"), false),
            Self::Other => anyhow::bail!("Use the shared instruction snippet for other agents"),
        };
        let linked = path.is_symlink();
        let old = if linked { None } else { read(&path)? };
        let text = old.as_deref().unwrap_or_default();
        let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let block = |guidance: &str| format!("{START}\n{guidance}\n{END}\n").replace('\n', nl);
        let section = block(GUIDANCE);
        let previous = block(PREVIOUS_GUIDANCE);
        let single = text.matches(START).count() == 1 && text.matches(END).count() == 1;
        let status = if linked {
            "symlink"
        } else if single && text.contains(&section) {
            "current"
        } else if single && text.contains(&previous) {
            "outdated"
        } else if text.contains(START) || text.contains(END) {
            "modified"
        } else if (self == Self::Claude && old.is_some())
            || text.to_ascii_lowercase().contains("readback handoff")
        {
            "conflict"
        } else {
            "missing"
        };
        Ok(Instruction {
            path,
            status,
            shadowed,
            old,
            section,
            previous,
        })
    }
}

pub(crate) struct Instruction {
    pub path: PathBuf,
    pub status: &'static str,
    pub shadowed: bool,
    old: Option<String>,
    section: String,
    previous: String,
}

impl Instruction {
    pub(crate) fn plan(&self, remove: bool) -> Option<Edit> {
        let text = self.old.as_deref().unwrap_or_default();
        let gap = if self.section.contains("\r\n") {
            "\r\n\r\n"
        } else {
            "\n\n"
        };
        let new = match (self.status, remove) {
            ("missing", false) if !self.shadowed => Some(if self.old.is_none() {
                self.section.clone()
            } else {
                format!("{text}{gap}{}", self.section)
            }),
            ("outdated", false) if !self.shadowed => {
                Some(text.replacen(&self.previous, &self.section, 1))
            }
            ("current" | "outdated", true) => {
                let (before, after) = text
                    .split_once(&self.section)
                    .or_else(|| text.split_once(&self.previous))?;
                // The separator belongs to us only when we appended the block.
                // Keep a pre-existing empty file, or a gap before newer content.
                if before.is_empty() && after.is_empty() {
                    None
                } else if after.is_empty() {
                    Some(before.strip_suffix(gap).unwrap_or(before).to_owned())
                } else {
                    Some(format!("{before}{after}"))
                }
            }
            _ => return None,
        };
        Some(Edit {
            path: self.path.clone(),
            old: self.old.clone(),
            new,
        })
    }
}

/// Readback's own file in Codex's rules directory. Only an exact copy is ours.
pub(crate) struct CodexRule {
    pub path: PathBuf,
    pub status: &'static str,
}

impl CodexRule {
    pub(crate) fn find() -> Result<Self> {
        let path = Agent::Codex.root()?.join("rules/readback.rules");
        let status = if path.is_symlink() {
            "symlink"
        } else {
            match read(&path)?.as_deref() {
                None => "missing",
                Some(CODEX_RULE) => "current",
                Some(_) => "modified",
            }
        };
        Ok(Self { path, status })
    }

    pub(crate) fn plan(&self, remove: bool) -> Option<Edit> {
        let text = || Some(CODEX_RULE.to_owned());
        let (old, new) = match (self.status, remove) {
            ("missing", false) => (None, text()),
            ("current", true) => (text(), None),
            _ => return None,
        };
        Some(Edit {
            path: self.path.clone(),
            old,
            new,
        })
    }
}

/// An edit is approved against specific contents. Recheck after an interactive
/// prompt so that a concurrent edit cannot be silently discarded.
pub(crate) struct Edit {
    pub path: PathBuf,
    pub old: Option<String>,
    pub new: Option<String>,
}

pub(crate) fn read(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(m) => ensure!(
            m.is_file(),
            "Refusing to edit a symlink or non-file: {}",
            path.display()
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("Cannot inspect {}", path.display())),
    }
    fs::read_to_string(path)
        .map(Some)
        .with_context(|| format!("Cannot read {}", path.display()))
}

impl Edit {
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(
            read(&self.path)? == self.old,
            "{} changed during setup. Rerun setup.",
            self.path.display()
        );
        Ok(())
    }

    pub(crate) fn apply(&self) -> Result<()> {
        self.check()?;
        if self.old == self.new {
            return Ok(());
        }
        if let Some(text) = &self.new {
            let permissions = if self.old.is_some() {
                fs::metadata(&self.path)?.permissions()
            } else {
                fs::Permissions::from_mode(0o600)
            };
            fs::create_dir_all(self.path.parent().context("Missing file directory")?)?;
            files::write_atomic(&self.path, text.as_bytes(), permissions)
                .with_context(|| format!("Cannot write {}", self.path.display()))?;
        } else {
            fs::remove_file(&self.path)
                .with_context(|| format!("Cannot remove {}", self.path.display()))?;
        }
        Ok(())
    }
}

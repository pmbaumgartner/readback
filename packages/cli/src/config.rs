//! User-edited preferences. Never read configuration from the project.
use crate::{
    failure::{Failure, Kind},
    terminal::Backend,
};
use anyhow::{Context, Result, ensure};
use readback_backend::profile::{self, Profile};
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Viewer {
    Desktop,
    #[default]
    Terminal,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub handoff: Handoff,
    pub terminal: Terminal,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Handoff {
    pub viewer: Viewer,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Terminal {
    pub theme: Option<ThemeChoice>,
    pub rex: Split,
    pub cmux: Split,
    pub tmux: Split,
    /// Zellij divides the space itself and ignores the ratio.
    pub zellij: Split,
    pub herdr: Split,
}

impl Terminal {
    pub(crate) fn split(&self, backend: Backend) -> &Split {
        match backend {
            Backend::Tmux => &self.tmux,
            Backend::Zellij => &self.zellij,
            Backend::Herdr => &self.herdr,
            Backend::Cmux => &self.cmux,
            Backend::Rex => &self.rex,
        }
    }

    pub(crate) fn split_mut(&mut self, backend: Backend) -> &mut Split {
        match backend {
            Backend::Tmux => &mut self.tmux,
            Backend::Zellij => &mut self.zellij,
            Backend::Herdr => &mut self.herdr,
            Backend::Cmux => &mut self.cmux,
            Backend::Rex => &mut self.rex,
        }
    }
}

/// A request for a theme. The reader resolves System separately for each pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ThemeChoice {
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Additional {
    #[default]
    Tab,
    Stack,
}

impl Additional {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::Stack => "stack",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Split {
    pub enabled: bool,
    pub split: String,
    pub ratio: u8,
    pub focus: bool,
    pub additional: Additional,
}

impl Split {
    /// A reader in a separate tab still counts for the tab preference, but
    /// must never become the anchor for a stack in the agent's tab.
    pub(crate) fn linked_tab(&self, origin: Option<&str>, window: &str) -> bool {
        self.additional == Additional::Tab && origin == Some(window)
    }
}

impl Default for Split {
    fn default() -> Self {
        Self {
            enabled: false,
            split: "right".into(),
            ratio: 50,
            focus: false,
            additional: Additional::default(),
        }
    }
}

/// A settings file that can't be read or understood, whatever the cause.
pub(crate) fn unusable(path: &Path) -> Failure {
    Failure::new(Kind::Config, format!("Cannot load {}", path.display()))
}

pub(crate) fn path(profile: &Profile) -> Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            profile::home()
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .with_context(|| {
            Failure::new(
                Kind::Config,
                "Set HOME or XDG_CONFIG_HOME to an absolute path",
            )
        })?;
    Ok(root.join(profile.kind.slug()).join("config.toml"))
}

impl Config {
    pub(crate) fn parse(text: &str) -> Result<Self> {
        let config: Self = toml_edit::de::from_str(text)?;
        for backend in Backend::ALL {
            let name = backend.key();
            let prefs = config.terminal.split(backend);
            let min = if backend == Backend::Rex { 1 } else { 10 };
            ensure!(
                matches!(prefs.split.as_str(), "right" | "left" | "above" | "below"),
                "terminal.{name}.split must be right, left, above or below"
            );
            let max = 100 - min;
            ensure!(
                (min..=max).contains(&prefs.ratio),
                "terminal.{name}.ratio must be between {min} and {max}"
            );
        }
        Ok(config)
    }

    pub(crate) fn load(profile: &Profile) -> Result<Self> {
        let path = path(profile)?;
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
        .with_context(|| unusable(&path))
    }
}

impl Viewer {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Terminal => "terminal",
        }
    }
}

/// Change only the settings setup owns, retaining comments and other tables.
pub(crate) fn update(source: &str, viewer: Viewer, prefs: &Terminal) -> Result<String> {
    use toml_edit::{DocumentMut, Item, Table, TableLike, Value};
    fn table<'a>(parent: &'a mut dyn TableLike, key: &str) -> Result<&'a mut dyn TableLike> {
        let mut table = Table::new();
        table.set_implicit(true);
        parent
            .entry(key)
            .or_insert(Item::Table(table))
            .as_table_like_mut()
            .context("Expected a settings table")
    }
    fn set(parent: &mut dyn TableLike, key: &str, mut value: Value) {
        if let Some(old) = parent.get(key).and_then(Item::as_value) {
            if old.as_str().is_some() && old.as_str() == value.as_str()
                || old.as_bool().is_some() && old.as_bool() == value.as_bool()
            {
                return;
            }
            *value.decor_mut() = old.decor().clone();
        }
        parent.insert(key, Item::Value(value));
    }

    let mut doc = source.parse::<DocumentMut>()?;
    set(
        table(doc.as_table_mut(), "handoff")?,
        "viewer",
        viewer.name().into(),
    );
    let terminal = table(doc.as_table_mut(), "terminal")?;
    for backend in Backend::ALL {
        let (name, split) = (backend.key(), prefs.split(backend));
        if !split.enabled && !terminal.contains_key(name) {
            continue;
        }
        let settings = table(terminal, name)?;
        set(settings, "enabled", split.enabled.into());
        for (key, value) in [
            ("split", Value::from(split.split.as_str())),
            ("ratio", i64::from(split.ratio).into()),
            ("focus", split.focus.into()),
            ("additional", Value::from(split.additional.name())),
        ] {
            settings.entry(key).or_insert(Item::Value(value));
        }
    }
    let updated = doc.to_string();
    Config::parse(&updated)?;
    Ok(updated)
}

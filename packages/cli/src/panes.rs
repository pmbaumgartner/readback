//! Choose the terminal that opens a reader. Each one verifies its own panes.
use crate::{
    cmux,
    config::Terminal,
    herdr,
    placement::Shown,
    rex, target,
    terminal::{self, AccessDenied, Backend},
    tmux, zellij,
};
use anyhow::{Context, Result};
use readback_backend::profile::Profile;
use std::path::{Path, PathBuf};

/// A backend, with the exact pane when the caller named one.
#[derive(Clone)]
pub(crate) enum Choice {
    Tmux(Option<String>),
    Zellij(Option<(Option<String>, u32)>),
    Herdr(Option<String>),
    /// The workspace and its surface.
    Cmux(Option<(String, String)>),
    /// The session and its block.
    Rex(Option<(String, String)>),
}

impl From<Backend> for Choice {
    fn from(backend: Backend) -> Self {
        match backend {
            Backend::Tmux => Self::Tmux(None),
            Backend::Zellij => Self::Zellij(None),
            Backend::Herdr => Self::Herdr(None),
            Backend::Cmux => Self::Cmux(None),
            Backend::Rex => Self::Rex(None),
        }
    }
}

impl Choice {
    pub(crate) fn backend(&self) -> Backend {
        match self {
            Self::Tmux(_) => Backend::Tmux,
            Self::Zellij(_) => Backend::Zellij,
            Self::Herdr(_) => Backend::Herdr,
            Self::Cmux(_) => Backend::Cmux,
            Self::Rex(_) => Backend::Rex,
        }
    }

    pub(crate) fn present(
        &self,
        prefs: &Terminal,
        profile: &Profile,
        exe: &Path,
        document: &target::Target,
    ) -> Result<Shown> {
        fn ids((container, pane): &(String, String)) -> (&str, &str) {
            (container, pane)
        }
        let split = prefs.split(self.backend());
        match self {
            Self::Tmux(pane) => tmux::present(pane.as_deref(), split, profile, exe, document),
            Self::Zellij(pane) => {
                let pane = pane.as_ref().map(|(session, id)| (session.as_deref(), *id));
                zellij::present(pane, split, profile, exe, document)
            }
            Self::Herdr(pane) => herdr::present(pane.as_deref(), split, profile, exe, document),
            Self::Cmux(pane) => {
                cmux::present(pane.as_ref().map(ids), split, profile, exe, document)
            }
            Self::Rex(pane) => {
                rex::Target::resolve(pane.as_ref().map(ids))?.present(split, profile, exe, document)
            }
        }
    }
}

pub(crate) fn binary(backend: Backend) -> Option<PathBuf> {
    match backend {
        Backend::Tmux | Backend::Zellij | Backend::Herdr => terminal::binary(backend.key()),
        Backend::Cmux => cmux::binary(),
        Backend::Rex => rex::binary(),
    }
}

/// Whether a handoff from here would find its pane. This never opens one.
pub(crate) fn check(backend: Backend) -> Result<()> {
    match backend {
        Backend::Tmux => tmux::Target::resolve(None).map(|_| ()),
        Backend::Zellij => zellij::Target::resolve(None).map(|_| ()),
        Backend::Herdr => herdr::Target::resolve(None).map(|_| ()),
        Backend::Cmux => cmux::Target::resolve(None).map(|_| ()),
        Backend::Rex => rex::Target::check(),
    }
}

fn depth(backend: Backend) -> Result<usize> {
    match backend {
        Backend::Tmux => tmux::Target::resolve(None)?.depth,
        Backend::Zellij => zellij::Target::resolve(None)?.depth,
        Backend::Herdr => herdr::Target::resolve(None)?.depth,
        Backend::Cmux => cmux::Target::resolve(None)?.depth,
        Backend::Rex => Some(rex::depth()?),
    }
    .context("No owning pane")
}

/// Panes inherit variables from the terminal around them, so an ID alone can
/// name an outer pane. Prefer the pane whose process is the nearest ancestor.
pub(crate) fn innermost(prefs: &Terminal) -> Option<Backend> {
    let enabled: Vec<_> = Backend::ALL
        .into_iter()
        .filter(|b| prefs.split(*b).enabled)
        .collect();
    if enabled.len() < 2 {
        return enabled.first().copied();
    }
    let found: Vec<_> = enabled.iter().map(|b| (*b, depth(*b))).collect();
    let nearest = found
        .iter()
        .filter_map(|(b, depth)| Some((depth.as_ref().ok()?, *b)))
        .min_by_key(|(depth, _)| **depth);
    if let Some((_, backend)) = nearest {
        return Some(backend);
    }
    // A sandbox can hide the owning pane. Report that so the agent can ask for
    // access, but only for a terminal this process has a sign of being in.
    let inherited = |b: Backend| std::env::var_os(b.variable()).is_some();
    found
        .iter()
        .find(|(b, depth)| inherited(*b) && depth.as_ref().is_err_and(|e| e.is::<AccessDenied>()))
        .map(|(b, _)| *b)
        // Rex can still find a detached agent by its session.
        .or_else(|| {
            enabled
                .iter()
                .copied()
                .find(|b| *b == Backend::Cmux && inherited(*b))
        })
        .or_else(|| enabled.iter().copied().find(|b| *b == Backend::Rex))
        .or_else(|| enabled.first().copied())
}

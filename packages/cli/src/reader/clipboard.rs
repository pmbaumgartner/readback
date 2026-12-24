//! Copy to the clipboard of the terminal showing the reader, even over SSH.
use crate::terminal::tmux::Tmux;
use crossterm::{clipboard::CopyToClipboard, execute};
use std::io;

/// Without a multiplexer, only OSC 52.
#[derive(Default)]
pub(super) struct Clipboard {
    tmux: Option<Tmux>,
}

impl Clipboard {
    pub(super) fn detect() -> Self {
        Self {
            tmux: Tmux::inherited(),
        }
    }

    pub(super) fn copy(&self, mut out: impl io::Write, text: &str) -> io::Result<()> {
        // TMUX can be inherited from outside this terminal, so send both.
        // Neither one reports whether the text arrived.
        if let Some(tmux) = &self.tmux {
            let _ = tmux.copy(text);
        }
        execute!(out, CopyToClipboard::to_clipboard_from(text))
    }
}

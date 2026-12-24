//! Give the terminal back when the reader closes, including when another
//! program stops it. Raw mode turns Ctrl+C into a key, so signals only come
//! from outside.
use crossterm::{
    cursor::Show,
    event::{DisableBracketedPaste, DisableFocusChange, DisableMouseCapture},
    execute,
    terminal::{self, LeaveAlternateScreen},
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
};

pub(super) struct Restore;

// Both normal drop and the signal watchdog can be the last to restore the tty.
pub(super) static RESET_THEME_REPORTS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl Drop for Restore {
    fn drop(&mut self) {
        restore();
    }
}

fn restore() {
    if RESET_THEME_REPORTS.swap(false, Ordering::Relaxed) {
        use std::io::Write;
        let _ = io::stdout().write_all(b"\x1b[?2031l");
    }
    let _ = execute!(
        io::stdout(),
        DisableFocusChange,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        Show
    );
    let _ = terminal::disable_raw_mode();
}

/// The conventional exit code once a signal has asked the reader to stop.
#[derive(Clone, Default)]
pub(super) struct Stop(Arc<AtomicI32>);

impl Stop {
    pub(super) fn code(&self) -> Option<i32> {
        Some(self.0.load(Ordering::Relaxed)).filter(|&code| code != 0)
    }

    /// Give the event loop time to save the reading position. If a write
    /// blocks after the terminal disappears, force an exit after the timeout.
    pub(super) fn watch() -> Self {
        use signal_hook::{
            consts::{SIGHUP, SIGINT, SIGTERM},
            iterator::Signals,
        };
        use std::{process, thread, time::Duration};

        let stop = Self::default();
        if let Ok(mut signals) = Signals::new([SIGHUP, SIGINT, SIGTERM]) {
            let seen = stop.clone();
            thread::spawn(move || {
                let Some(signal) = signals.forever().next() else {
                    return;
                };
                let code = 128 + signal;
                seen.0.store(code, Ordering::Relaxed);
                thread::sleep(Duration::from_secs(1));
                thread::spawn(restore);
                thread::sleep(Duration::from_millis(200));
                process::exit(code);
            });
        }
        stop
    }
}

//! The app as eframe runs it: the window around [`App`], its menu bar, the Dock's requests
//! for the window, desktop settings, the app socket, quitting, and remembering its frame.
#[cfg(target_os = "macos")]
use crate::platform::motion;
#[cfg(not(target_os = "macos"))]
use crate::platform::portal::Desktop;
use crate::{App, platform::menu::Menu};
use egui::{Context, Ui};
use readback_backend::{socket::Server, state::WindowFrame};
use std::time::Instant;

pub struct Shell {
    app: App,
    menu: Menu,
    /// The app socket, closed on exit: a macOS quit ends the process without returning
    /// from eframe.
    server: Option<Server>,
    #[cfg(target_os = "macos")]
    motion_read: Option<Instant>,
    #[cfg(not(target_os = "macos"))]
    desktop: Desktop,
    /// The clock the app keeps time by.
    started: Instant,
}

impl Shell {
    /// The shell around `app`, serving `server`. Call once AppKit has finished launching.
    pub fn new(app: App, menu: Menu, server: Server) -> Self {
        #[cfg(target_os = "macos")]
        crate::platform::apple_events::attach(&app.ctx);
        Self {
            #[cfg(not(target_os = "macos"))]
            desktop: Desktop::watch(&app.ctx),
            app,
            menu,
            server: Some(server),
            #[cfg(target_os = "macos")]
            motion_read: None,
            started: Instant::now(),
        }
    }

    #[cfg(target_os = "macos")]
    fn read_motion(&mut self, ctx: &Context) {
        const MOTION_POLL: std::time::Duration = std::time::Duration::from_secs(1);
        if self
            .motion_read
            .is_some_and(|at| at.elapsed() < MOTION_POLL)
        {
            return;
        }
        self.motion_read = Some(Instant::now());
        motion::set_reduced(ctx, motion::reduced());
    }
}

impl eframe::App for Shell {
    fn raw_input_hook(&mut self, _ctx: &Context, raw_input: &mut egui::RawInput) {
        #[cfg(not(target_os = "macos"))]
        self.desktop.input(_ctx, raw_input);
        let before = raw_input.events.len();
        for action in self.menu.input(raw_input) {
            match action {
                crate::platform::menu::Action::Tour => self.app.open_tour(),
            }
        }
        // A hidden window runs no pass that would take what the menu chose, and the next
        // pass would find it waiting.
        if self.app.hidden() {
            for event in raw_input.events.drain(before..) {
                self.app.chosen_while_hidden(&event);
            }
        }
    }

    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        if crate::platform::apple_events::take_reopen() {
            self.app.reopen();
        }
        self.app.logic(self.started.elapsed().as_secs_f64());
        // Once the close guard approves, macOS quits through AppKit, keeping the window
        // for `terminate:` to close. Here, in `logic`, because a hidden window runs no `ui`.
        #[cfg(target_os = "macos")]
        if self.app.closing.approved() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::platform::quit::terminate_later();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ctx;
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        self.read_motion(ui.ctx());
        self.app.show(ui);
        #[cfg(not(target_os = "macos"))]
        self.desktop.sync_window_theme(ui.ctx());
    }

    fn on_exit(&mut self) {
        self.app.exit();
        let frame = self
            .app
            .ctx
            .input(|i| Some((i.viewport().outer_rect?, i.viewport().inner_rect?)));
        if let Some((outer, inner)) = frame {
            let frame = WindowFrame {
                x: outer.min.x,
                y: outer.min.y,
                width: inner.width(),
                height: inner.height(),
            };
            if let Err(e) = self.app.state.update(|s| s.window = Some(frame)) {
                log::warn!("Could not remember the window frame: {e:#}");
            }
        }
        drop(self.server.take());
    }
}

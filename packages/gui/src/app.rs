//! The window: open documents, the header, and the surface for the active document's
//! mode. File and open events arrive from the backend's registry on a channel.
pub mod close;
mod header;
mod navigation;
mod sidebar;

use crate::bindings::{
    CLOSE_TAB, COPY_CLEAN, DISTRACTION_FREE, OPEN, QUIT, REDO, SAVE, SWITCH_MODE, UNDO,
    consume_exact,
};
pub use crate::shortcuts::TOUR;
use crate::{
    document::{HistoryStep, Origin, Write},
    icons::Icon,
    open_documents::{Mode, OpenDocuments, Surface, Tab},
    review::Effect,
    theme::{self, Palette, space, text, weight},
    ui::{self, Button},
};
use close::Closing;
use egui::{Context, Role, Ui};
use readback_backend::{
    events::{Event, Registry, Subscription},
    reviews::ReviewOutcome,
    state::{OpenTabs, Preferences, ReadingPosition, State, Store},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

/// Asks the reviewer for documents to open and sends back those chosen, none if cancelled.
pub type Picker = Box<dyn Fn(&Context, mpsc::Sender<Vec<PathBuf>>) + Send>;

pub struct App {
    pub(crate) ctx: Context,
    /// Open tabs and preferences, remembered across launches.
    pub(crate) state: Store,
    pub registry: Registry,
    pub open_documents: OpenDocuments,
    /// The open tabs and preferences as last saved.
    saved: (OpenTabs, Preferences),
    saved_reading: Vec<ReadingPosition>,
    reading_due: Option<f64>,
    history: navigation::History,
    events: mpsc::Receiver<Event>,
    events_tx: mpsc::Sender<Event>,
    /// The registry subscription for the open paths; dropping it unsubscribes.
    subscription: Option<(Vec<PathBuf>, Subscription)>,
    /// Something to tell the reviewer, such as a failed action.
    notice: Option<String>,
    /// A tab or window close waiting for drafts to save.
    pub(crate) closing: close::Guard,
    sidebar: sidebar::Sidebar,
    /// A window command. A new launch always has a way back to the controls.
    distraction_free: bool,
    /// Asks for documents to open: the system's Open dialog, unless a test replaces it.
    pub picker: Picker,
    /// The answer of the Open dialog while it is open.
    picking: Option<mpsc::Receiver<Vec<PathBuf>>>,
    /// Whether closing the window hides it and keeps the app running for the next
    /// document, as on macOS, where the Dock brings it back. Elsewhere closing it quits.
    pub hides_on_close: bool,
    /// The window is hidden, its documents closed, until something asks for it again.
    visibility: WindowVisibility,
    /// The profile's data directory, where the tour's copy lives.
    data_dir: PathBuf,
    /// The host's clock at this pass, in seconds, which autosave keeps time by.
    now: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowVisibility {
    Visible,
    Hiding,
    Hidden,
}

/// A tab's document on its surface, saving what Review edits; what is left for the
/// window, in order: notices, such as why a save failed, and documents to open.
fn tab_body(ui: &mut Ui, tab: &mut Tab, p: &Palette) -> Vec<Effect> {
    match &mut tab.surface {
        Surface::Preview(preview) => preview.show(ui, p),
        Surface::Edit => {
            tab.show_editor(ui, p);
            vec![]
        }
        Surface::Review => {
            tab.sync_review();
            tab.review
                .enable_tasks(tab.doc.state() == crate::document::SaveState::Saved);
            let mut window = vec![];
            let approved = tab.review_approved();
            let (effects, saved) = tab.review.ui_saving(ui, approved, |source, markdown| {
                tab.doc.save_feedback(source, markdown, Write::IfUnchanged)
            });
            if let Some(message) = saved {
                tab.finish_save(ui.ctx(), Ok(()), message);
                tab.sync_review();
            }
            for effect in effects {
                match effect {
                    Effect::ToggleTask(marker) => {
                        if let Some(message) = tab.toggle_task(ui.ctx(), marker) {
                            window.push(Effect::Notice(message));
                        }
                    }
                    Effect::Edit {
                        markdown,
                        confirmation,
                    } => {
                        tab.doc.edit(markdown, Origin::Review);
                        let result = tab.doc.save(Write::IfUnchanged);
                        if let Some(message) = tab.finish_save(ui.ctx(), result, confirmation) {
                            window.push(Effect::Notice(message));
                        }
                        tab.sync_review();
                    }
                    other => window.push(other),
                }
            }
            window
        }
    }
}

impl App {
    /// The app over the app state in `data_dir`, with the last session's tabs and then
    /// `open`, and the open requests `registry` receives.
    pub fn new(ctx: &Context, data_dir: PathBuf, registry: Registry, open: &[PathBuf]) -> Self {
        theme::install(ctx);
        let state = Store::new(&data_dir);
        let saved = state.read().unwrap_or_else(|e| {
            log::warn!("Could not read the app state: {e:#}");
            State::default()
        });
        crate::preferences::set(ctx, saved.preferences);
        // egui's own zoom would scale the chrome too, so the text size keys take its keys.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (events_tx, events) = mpsc::channel();
        let mut app = Self {
            ctx: ctx.clone(),
            state,
            registry,
            open_documents: OpenDocuments::default(),
            saved: (saved.open_tabs.clone(), saved.preferences),
            saved_reading: saved.reading.clone(),
            reading_due: None,
            history: navigation::History::default(),
            events,
            events_tx,
            subscription: None,
            now: 0.0,
            notice: None,
            closing: close::Guard::default(),
            sidebar: sidebar::Sidebar::default(),
            distraction_free: false,
            picker: Box::new(crate::platform::picker::open),
            picking: None,
            hides_on_close: cfg!(target_os = "macos"),
            visibility: WindowVisibility::Visible,
            data_dir,
        };
        app.open_documents.restore(&saved.open_tabs, saved.reading);
        app.open_each(open);
        app.resubscribe();
        app
    }

    /// Open a document in a tab, or switch to it if it is already open.
    pub fn open(&mut self, path: &Path) -> anyhow::Result<()> {
        let index = self.open_documents.open(path)?;
        self.open_documents.activate(index);
        Ok(())
    }

    /// Open the tour: its tab when one is open, otherwise a fresh copy.
    pub fn open_tour(&mut self) {
        let opened = (|| {
            let path = readback_backend::tour::path(&self.data_dir)?;
            if self.open_documents.index_of(&path).is_none() {
                readback_backend::tour::write(&self.data_dir)?;
                self.open_documents.forget_recent(&path);
            }
            self.open(&path)
        })();
        if let Err(e) = opened {
            self.notice = Some(format!("Could not open the tour: {e:#}"));
        }
    }

    /// Open or focus the document a link points at, at the heading its slug names.
    fn follow(&mut self, path: &Path, heading: Option<&str>) {
        let origin = self
            .open_documents
            .active()
            .and_then(navigation::Place::current);
        if let Err(e) = self.open(path) {
            self.notice = Some(format!("{e:#}"));
            return;
        }
        if let Some(origin) = origin {
            self.history.record(origin);
        }
        if let Some(slug) = heading
            && let Some(tab) = self.open_documents.active_mut()
        {
            match tab.transition(crate::open_documents::SurfaceKind::Review) {
                Ok(()) => tab.review.go_to_heading(slug),
                Err(e) => self.notice = Some(format!("{e:#}")),
            }
        }
    }

    /// Open each document in turn, the last one active; a notice says which could not.
    fn open_each(&mut self, paths: &[PathBuf]) {
        let mut last = None;
        for path in paths {
            match self.open_documents.open(path) {
                Ok(index) => last = Some(index),
                Err(e) => self.notice = Some(format!("{e:#}")),
            }
        }
        if let Some(index) = last {
            self.open_documents.activate(index);
        }
    }

    /// Open the files dropped on the window.
    fn receive_dropped(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect()
        });
        self.open_each(&dropped);
    }

    /// Show the Open dialog, unless it is already open; each document chosen opens in a tab.
    pub fn open_dialog(&mut self) {
        if self.picking.is_some() {
            return;
        }
        let (chosen, picking) = mpsc::channel();
        (self.picker)(&self.ctx, chosen);
        self.picking = Some(picking);
    }

    /// Open what the Open dialog chose, once it has answered.
    fn receive_picked(&mut self) {
        let Some(picking) = &self.picking else {
            return;
        };
        let paths = match picking.try_recv() {
            Ok(paths) => paths,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => vec![],
        };
        self.picking = None;
        self.open_each(&paths);
    }

    /// Ask the registry for events about the open paths when they change.
    fn resubscribe(&mut self) {
        let paths = self.open_documents.paths();
        if self.subscription.as_ref().is_some_and(|(p, _)| *p == paths) {
            return;
        }
        let ctx = self.ctx.clone();
        let wake = move || ctx.request_repaint();
        // The new subscription replaces the old one, which then drops without effect.
        let subscription = self
            .registry
            .subscribe(&paths, self.events_tx.clone(), wake);
        self.subscription = Some((paths, subscription));
    }

    fn handle_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::File(file) => {
                    let active = self.open_documents.active_index();
                    if let Some(i) = self.open_documents.index_of(&file.path) {
                        let tab = self.open_documents.tab_mut(i);
                        let background = Some(i) != active;
                        // A comment draft keeps the text it was written against until the
                        // reviewer chooses, as a typed one does.
                        let held = tab.review.drafting();
                        if tab.doc.on_disk(&file, held) && background {
                            tab.external_changed = true;
                        }
                    }
                }
                Event::Open(path) => {
                    self.bring_forward();
                    if let Err(e) = self.open(&path) {
                        // A review of a document no tab can show ends here.
                        self.registry
                            .reviews()
                            .resolve(&path, ReviewOutcome::Closed);
                        self.notice = Some(format!("{e:#}"));
                    }
                }
            }
        }
    }

    /// Show the window again, as a click on the Dock icon asks.
    pub fn reopen(&mut self) {
        self.bring_forward();
    }

    /// Show the window, hidden or minimized, in front of other apps.
    fn bring_forward(&mut self) {
        use egui::ViewportCommand;
        let was_hidden = self.hidden();
        self.visibility = WindowVisibility::Visible;
        if was_hidden {
            self.ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        // The platform focuses only a window that is visible and not minimized.
        self.ctx
            .send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Hide the window, whose documents are closed, and keep running for the next one.
    fn hide_window(&mut self) {
        self.visibility = WindowVisibility::Hiding;
        self.ctx.request_repaint();
    }

    /// Whether a modal dialog showed last frame. It keeps the window's keys from the
    /// documents behind it.
    fn modal(&self) -> bool {
        self.ctx.memory(|m| m.top_modal_layer()).is_some()
    }

    fn shortcuts(&mut self) {
        if self.ctx.input_mut(|i| consume_exact(i, QUIT)) {
            self.request_close(Closing::App);
        }
        if self.modal() {
            return;
        }
        self.navigation_shortcuts();
        let empty = self.open_documents.tabs().is_empty();
        let (open, save, switch, close) = self.ctx.input_mut(|i| {
            (
                consume_exact(i, OPEN),
                i.consume_shortcut(&SAVE),
                i.consume_shortcut(&SWITCH_MODE),
                // With a tab open, its key closes the tab instead.
                empty && i.consume_shortcut(&CLOSE_TAB),
            )
        });
        if open {
            self.open_dialog();
        }
        if close {
            self.request_close(Closing::Window);
        }
        let Some(tab) = self.open_documents.active_mut() else {
            return;
        };
        let (quiet, copy) = self.ctx.input_mut(|i| {
            (
                consume_exact(i, DISTRACTION_FREE),
                consume_exact(i, COPY_CLEAN),
            )
        });
        if quiet {
            self.distraction_free = !self.distraction_free;
        }
        if copy {
            header::copy_clean(&self.ctx, tab);
        }
        crate::prose::keys(&self.ctx);
        if switch && !tab.previewing() {
            let mode = match tab.mode() {
                Mode::Review => Mode::Edit,
                Mode::Edit => Mode::Review,
            };
            if let Err(e) = tab.transition(mode.into())
                && let Some(message) = tab.save_problem(e)
            {
                self.notice = Some(message);
            }
        }
        // Review's undo and redo, when no text field has the keys.
        if matches!(tab.surface, Surface::Review)
            && !tab.review.drafting()
            && self.ctx.memory(|m| m.focused().is_none())
        {
            let (redo, undo) = self
                .ctx
                .input_mut(|i| (i.consume_shortcut(&REDO), i.consume_shortcut(&UNDO)));
            let step = if undo {
                Some(HistoryStep::Undo)
            } else {
                redo.then_some(HistoryStep::Redo)
            };
            if let Some(step) = step
                && let Err(e) = tab.doc.step_history(step)
            {
                self.notice = Some(format!("{e:#}"));
            }
        }
        if save && !tab.review.request_feedback_save() {
            let message = tab.review.save_confirmation();
            let result = tab.save(Write::IfUnchanged);
            if let Some(problem) = tab.finish_save(&self.ctx, result, message) {
                self.notice = Some(problem);
            }
        }
    }

    /// The whole window, for eframe and for kittest.
    pub fn show(&mut self, ui: &mut Ui) {
        ui::track_tooltip_input(ui.ctx());
        self.poll_inputs();
        self.receive_dropped(ui);
        self.shortcuts();
        if !self.modal()
            && let Some(action) = crate::tabs::keys(ui, &self.open_documents)
        {
            self.tab_action(action);
        }
        // The window hides after drawing itself empty, the frame it shows first when it
        // comes back, rather than the documents it closed; one opened meanwhile keeps it.
        let hiding = self.visibility == WindowVisibility::Hiding;
        let hide = hiding && self.open_documents.tabs().is_empty();
        if hiding && !hide {
            self.visibility = WindowVisibility::Visible;
        }
        ui::hold_focus(ui.ctx());
        self.open_documents.sync_reviews(ui.ctx());
        let p = Palette::current(ui.ctx());
        if self.open_documents.active().is_none() {
            self.distraction_free = false;
        } else if !self.distraction_free {
            self.docked_sidebar(ui, p);
            egui::Panel::top("header")
                .frame(ui::bar(
                    p.surface_subtle,
                    p.border_muted,
                    space::S5,
                    space::S3,
                ))
                .show(ui, |ui| {
                    ui::part(ui, (Role::Toolbar, "Header"), |ui| self.header(ui, p));
                });
        }
        self.sidebar_sheet(ui.ctx(), p);
        crate::outline::picker(ui.ctx(), self.open_documents.active_mut());
        self.recent_dialog();
        if crate::shortcuts::help(ui.ctx(), self.open_documents.active().map(Tab::mode)) {
            self.open_tour();
        }
        if let Some(tab) = self.open_documents.active()
            && tab.doc.state().title().is_some()
        {
            let warning = p.tone(tab.doc.state().tone());
            egui::Panel::top("disk-notice")
                .frame(ui::bar(warning.tint, warning.edge, space::S5, space::S4))
                .show(ui, |ui| self.disk_notice(ui, p));
        }
        if let Some(tab) = self.open_documents.active_mut()
            && let Some(copy) = &mut tab.recovered
            && egui::Panel::top("recovered-text")
                .frame(ui::bar(
                    p.surface_subtle,
                    p.border_muted,
                    space::S5,
                    space::S4,
                ))
                .show(ui, |ui| header::recovered_text(ui, copy, p))
                .inner
        {
            tab.recovered = None;
        }
        if let Some(notice) = self.notice.clone() {
            egui::Panel::bottom("notice")
                .frame(ui::bar(
                    p.surface_subtle,
                    p.border_muted,
                    space::S5,
                    space::S2,
                ))
                .show(ui, |ui| {
                    let row = egui::vec2(ui.available_width(), theme::CONTROL);
                    let end = egui::Layout::right_to_left(egui::Align::Center);
                    ui.allocate_ui_with_layout(row, end, |ui| {
                        let dismiss = ui.add(Button::icon_only(Icon::X, "Dismiss"));
                        if ui::tooltip(dismiss, "Dismiss").clicked() {
                            self.notice = None;
                        }
                        let start = egui::Layout::left_to_right(egui::Align::Center);
                        ui.with_layout(start, |ui| ui::alert(ui, &notice));
                    });
                });
        }
        if let Some(tab) = self.open_documents.active()
            && !self.distraction_free
            && !tab.previewing()
            && crate::shortcuts::hints_enabled(ui.ctx())
        {
            crate::shortcuts::strip(ui, tab.mode());
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.surface))
            .show(ui, |ui| {
                let name = if self.open_documents.active().is_some() {
                    "Document"
                } else {
                    "Welcome"
                };
                ui::part(ui, (Role::Main, name), |ui| self.body(ui, p));
            });
        self.close_dialog(ui, p);
        // A menu, find or an editor gets first use of Escape.
        if self.distraction_free
            && !self.modal()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.distraction_free = false;
            ui.ctx().request_repaint();
        }
        // Again after this pass's edits, to wake for their autosave.
        self.autosave();
        self.resubscribe();
        self.persist(false);
        if hide {
            self.visibility = WindowVisibility::Hidden;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    /// Whether the window is hidden, its documents closed.
    pub fn hidden(&self) -> bool {
        self.visibility == WindowVisibility::Hidden
    }

    /// While the window is hidden, open what is asked for, which brings it forward. A
    /// hidden window runs this on each pass, and not [`Self::show`].
    fn poll_inputs(&mut self) {
        self.handle_events();
        self.receive_picked();
    }

    /// What every pass runs before drawing, and a pass that draws nothing runs alone: the
    /// window's close request, autosave, and while the window is hidden, its inputs. `now`
    /// is the host's clock in seconds: the system's in the app, the harness's frame clock
    /// in tests. egui's own stands still while a minimized window draws nothing.
    pub fn logic(&mut self, now: f64) {
        self.now = now;
        // The window closes only once the close guard has settled every draft. Here, not
        // in `show`, because a minimized window runs no `ui`; it comes forward to ask.
        if self.ctx.input(|i| i.viewport().close_requested()) && !self.closing.approved() {
            self.ctx
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request_close(Closing::Window);
            if self.closing.asking() {
                self.bring_forward();
            }
        }
        self.autosave();
        if !self.hidden() {
            return;
        }
        self.poll_inputs();
        if self.hidden() && (!self.open_documents.tabs().is_empty() || self.notice.is_some()) {
            self.bring_forward();
        }
    }

    /// Write the drafts whose autosave is due, and wake for the next.
    fn autosave(&mut self) {
        let now = self.now;
        if let Some(due) = self.open_documents.tick(now) {
            self.ctx
                .request_repaint_after_secs((due - now).max(0.0) as f32);
        }
    }

    /// A menu item chosen while the window is hidden, which runs no pass to take it: Quit
    /// quits, Reopen brings back a tab and Open… shows the Open dialog.
    /// Other commands act on documents, so discard them while none is open.
    pub fn chosen_while_hidden(&mut self, event: &egui::Event) {
        if crate::bindings::is(event, QUIT) {
            self.request_close(Closing::App);
        } else if crate::bindings::is(event, OPEN) {
            self.open_dialog();
        } else if crate::bindings::is(event, crate::bindings::REOPEN_TAB) {
            self.reopen_recent(0);
        }
    }

    /// Save tabs and preferences immediately. Coalesce reading progress during
    /// scrolling and typing, flushing any pending update when the window closes.
    fn persist(&mut self, flush: bool) {
        let now = (
            self.open_documents.open_tabs(),
            crate::preferences::get(&self.ctx),
        );
        if now == self.saved {
            if self.open_documents.reading_matches(&self.saved_reading) {
                self.reading_due = None;
                return;
            }
            let due = *self
                .reading_due
                .get_or_insert(self.now + crate::document::AUTOSAVE_AFTER.as_secs_f64());
            if !flush && self.now < due {
                self.ctx.request_repaint_after_secs((due - self.now) as f32);
                return;
            }
        }
        self.reading_due = None;
        let reading = self.open_documents.reading_positions();
        let (tabs, preferences) = now.clone();
        match self.state.update(|s| {
            s.open_tabs = tabs;
            s.preferences = preferences;
            s.reading.clone_from(&reading);
        }) {
            Ok(()) => {
                self.saved = now;
                self.saved_reading = reading;
            }
            Err(e) => log::warn!("Could not save the app state: {e:#}"),
        }
    }

    fn tab_action(&mut self, action: crate::tabs::TabAction) {
        match action {
            crate::tabs::TabAction::Activate(i) => self.open_documents.activate(i),
            crate::tabs::TabAction::Close(i) => {
                let path = self.open_documents.tabs()[i].path().to_owned();
                self.request_close(Closing::Tab(path));
            }
        }
    }

    fn body(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(tab) = self.open_documents.active_mut() else {
            match empty_window(ui, p, !self.open_documents.recent().is_empty()) {
                Some(Start::Open) => self.open_dialog(),
                Some(Start::Tour) => self.open_tour(),
                None => {}
            }
            return;
        };
        // Scroll and widget state belong to the document, not the window.
        let scope = egui::UiBuilder::new().id_salt(tab.path().to_owned());
        let effects = ui.scope_builder(scope, |ui| tab_body(ui, tab, p)).inner;
        if let Some(bookmark) = tab.shown_review_mut().nav.departure.take() {
            self.history.record(navigation::Place::new(tab, bookmark));
        }
        if tab.copied_clean.is_some_and(|copy| copy.visible(ui.ctx())) {
            ui::confirmation(ui, "Clean Markdown copied.", None);
        } else if effects.is_empty()
            && self.notice.is_none()
            && let Some((message, undo)) = tab.save_confirmation(ui.ctx())
        {
            let key = undo.then(|| crate::bindings::label(&UNDO));
            if ui::confirmation(ui, message, key.as_deref()) {
                if let Err(e) = tab.doc.step_history(HistoryStep::Undo) {
                    self.notice = Some(format!("{e:#}"));
                }
                ui.ctx().request_repaint();
            }
        }
        for effect in effects {
            match effect {
                Effect::Notice(notice) => self.notice = Some(notice),
                Effect::Open(path, heading) => self.follow(&path, heading.as_deref()),
                // The tab saved its edits.
                Effect::Edit { .. } | Effect::ToggleTask(_) => {}
            }
        }
    }
}

/// What the empty window was asked to start with.
enum Start {
    Open,
    Tour,
}

/// The window with no document open. Keep both starting actions together and
/// leave out the decorative icon if a notice needs the space.
fn empty_window(ui: &mut Ui, p: &Palette, has_recent: bool) -> Option<Start> {
    use theme::{APP_ICON, CONTROL, START_ACTION, leading::NORMAL};
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let lines = text::WORDMARK + text::LG + 2.0 * text::MD + text::SM;
        let gaps = 2.0 * space::S2 + space::S7 + space::S5 + space::S8;
        let recent = if has_recent { CONTROL + space::S2 } else { 0.0 };
        let extra = (ui.available_height() - lines * NORMAL - gaps - CONTROL - recent).max(0.0);
        if extra >= APP_ICON {
            ui.add_space((extra - APP_ICON) / 2.0);
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::splat(APP_ICON), egui::Sense::hover());
            egui::Image::new(egui::include_image!("../assets/icon.png")).paint_at(ui, rect);
        } else {
            ui.add_space(extra / 2.0);
        }
        ui::Text::of("Readback", text::WORDMARK, weight::BOLD, p.text)
            .leading(NORMAL)
            .show(ui);
        ui.add_space(space::S2);
        ui::Text::of(
            "Review Markdown, leave comments and decide on suggested changes.",
            text::LG,
            weight::REGULAR,
            p.text_secondary,
        )
        .leading(NORMAL)
        .show(ui);

        ui.add_space(space::S7);
        let row = egui::vec2(2.0 * START_ACTION + space::S4, CONTROL);
        let action = ui
            .allocate_ui_with_layout(
                row,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let key = crate::bindings::label(&OPEN);
                    let open = ui.add(
                        Button::new("Open…")
                            .variant(ui::Variant::Default)
                            .key(&key)
                            .min_width(START_ACTION),
                    );
                    let tour = ui.add(
                        Button::new(TOUR)
                            .icon(Icon::BookOpenCheck)
                            .min_width(START_ACTION),
                    );
                    if open.clicked() {
                        Some(Start::Open)
                    } else {
                        tour.clicked().then_some(Start::Tour)
                    }
                },
            )
            .inner;
        if has_recent {
            ui.add_space(space::S2);
            navigation::recent_button(ui);
        }
        ui.add_space(space::S5);
        ui::Text::body(
            "Or drop a Markdown file anywhere in this window.",
            p.text_muted,
        )
        .show(ui);
        ui.add_space(space::S8);
        ui::Text::of(
            "With the Readback CLI, an agent can request a review with",
            text::SM,
            weight::REGULAR,
            p.text_muted,
        )
        .leading(NORMAL)
        .show(ui);
        ui.add_space(space::S2);
        ui::Text::mono(text::MD)
            .span("readback review <path>", weight::REGULAR, p.text_secondary)
            .leading(NORMAL)
            .show(ui);
        action
    })
    .inner
}

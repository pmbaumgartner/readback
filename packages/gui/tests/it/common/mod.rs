//! A window over a fresh data directory and fresh documents, and how tests drive it like a
//! reviewer: keys, typing, the pointer over Review's text, and waits on what the window
//! shows or the file holds.
use egui::{
    Event, FullOutput, Key, Modifiers, MouseWheelUnit, OutputCommand, Pos2, Rect, TouchPhase, Vec2,
    ViewportCommand, ViewportId,
    accesskit::{Role, Toggled},
    pos2, vec2,
};
use egui_kittest::{
    Node,
    kittest::{NodeT, Queryable},
};
use readback_backend::{events::Registry, paths::DocumentPath, reviews::ReviewWait};
use readback_core::SourceRange;
use readback_gui::{App, document::AUTOSAVE_AFTER, open_documents::Mode};
use std::{
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod diagnostics;
pub(crate) use diagnostics::TestWindow;

pub(crate) type Harness = TestWindow<Option<App>>;

pub(crate) use readback_backend::tour::TEXT as FIELD_GUIDE;
pub(crate) const APPROVAL: &str = "# Salt marsh visit\n\n## Meeting point\n\n\
    Meet at the gate.{>>@ai:guide: Question: Which gate? I recommend the south gate.<<}\n\n\
    Bring binoculars.{>>@ai:guide: The visitor center has loaners.<<}\n\n\
    ## High tide\n\nIf the boardwalk closes, contact the group.{>>What should we offer?<<}\
    {>>@ai:guide: Q: Refund or reschedule? I recommend a full refund.<<}\n";
pub(crate) const CANCELLATIONS: &str = "# Cancellations\n\nWe will {++notify visitors if high tide \
    closes the boardwalk, offer a choice of dates for a new visit, and, if none of those dates \
    work for the group, issue a full refund.++}{>>@ai:guide<<}\n";

pub(crate) struct Fixture {
    pub dir: tempfile::TempDir,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    /// Write a document and return its canonical path.
    pub(crate) fn doc(&self, name: &str, content: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path.canonicalize().unwrap()
    }
    pub(crate) fn data_dir(&self) -> PathBuf {
        self.dir.path().join("data")
    }
    /// Write a document and open it in a window over this fixture.
    pub(crate) fn open(self, name: &str, source: &str) -> Session {
        self.open_sized(name, source, SIZE)
    }
    pub(crate) fn open_sized(self, name: &str, source: &str, size: Vec2) -> Session {
        let path = self.doc(name, source);
        let h = window_sized(&self, std::slice::from_ref(&path), size, false);
        Session {
            fixture: self,
            path,
            h,
        }
    }
}

pub(crate) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Make the file refuse writes, keeping its bytes so no change on disk shows. False when
/// the test runs as root, which writes to it anyway: there a save cannot fail this way.
pub(crate) fn refuse_writes(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::OpenOptions::new().write(true).open(path).is_err()
}

/// The window size tests use unless they need another: wide enough to dock the sidebar.
pub(crate) const SIZE: Vec2 = vec2(1440.0, 860.0);

/// Each step of the harness advances the frame clock by one 60th of a second, as a
/// display does, so timing such as autosave and double clicks behaves as in the app.
const FRAMES_PER_SECOND: usize = 60;

/// The app opened on `open`.
pub(crate) fn window(fixture: &Fixture, open: &[PathBuf]) -> Harness {
    window_sized(fixture, open, SIZE, false)
}

pub(crate) fn window_sized(fixture: &Fixture, open: &[PathBuf], size: Vec2, gpu: bool) -> Harness {
    let data = fixture.data_dir();
    let open = open.to_vec();
    let builder = egui_kittest::Harness::builder()
        .with_size(size)
        .with_step_dt(1.0 / FRAMES_PER_SECOND as f32)
        .with_max_steps(60)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        });
    let builder = if gpu {
        builder.with_pixels_per_point(2.0).wgpu()
    } else {
        builder
    };
    let mut harness = TestWindow(builder.build_ui_state(
        move |ui, app: &mut Option<App>| {
            let app = app.get_or_insert_with(|| {
                App::new(ui.ctx(), data.clone(), Registry::new().unwrap(), &open)
            });
            // As eframe runs a pass: the logic, then the ui, which a hidden window skips.
            app.logic(ui.input(|i| i.time));
            if !app.hidden() {
                app.show(ui);
            }
        },
        None,
    ));
    settle(&mut harness);
    harness
}

/// One document open in a fresh window: the harness, with the fixture and the
/// document's path beside it.
pub(crate) struct Session {
    pub fixture: Fixture,
    pub path: PathBuf,
    pub h: Harness,
}

pub(crate) fn open(name: &str, source: &str) -> Session {
    Fixture::new().open(name, source)
}

pub(crate) fn open_sized(name: &str, source: &str, size: Vec2) -> Session {
    Fixture::new().open_sized(name, source, size)
}

impl Session {
    pub(crate) fn file(&self) -> String {
        read(&self.path)
    }

    /// Quit and launch the app again on the same document and data directory.
    pub(crate) fn relaunch(self) -> Session {
        let Session { fixture, path, h } = self;
        let size = h.ctx.content_rect().size();
        drop(h);
        let h = window_sized(&fixture, std::slice::from_ref(&path), size, false);
        Session { fixture, path, h }
    }

    pub(crate) fn until_file(&mut self, expected: &str) {
        until_file(&mut self.h, &self.path, expected);
    }

    pub(crate) fn assert_unwritten(&mut self, expected: &str) {
        assert_unwritten(&mut self.h, &self.path, expected);
    }
}

impl Deref for Session {
    type Target = Harness;
    fn deref(&self) -> &Harness {
        &self.h
    }
}

impl DerefMut for Session {
    fn deref_mut(&mut self) -> &mut Harness {
        &mut self.h
    }
}

/// Run frames until the window settles: no animation runs and nothing asks to be redrawn
/// at once. Review lays out a long document a slice of real time per frame, so a busy
/// machine can need more frames than one run allows; a window that never settles still
/// fails. Waits on real time (file events, the socket) need `until`.
pub(crate) fn settle(harness: &mut Harness) {
    until(harness, "the window to settle", |h| h.try_run().is_ok());
}

/// The app behind the window, for the seams a user reaches outside it: the open dialog,
/// the socket's registry, where Review draws a character and where the caret goes.
fn app(harness: &mut Harness) -> &mut App {
    harness.state_mut().as_mut().unwrap()
}

/// Run frames until the condition holds: first a second of frame time at once, which
/// is enough for autosave, then frames that each wait a little, for file events and
/// the socket, which take real time. The first burst does not sleep, so a wait on a
/// real-time event races timers on the app's clock, such as autosave: wait for the state
/// every ordering of the two ends in, not one that only some orderings pass through.
pub(crate) fn until(harness: &mut Harness, what: &str, done: impl Fn(&mut Harness) -> bool) {
    for _ in 0..FRAMES_PER_SECOND {
        if done(harness) {
            return;
        }
        harness.step();
    }
    let started = Instant::now();
    while !done(harness) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

/// Run frames until the file holds `expected`, for writes that wait on autosave.
pub(crate) fn until_file(harness: &mut Harness, path: &Path, expected: &str) {
    until(harness, &format!("the file to hold {expected:?}"), |_| {
        read(path) == expected
    });
}

/// Assert that the file still holds `expected` once any autosave due would have run.
pub(crate) fn assert_unwritten(harness: &mut Harness, path: &Path, expected: &str) {
    let frames = (AUTOSAVE_AFTER.as_secs_f32() + 0.1) * FRAMES_PER_SECOND as f32;
    harness.run_steps(frames.ceil() as usize);
    assert_eq!(read(path), expected, "nothing is written");
}

pub(crate) fn press(harness: &mut Harness, key: Key) {
    harness.key_press(key);
    settle(harness);
}

pub(crate) fn press_with(harness: &mut Harness, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    settle(harness);
}

pub(crate) fn command(harness: &mut Harness, key: Key) {
    press_with(harness, Modifiers::COMMAND, key);
}

/// Press `key` with `modifiers` in the next frame itself, without running it: a queued
/// press runs a frame per event, and only the last frame's output can be read.
pub(crate) fn key_into_next_frame(harness: &mut Harness, modifiers: Modifiers, key: Key) {
    harness.input_mut().events.push(Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
}

/// Click the control with this role and name, and let the window settle.
pub(crate) fn click(harness: &mut Harness, role: Role, name: &str) {
    harness.get_by_role_and_label(role, name).click();
    settle(harness);
}

/// Choose `view` from the header's suggestion view list, which shows `current`.
pub(crate) fn choose_view(harness: &mut Harness, current: &str, view: &str) {
    click(
        harness,
        Role::ComboBox,
        &format!("Suggestion view: {current}"),
    );
    click(harness, Role::ListBoxOption, view);
}

/// Run frames until the window shows a node named `label`, anywhere.
pub(crate) fn until_shows(harness: &mut Harness, label: &str) {
    until(harness, label, |h| h.query_by_label(label).is_some());
}

/// Whether a control has the keys; otherwise the document has them.
pub(crate) fn focused(harness: &Harness) -> bool {
    harness.ctx.memory(|m| m.focused()).is_some()
}

/// Type into the focused composer and save it with Cmd+Enter.
pub(crate) fn compose(harness: &mut Harness, text: &str) {
    let composer = harness.get_by_role(Role::MultilineTextInput);
    assert!(composer.is_focused(), "the composer has focus");
    composer.type_text(text);
    settle(harness);
    command(harness, Key::Enter);
}

/// Comment on what c targets: press c, type the comment and save it with Cmd+Enter.
pub(crate) fn comment(harness: &mut Harness, text: &str) {
    press(harness, Key::C);
    compose(harness, text);
}

/// Type into whatever has the keys.
pub(crate) fn type_text(harness: &mut Harness, text: &str) {
    harness.event(Event::Text(text.into()));
    settle(harness);
}

/// Open Edit on the active document and put the caret at a byte offset.
pub(crate) fn edit_at(harness: &mut Harness, byte: usize) {
    if mode(harness) != Mode::Edit {
        command(harness, Key::E);
    }
    let editor = app(harness)
        .open_documents
        .active_mut()
        .unwrap()
        .editor_mut()
        .unwrap();
    editor.set_caret(byte);
    editor.focus();
    settle(harness);
}

/// The mode the header's Document mode choice shows.
pub(crate) fn mode(harness: &Harness) -> Mode {
    let choice = harness
        .get_by_role_and_label(Role::Group, "Document mode")
        .rect();
    let edit = harness
        .query_all_by_role_and_label(Role::Button, "Edit")
        .find(|n| choice.contains_rect(n.rect()))
        .expect("the Document mode choice offers Edit");
    if edit.accesskit_node().toggled() == Some(Toggled::True) {
        Mode::Edit
    } else {
        Mode::Review
    }
}

/// The documents the sidebar lists, in order, as it names them.
pub(crate) fn tabs(harness: &Harness) -> Vec<String> {
    harness
        .query_all_by_role(Role::Tab)
        .map(|n| name(&n))
        .collect()
}

/// The sidebar's selected document, as it names it.
pub(crate) fn active(harness: &Harness) -> String {
    harness
        .query_all_by_role(Role::Tab)
        .find(|n| n.accesskit_node().is_selected() == Some(true))
        .map(|n| name(&n))
        .expect("a document is selected")
}

/// The whole text the active document's editor holds; the editor reports only the lines
/// on screen.
pub(crate) fn editor_text(harness: &mut Harness) -> String {
    let tab = app(harness).open_documents.active().unwrap();
    tab.editor().unwrap().text().to_owned()
}

/// Make the first block holding `needle` current, with Find, and close it.
pub(crate) fn find_block(harness: &mut Harness, needle: &str) {
    command(harness, Key::F);
    type_text(harness, needle);
    press(harness, Key::Enter);
    press(harness, Key::Escape);
}

/// The review waiting on `path`, as an agent's `readback review` starts it, once the
/// window has taken its open request, which arrives through a thread and brings the
/// window forward. Otherwise it could arrive after the test has closed the document.
pub(crate) fn wait_for_review(harness: &mut Harness, path: &Path) -> ReviewWait {
    let target = DocumentPath::resolve(path).unwrap();
    let review = app(harness).registry.review(&target);
    let started = Instant::now();
    loop {
        harness.step();
        let commands = &harness.output().viewport_output[&ViewportId::ROOT].commands;
        if commands.contains(&ViewportCommand::Focus) {
            return review;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for the window to take the review's open request"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Answer the open dialog with what `choose` returns each time it is asked.
pub(crate) fn answer_open_dialog(
    harness: &mut Harness,
    choose: impl Fn() -> Vec<PathBuf> + Send + 'static,
) {
    app(harness).picker = Box::new(move |_, answer| answer.send(choose()).unwrap());
}

/// Run frames until the window settles and return what `pick` takes from each one's
/// output, in order.
fn each_frame<T>(harness: &mut Harness, pick: impl Fn(&FullOutput) -> Vec<T>) -> Vec<T> {
    let mut found = vec![];
    for _ in 0..60 {
        harness.step();
        found.extend(pick(harness.output()));
        let root = &harness.output().viewport_output[&ViewportId::ROOT];
        if !root.repaint_delay.is_zero() {
            break;
        }
    }
    found
}

/// Run frames and return what `pick` takes from the commands they gave the platform, in
/// order.
pub(crate) fn outputs<T>(
    harness: &mut Harness,
    pick: impl Fn(&OutputCommand) -> Option<T>,
) -> Vec<T> {
    each_frame(harness, |output| {
        output
            .platform_output
            .commands
            .iter()
            .filter_map(&pick)
            .collect()
    })
}

/// Run frames and return the commands they gave the window, in order.
pub(crate) fn window_commands(harness: &mut Harness) -> Vec<ViewportCommand> {
    each_frame(harness, |output| {
        output.viewport_output[&ViewportId::ROOT].commands.clone()
    })
}

/// Run frames until the condition holds, as [`until`] does, and return the commands they
/// gave the window, in order.
pub(crate) fn until_window(
    harness: &mut Harness,
    what: &str,
    done: impl Fn(&mut Harness) -> bool,
) -> Vec<ViewportCommand> {
    let started = Instant::now();
    let mut commands = vec![];
    while !done(harness) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
        commands.extend(
            harness.output().viewport_output[&ViewportId::ROOT]
                .commands
                .clone(),
        );
    }
    commands
}

/// Run frames and say whether one of them closed the window.
pub(crate) fn closes(harness: &mut Harness) -> bool {
    window_commands(harness).contains(&ViewportCommand::Close)
}

/// Press the window's close button and return the commands the window was given.
pub(crate) fn close_window(harness: &mut Harness) -> Vec<ViewportCommand> {
    let root = harness.input_mut().viewports.entry(ViewportId::ROOT);
    root.or_default().events.push(egui::ViewportEvent::Close);
    window_commands(harness)
}

/// Press Cmd with `key` and return the commands the window was given.
pub(crate) fn command_to_window(harness: &mut Harness, key: Key) -> Vec<ViewportCommand> {
    key_into_next_frame(harness, Modifiers::COMMAND, key);
    window_commands(harness)
}

/// Ask for the window as a click on the Dock icon does, and return the commands it was
/// given.
pub(crate) fn reopen(harness: &mut Harness) -> Vec<ViewportCommand> {
    app(harness).reopen();
    window_commands(harness)
}

/// Let `seconds` pass as eframe does for a minimized window: the app's logic alone, with
/// the host's clock running and nothing drawn.
pub(crate) fn pass_minimized(harness: &mut Harness, seconds: f32) {
    let ctx = harness.ctx.clone();
    let start = ctx.input(|i| i.time);
    let app = app(harness);
    let frames = (seconds * FRAMES_PER_SECOND as f32).ceil() as usize;
    for frame in 1..=frames {
        let now = start + frame as f64 / FRAMES_PER_SECOND as f64;
        let _ = ctx.run_logic(&egui::RawInput::default(), |_| app.logic(now));
    }
}

/// Ask the minimized window to close, as the taskbar can: eframe runs the app's logic
/// alone. Returns the commands the window was given.
pub(crate) fn close_minimized(harness: &mut Harness) -> Vec<ViewportCommand> {
    let ctx = harness.ctx.clone();
    let now = ctx.input(|i| i.time);
    let mut input = egui::RawInput::default();
    let root = input.viewports.entry(ViewportId::ROOT).or_default();
    root.minimized = Some(true);
    root.events.push(egui::ViewportEvent::Close);
    let app = app(harness);
    let output = ctx.run_logic(&input, |_| app.logic(now));
    output
        .viewport_commands
        .get(&ViewportId::ROOT)
        .cloned()
        .unwrap_or_default()
}

/// End the app as the Dock's Quit, logging out or the quit Apple Event do: eframe exits
/// without a close request for the close guard.
pub(crate) fn exit_unasked(harness: &mut Harness) {
    app(harness).exit();
}

/// Run one pass of the hidden window, as eframe can before the platform reports it hidden.
pub(crate) fn pass_while_hidden(harness: &mut Harness) {
    let ctx = harness.ctx.clone();
    let app = app(harness);
    assert!(app.hidden());
    // This pass has no renderer to consume new textures (e.g. the welcome icon).
    ctx.run_ui(egui::RawInput::default(), |ui| app.show(ui))
        .textures_delta
        .clear();
}

/// Whether closing the window keeps the app running hidden, as on macOS, or quits.
pub(crate) fn hides_on_close(harness: &mut Harness, hides: bool) {
    app(harness).hides_on_close = hides;
}

/// Ask the app to open a document, as `readback open` does through the socket.
pub(crate) fn request_open(harness: &mut Harness, path: &Path) {
    let target = DocumentPath::resolve(path).unwrap();
    app(harness).registry.open(&target);
}

/// Run frames and return the text they copied to the clipboard, in order.
pub(crate) fn copied(harness: &mut Harness) -> Vec<String> {
    outputs(harness, |command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

/// Copy, as the Edit menu or Cmd+C does, and return what was copied.
pub(crate) fn copy(harness: &mut Harness) -> Vec<String> {
    harness.event(Event::Copy);
    copied(harness)
}

/// A node's accessible name: a label's text is its value.
pub(crate) fn name(node: &Node<'_>) -> String {
    let node = node.accesskit_node();
    node.label().or_else(|| node.value()).unwrap_or_default()
}

/// The name of the header's word count button: "Word count: 1,234 words", or "Word count"
/// once a narrow window keeps only its icon.
pub(crate) fn word_count_name(harness: &Harness) -> String {
    harness
        .query_all_by_role(Role::Button)
        .map(|n| name(&n))
        .find(|n| n.starts_with("Word count"))
        .expect("the header's word count")
}

/// The offset of the first `needle` in the active document.
pub(crate) fn offset(harness: &mut Harness, needle: &str) -> usize {
    let tab = app(harness).open_documents.active().unwrap();
    tab.doc
        .text()
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is in the document"))
}

/// Where Review draws the character at a source offset, or the end of the one before it;
/// waits for Review to lay it out.
pub(crate) fn pos_at(harness: &mut Harness, offset: usize, end: bool) -> Pos2 {
    let drawn = |h: &mut Harness| {
        let review = &app(h).open_documents.active().unwrap().review;
        review.screen_pos_of(offset, end)
    };
    until(harness, &format!("offset {offset} to be drawn"), |h| {
        drawn(h).is_some()
    });
    drawn(harness).unwrap()
}

/// A point inside the first character of `needle` as drawn.
pub(crate) fn pos(harness: &mut Harness, needle: &str) -> Pos2 {
    let at = offset(harness, needle);
    pos_at(harness, at, false) + vec2(3.0, 0.0)
}

pub(crate) fn click_at(harness: &mut Harness, pos: Pos2) {
    harness.hover_at(pos);
    harness.drag_at(pos);
    harness.step();
    harness.drop_at(pos);
    settle(harness);
}

/// Click Review's text at the start of `needle`.
pub(crate) fn click_text(harness: &mut Harness, needle: &str) {
    let at = pos(harness, needle);
    click_at(harness, at);
}

/// Drag over the drawn source range, as a reviewer selects it.
pub(crate) fn drag(harness: &mut Harness, SourceRange { from, to }: SourceRange) {
    let (start, end) = (pos_at(harness, from, false), pos_at(harness, to, true));
    drag_between(harness, start, end);
}

/// Drag the pointer from `start` to `end`.
pub(crate) fn drag_between(harness: &mut Harness, start: Pos2, end: Pos2) {
    harness.hover_at(start);
    harness.drag_at(start);
    harness.step();
    harness.hover_at(end);
    harness.step();
    harness.drop_at(end);
    settle(harness);
}

/// Select the first `needle` by dragging over it.
pub(crate) fn select(harness: &mut Harness, needle: &str) {
    let from = offset(harness, needle);
    drag(
        harness,
        SourceRange {
            from,
            to: from + needle.len(),
        },
    );
}

/// A turn of the mouse wheel that scrolls the content up by `dy` points.
pub(crate) fn wheel(dy: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -dy),
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    }
}

/// Turn the mouse wheel over `at` to scroll the content up by `dy` points.
pub(crate) fn scroll_by(harness: &mut Harness, at: Pos2, dy: f32) {
    harness.hover_at(at);
    harness.event(wheel(dy));
    settle(harness);
}

/// Scroll Review with the wheel until source `offset` is drawn at screen `y`, off screen
/// too.
pub(crate) fn scroll_to(harness: &mut Harness, offset: usize, y: f32) {
    for _ in 0..12 {
        let at = pos_at(harness, offset, false);
        let d = at.y - y;
        if d.abs() < 2.0 {
            return;
        }
        // In the margin left of the column, away from any menu.
        let margin = pos2(at.x - 24.0, harness.ctx.content_rect().center().y);
        scroll_by(harness, margin, d);
    }
    panic!("could not scroll {offset} to {y}");
}

/// Where Review shows the document.
pub(crate) fn view(harness: &Harness) -> Rect {
    harness
        .get_by_role_and_label(Role::Document, "Document")
        .rect()
}

pub(crate) fn in_view(harness: &Harness, rect: Rect) -> bool {
    let view = view(harness);
    rect.min.y >= view.min.y - 1.0 && rect.max.y <= view.max.y + 1.0
}

/// Whether Review shows the text `label` in view.
pub(crate) fn shows(harness: &Harness, label: &str) -> bool {
    harness
        .query_by_role_and_label(Role::Label, label)
        .is_some_and(|n| in_view(harness, n.rect()))
}

fn current_runs(harness: &Harness) -> impl Iterator<Item = Node<'_>> {
    harness.query_all_by(|n| n.role() == Role::Label && n.data().aria_current().is_some())
}

/// The text of the current block as drawn, its runs joined.
pub(crate) fn current(harness: &Harness) -> String {
    current_runs(harness).map(|n| name(&n)).collect()
}

/// The drawn current block's bounds.
pub(crate) fn current_rect(harness: &Harness) -> Rect {
    current_runs(harness)
        .map(|n| n.rect())
        .reduce(Rect::union)
        .expect("the current block is drawn")
}

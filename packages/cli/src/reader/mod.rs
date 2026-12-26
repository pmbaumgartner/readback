//! The terminal reader shares Core's document, edits and handoff with the desktop.
//! Screen layout and navigation run unchanged on a test buffer.
mod action;
mod block;
mod buffer;
mod clipboard;
mod comments;
mod composition;
mod document;
mod edit;
mod figures;
mod file;
mod footer;
mod footnotes;
mod graphics;
mod images;
mod input;
mod layout;
mod mouse;
mod navigation;
mod pointer;
mod review;
mod stop;
mod syntax;
#[cfg(test)]
mod tests;
mod text;
mod theme;
mod tty;
mod view;

use crate::{
    config::{Config, ThemeChoice},
    failure::usage,
    installation, target,
    terminal::jump,
};
use anyhow::Result;
use crossterm::{
    cursor::MoveTo,
    event::{EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, Event, KeyEventKind},
    execute,
    terminal::{
        self, BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate,
        EnterAlternateScreen,
    },
};
pub(crate) use file::short_path;
use layout::{Page, Point};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    terminal::{Terminal, TerminalOptions, Viewport},
};
use ratatui_crossterm::CrosstermBackend;
use readback_backend::{
    events::{self, Registry},
    files::{self, DocumentSnapshot},
    profile::{self, Profile},
    state::{Appearance, ReadingPosition, Store},
};
use readback_core::Projection;
use std::{
    io::{self, IsTerminal},
    path::PathBuf,
    sync::mpsc,
    time::Duration,
};
use stop::{Restore, Stop};
use theme::{Depth, Palette, Theme, ThemeMode};

/// How long input must pause before sending pictures that a quick scroll skipped.
const SETTLE: Duration = Duration::from_millis(80);

fn initial_heading(doc: &readback_core::ReviewDocument, slug: &str) -> Result<usize> {
    layout::initial_heading(doc, slug).ok_or_else(|| target::missing(slug).into())
}

/// A new reader starts on the original text. A running reader checks its own view.
pub(crate) fn launch_argument(target: &target::Target) -> Result<PathBuf> {
    if let Some(slug) = &target.slug {
        let doc = readback_core::review_document(&target.snapshot.content);
        initial_heading(&doc, slug)?;
    }
    target.path_with_fragment()
}

pub(super) fn run(target: target::Target, theme: Option<ThemeChoice>) -> Result<i32> {
    let mut reader = Reader::new(target.snapshot);
    if let Some(slug) = &target.slug {
        reader.start_at = Some(initial_heading(reader.revision.doc(), slug)?);
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(usage(
            "read needs an interactive terminal. Use readback show for plain Markdown.",
        )
        .into());
    }
    // A separate store keeps a terminal save from overwriting an open GUI's tabs.
    // A missing or unwritable profile must not prevent reading.
    let profile = installation::locate().ok().and_then(|(_, package)| {
        Profile::new(package.map_or(profile::Kind::Production, |p| p.kind)).ok()
    });
    let directory = profile.as_ref().map(|p| p.data_dir.join("terminal"));
    let store = directory.as_deref().map(Store::new);
    let listener = directory.as_deref().and_then(jump::Listener::for_pane);
    reader.depth = Depth::detect(|name| std::env::var(name).ok());
    reader.clipboard = clipboard::Clipboard::detect();
    if let Some(store) = &store {
        reader.resume(store);
    }
    // A bad handoff setting must not prevent opening a document directly.
    let configured = profile
        .as_ref()
        .and_then(|p| Config::load(p).ok()?.terminal.theme);
    reader.choose_theme(theme, configured);
    let stop = Stop::watch();
    let result = interact(&mut reader, &stop, listener.as_ref());
    // A stopped reader can also fail to draw because its terminal is gone.
    if stop.code().is_none() {
        result?;
    }
    if let Some(store) = store {
        reader.remember(&store);
    }
    Ok(stop.code().unwrap_or(0))
}

/// Ratatui erases the whole screen when it notices a new size, which makes the
/// terminal delete its pictures. With a fixed area, the event loop resizes instead.
fn screen(area: Rect) -> io::Result<Terminal<CrosstermBackend<io::Stdout>>> {
    let viewport = Viewport::Fixed(area);
    Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        TerminalOptions { viewport },
    )
}

/// A cell's size in pixels. Many terminals leave it at zero.
fn cell() -> Option<(u32, u32)> {
    let size = terminal::window_size().ok()?;
    let cell = |pixels: u16, cells: u16| {
        let size = u32::from(pixels).checked_div(cells.into())?;
        (size > 0).then_some(size)
    };
    Some((
        cell(size.width, size.columns)?,
        cell(size.height, size.rows)?,
    ))
}

fn interact(reader: &mut Reader, stop: &Stop, listener: Option<&jump::Listener>) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let registry = Registry::new().ok();
    let _watch = registry
        .as_ref()
        .map(|r| r.subscribe(&[reader.revision.snapshot().path.to_path_buf()], tx, || {}));
    if registry.is_none() {
        reader.notice = Notice::Warning("Live updates unavailable · R reload");
    }

    terminal::enable_raw_mode()?;
    let _restore = Restore;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut input = tty::Input::open(reader.theme_mode, reader.depth)?;
    // A terminal that doesn't know the question can print it.
    execute!(
        io::stdout(),
        Clear(ClearType::All),
        EnableBracketedPaste,
        EnableMouseCapture,
        EnableFocusChange
    )?;
    let mut area = Rect::default();
    let mut terminal = screen(area)?;
    let mut redraw = true;
    while stop.code().is_none() {
        if let Some(palette) = input.palette(reader.theme_mode, reader.depth)? {
            reader.palette = palette;
            redraw = true;
        }
        if input.graphics {
            redraw |= reader.graphics.detected();
        }
        if let Some(events::Event::File(file)) = rx.try_iter().last() {
            reader.file_event(file.version.as_deref());
            redraw = true;
        }
        if reader.should_reload() {
            if let Err(e) = reader.reload() {
                reader.notice = Notice::Error(format!("Reload failed · {e}"));
            }
            redraw = true;
        }
        // First lay out the opening screen, including a possible saved place.
        // Acknowledge a move only after the new screen has been drawn.
        let mut landed = None;
        if !reader.page.rows.is_empty()
            && let Some(request) =
                listener.and_then(|l| l.receive(&reader.revision.snapshot().path))
        {
            let result = reader.visit(&request.slug);
            // A miss can also have brought in a new revision from disk.
            redraw |= result != jump::Reply::Busy;
            if result == jump::Reply::Landed {
                landed = Some(request);
            } else {
                request.reply(result);
            }
        }
        if redraw {
            let size = Rect::from(terminal.size()?);
            reader.graphics.cell = cell();
            let mut next = Buffer::empty(size);
            let mut cursor = reader.paint(&mut next);
            // Send a new picture before the frame that shows it, or its preview
            // flashes by. When more input is waiting, keep up with that instead.
            // While the window grows, stretch the copy the terminal has.
            let send = if size == area {
                reader.graphics.pending()
            } else {
                reader.graphics.missing()
            };
            if send && !input.pending()? {
                reader.graphics.upload(&mut io::stdout().lock())?;
                next = Buffer::empty(size);
                cursor = reader.paint(&mut next);
            }
            // Show the text and pictures of a frame together.
            execute!(io::stdout(), BeginSynchronizedUpdate)?;
            if size != area {
                area = size;
                terminal = screen(area)?;
                execute!(io::stdout(), MoveTo(0, 0), Clear(ClearType::FromCursorDown))?;
                reader.graphics.resized();
            }
            terminal.draw(|frame| {
                *frame.buffer_mut() = next;
                if let Some(cursor) = cursor {
                    frame.set_cursor_position(cursor);
                }
            })?;
            reader.graphics.place(&mut io::stdout().lock())?;
            execute!(io::stdout(), EndSynchronizedUpdate)?;
            if let Some(request) = landed {
                request.reply(jump::Reply::Landed);
            }
            redraw = false;
        }
        let pending = reader.graphics.pending();
        let wait = if pending {
            SETTLE
        } else {
            Duration::from_millis(300)
        };
        let Some(event) = input.next(wait)? else {
            if pending {
                reader.graphics.upload(&mut io::stdout().lock())?;
                redraw = true;
            }
            continue;
        };
        if !matches!(event, Event::Mouse(_)) {
            reader.pointer.cancel();
        }
        redraw = true;
        match event {
            Event::Mouse(mouse) => match reader.mouse(mouse) {
                Ok(draw) => redraw = draw,
                Err(e) => reader.notice = Notice::Error(e.to_string()),
            },
            Event::Key(key) if key.kind != KeyEventKind::Release => match reader.key(key) {
                Ok(true) => break,
                Ok(false) => {}
                Err(e) => reader.notice = Notice::Error(e.to_string()),
            },
            Event::Paste(s) => reader.paste(&s),
            Event::FocusLost => reader.graphics.trim(&mut io::stdout().lock())?,
            _ => {}
        }
    }
    reader.graphics.clear(&mut io::stdout().lock())?;
    Ok(())
}

/// A decision about one review item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Decision {
    Accept,
    Reject,
    Resolve,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Mode {
    #[default]
    Read,
    Inspect {
        block: usize,
        source: bool,
    },
    Edit,
    Help,
    Contents,
    Actions {
        note: Option<usize>,
        selected: usize,
    },
    Find,
    Note(usize),
    Markdown(usize),
    /// The addresses behind the links in a block.
    Links(usize),
    Footnote(layout::Citation),
    Compose {
        reply: Option<usize>,
        question: bool,
    },
    Reattach {
        reply: Option<usize>,
        question: bool,
    },
    Resolve(usize),
    Feedback {
        follow_response: bool,
    },
}

impl Mode {
    /// The key that opens this panel, which also closes it.
    fn opener(self) -> Option<char> {
        match self {
            Self::Help => Some('?'),
            Self::Contents => Some('o'),
            Self::Feedback { .. } => Some('s'),
            Self::Links(_) => Some('l'),
            Self::Footnote(_) => Some('n'),
            Self::Inspect { .. } | Self::Markdown(_) => Some('v'),
            _ => None,
        }
    }

    fn discussion(self) -> bool {
        matches!(self, Self::Note(_) | Self::Footnote(_))
    }

    fn item(self) -> Option<usize> {
        match self {
            Self::Note(i) | Self::Markdown(i) | Self::Resolve(i) => Some(i),
            Self::Actions { note, .. } => note,
            Self::Compose { reply, .. } | Self::Reattach { reply, .. } => reply,
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Place {
    top: usize,
    /// Reflow can put the old first word partway through a row. Keep its
    /// exact position so closing a sidebar restores the original first line.
    top_anchor: Option<Point>,
    /// Offset into the discussion following this document row, if any.
    inset: usize,
    point: Point,
    marked: bool,
}

impl Place {
    /// Keep the same text under the reader's eyes after reflow or an insertion
    /// elsewhere. Prefer the closest identical block when a document repeats itself.
    fn remap(&mut self, old: &Page, new: &Page) {
        let map = |point: Point| {
            let block = &old.blocks[point.block];
            let index = new
                .blocks
                .iter()
                .enumerate()
                .filter(|(_, b)| b.text == block.text)
                // An unchanged copy elsewhere on the same page is not a move.
                // In particular, undo can turn one of two equal paragraphs back
                // into a different one without moving either of them.
                .filter(|(i, _)| {
                    *i == point.block
                        || old.blocks.len() != new.blocks.len()
                        || old.blocks[*i].text != block.text
                })
                .min_by_key(|(i, _)| i.abs_diff(point.block))
                .map_or_else(|| new.at_source(block.origin.position()), |(i, _)| i);
            Point {
                block: index,
                byte: point.byte.min(new.blocks[index].text.len()),
            }
        };
        self.point = map(self.point);
        let anchor = self
            .top_anchor
            .filter(|&point| old.row(point) == self.top)
            .unwrap_or_else(|| old.point(self.top));
        let anchor = map(anchor);
        let top = new.row(anchor);
        self.top_anchor = (new.point(top) != anchor).then_some(anchor);
        self.top = top.saturating_sub(usize::from(old.rows[self.top].is_none()));
    }
}

#[derive(Default)]
struct Search {
    query: String,
    matches: Vec<(Point, usize)>,
}

#[derive(Default)]
enum Notice {
    #[default]
    None,
    Info(&'static str),
    Saved,
    SuggestionSaved,
    FeedbackSaved,
    Undone,
    ThreadResolved,
    TaskSaved(bool),
    ShowOriginal,
    /// Quitting now would lose the kept draft. The next quit key confirms.
    UnsavedDraft,
    /// Only an explicit confirmation can discard an edit after a conflicting write.
    DiscardEdit,
    Warning(&'static str),
    Error(String),
}

impl Notice {
    const EDIT_CONFLICT: &str = "Changed · ^Y copy  Esc discard…";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiskState {
    Current,
    Changed,
    /// A failed save needs an acknowledgment before automatic reload resumes.
    Conflict,
}

struct Reader {
    revision: document::Revision,
    /// Only the next command can restore the canceled input. This never replaces a saved undo.
    canceled: Option<(Mode, buffer::Input)>,
    side: Projection,
    palette: Palette,
    depth: Depth,
    theme_mode: ThemeMode,
    // Only an explicit switch writes a preference. A one-off --theme and a
    // concurrent reader closing later must not replace the user's choice.
    theme_change: Option<Theme>,
    page: Page,
    comments: comments::Comments,
    pages: composition::Pagination,
    pointer: pointer::Pointer,
    images: images::Assets,
    clipboard: clipboard::Clipboard,
    expanded: Option<layout::Expanded>,
    graphics: graphics::Graphics,
    place: Place,
    back: Option<Place>,
    /// A single section jump, independent of temporary panels and saved reading positions.
    return_place: Option<Place>,
    height: usize,
    focus: bool,
    quiet: bool,
    mode: Mode,
    input: buffer::Input,
    draft: Option<document::ReviewDraft>,
    search: Search,
    outline: navigation::Outline,
    /// The file view covers the page without reflowing it or closing a discussion.
    file_scroll: Option<usize>,
    /// The panel Help covers, and how far it was scrolled.
    behind_help: Option<(Mode, usize)>,
    scroll: usize,
    max_scroll: usize,
    /// Rows the open panel shows at once, for paging.
    panel_rows: usize,
    notice: Notice,
    disk: DiskState,
    first_change: Option<usize>,
    /// Span of the last reviewed note in this revision. A removed note
    /// leaves an empty span between its neighbors. Independent of the reading place.
    reviewed: Option<std::ops::Range<usize>>,
    resume_at: Option<usize>,
    /// Source heading to visit once, after restoring the saved position.
    start_at: Option<usize>,
}

impl Reader {
    fn changed(&self) -> bool {
        self.disk != DiskState::Current
    }

    /// New actions use targets from the displayed revision. An open draft
    /// stays editable so it can be kept across the reload.
    fn actions_available(&self) -> bool {
        !self.changed()
    }

    fn should_reload(&self) -> bool {
        self.disk == DiskState::Changed && self.mode == Mode::Read
    }

    fn file_event(&mut self, version: Option<&str>) {
        let changed = version != Some(self.revision.snapshot().version.as_str());
        // The watcher's echo of our save can arrive between pressing and
        // releasing Preview or Undo. The targets still refer to that save.
        if changed || self.changed() {
            self.pointer.cancel();
        }
        if changed && matches!(self.notice, Notice::SuggestionSaved) {
            self.notice = Notice::None;
        }
        if !changed {
            self.disk = DiskState::Current;
        } else if self.disk != DiskState::Conflict {
            self.disk = DiskState::Changed;
        }
    }

    fn visit(&mut self, slug: &str) -> jump::Reply {
        if self.mode != Mode::Read
            || self.file_scroll.is_some()
            || self.height == 0
            || self.changed()
            || self.unsaved()
            // Undo can still restore canceled input at this exact passage.
            || self.canceled.is_some()
        {
            return jump::Reply::Busy;
        }
        // The agent may have just changed the document, ahead of the watcher.
        let snapshot = self.revision.snapshot();
        if !files::file_version(&snapshot.path).is_ok_and(|v| v == snapshot.version)
            && self.reload().is_err()
        {
            return jump::Reply::Busy;
        }
        let Some(block) = layout::heading_source(self.revision.doc(), slug)
            .and_then(|source| self.page.heading_at(source))
        else {
            return jump::Reply::Missing;
        };
        // Line focus pins the heading below the top row. Repeating the same
        // request must not replace the return mark with that pinned position.
        let aligned = self.focus && self.place.marked || self.place.top == self.page.starts[block];
        let at_heading = self.place.point == Point { block, byte: 0 } && self.place.inset == 0;
        if !at_heading || !aligned {
            self.pointer.cancel();
            self.go_to_heading(block);
        }
        jump::Reply::Landed
    }

    fn new(snapshot: DocumentSnapshot) -> Self {
        Self {
            images: images::Assets::new(&snapshot.path),
            clipboard: clipboard::Clipboard::default(),
            expanded: None,
            graphics: graphics::Graphics::default(),
            revision: document::Revision::new(snapshot),
            canceled: None,
            side: Projection::Original,
            palette: Palette::new(Theme::detect(std::env::var("COLORFGBG").ok().as_deref())),
            depth: Depth::True,
            theme_mode: ThemeMode::Remember,
            theme_change: None,
            page: Page::default(),
            comments: comments::Comments::default(),
            pages: composition::Pagination::default(),
            pointer: pointer::Pointer::default(),
            place: Place::default(),
            back: None,
            return_place: None,
            height: 1,
            focus: false,
            quiet: false,
            mode: Mode::Read,
            input: buffer::Input::default(),
            draft: None,
            search: Search::default(),
            outline: navigation::Outline::default(),
            file_scroll: None,
            behind_help: None,
            scroll: 0,
            max_scroll: 0,
            panel_rows: 1,
            notice: Notice::None,
            disk: DiskState::Current,
            first_change: None,
            reviewed: None,
            resume_at: None,
            start_at: None,
        }
    }

    fn choose_theme(&mut self, flag: Option<ThemeChoice>, configured: Option<ThemeChoice>) {
        let choice = flag.or(configured);
        self.theme_mode = match choice {
            Some(ThemeChoice::System) => ThemeMode::Follow,
            _ if configured.is_some() => ThemeMode::Temporary,
            _ => ThemeMode::Remember,
        };
        // Keep the saved or detected palette until the terminal answers.
        match choice {
            Some(ThemeChoice::Light) => self.palette = Palette::new(Theme::Light),
            Some(ThemeChoice::Dark) => self.palette = Palette::new(Theme::Dark),
            _ => {}
        }
    }

    fn resume(&mut self, store: &Store) {
        let Ok(state) = store.read() else { return };
        match state.preferences.appearance {
            Appearance::System => {}
            Appearance::Light => self.palette = Palette::new(Theme::Light),
            Appearance::Dark => self.palette = Palette::new(Theme::Dark),
        }
        if let Some(path) = self.revision.snapshot().path.to_str()
            && let Some(saved) = state.reading.iter().find(|r| r.path == path)
            && saved.offset < self.revision.snapshot().content.len()
        {
            self.resume_at = self.revision.doc().block_at(saved.offset);
        }
    }

    fn remember(&self, store: &Store) {
        let place = self.back.unwrap_or(self.place);
        let position = self
            .revision
            .snapshot()
            .path
            .to_str()
            // A signal can stop the reader before its first layout.
            .zip(
                self.page
                    .blocks
                    .get(place.point.block)
                    .and_then(|b| b.origin.position()),
            );
        if self.theme_change.is_none() {
            let Some((path, id)) = position else { return };
            if id == 0
                && !store
                    .read()
                    .is_ok_and(|s| s.reading.iter().any(|r| r.path == path))
            {
                return;
            }
        }
        let _ = store.update(|s| {
            if let Some(theme) = self.theme_change {
                s.preferences.appearance = match theme {
                    Theme::Light => Appearance::Light,
                    Theme::Dark => Appearance::Dark,
                };
            }
            let Some((path, id)) = position else { return };
            s.reading.retain(|r| r.path != path);
            if id > 0 {
                s.reading.insert(
                    0,
                    ReadingPosition {
                        path: path.into(),
                        offset: self.revision.doc().blocks[id].from,
                    },
                );
                s.reading.truncate(64);
            }
        });
    }

    fn layout(&mut self, width: usize) {
        self.pointer.cancel();
        // Reflow can change table padding, bar lengths or a diagram's orientation.
        // Track the selected occurrence in its block across a width change.
        let occurrence = if width != self.page.width && self.place.marked {
            self.search
                .matches
                .iter()
                .filter(|(p, _)| p.block == self.place.point.block)
                .position(|(p, _)| *p == self.place.point)
        } else {
            None
        };
        let page = Page::new(self.revision.doc(), self.side, width, &mut self.images);
        if !self.page.rows.is_empty() {
            self.place.remap(&self.page, &page);
            for back in self.back.iter_mut().chain(&mut self.return_place) {
                back.remap(&self.page, &page);
            }
        } else if let Some(id) = self.resume_at.take() {
            self.place.point.block = page.at_source(Some(id));
            self.place.marked = true;
        }
        self.pages.reset();
        self.comments.invalidate();
        self.page = page;
        if let Some(source) = self.start_at.take()
            && let Some(block) = self.page.heading_at(source)
        {
            let has_origin = self.place.marked && self.place.point.block != block;
            self.go_to_heading(block);
            if !has_origin {
                self.return_place = None;
            }
        }
        self.search.update(&self.page);
        if let Some(i) = occurrence
            && let Some((p, _)) = self
                .search
                .matches
                .iter()
                .filter(|(p, _)| p.block == self.place.point.block)
                .nth(i)
        {
            self.place.point = *p;
        }
        if self.mode == Mode::Edit {
            self.align_edit();
        }
    }

    fn close(&mut self) {
        if self.disk == DiskState::Conflict {
            self.disk = DiskState::Changed;
        }
        self.expanded = None;
        self.behind_help = None;
        self.input = buffer::Input::default();
        self.mode = Mode::Read;
        self.scroll = 0;
        if let Some(place) = self.back.take() {
            self.place = place;
        }
    }

    fn scroll_panel(&mut self, delta: isize) {
        let next = self
            .scroll
            .saturating_add_signed(delta)
            .min(self.max_scroll);
        if next != self.scroll
            && let Mode::Feedback { follow_response } = &mut self.mode
        {
            *follow_response = false;
        }
        self.scroll = next;
    }

    // Keep the position reached inside a panel instead of returning to its origin.
    fn stay_here(&mut self) {
        self.back = None;
        self.reviewed = None;
        self.close();
    }

    fn jump(&mut self, point: Point) {
        self.pages.focus_steps.clear();
        self.select(point);
    }

    // Reveal after the new panel height is known, especially on outline jumps.
    fn select(&mut self, point: Point) {
        if self.mode == Mode::Read && self.place.point != point {
            self.reviewed = None;
        }
        self.comments.focus = true;
        self.place.inset = 0;
        self.place.point = point;
        self.place.marked = true;
    }
}

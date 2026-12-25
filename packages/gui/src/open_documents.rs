//! The window's open documents. Each tab owns its file, its surface and the state of its
//! Review and Edit surfaces, so switching tabs restores where the reviewer was.
pub(crate) mod feedback;
pub(crate) mod headings;
mod word_count;

pub use crate::Mode;
use crate::{
    document::{Document, SaveState, Write},
    edit::SourceEditor,
    preview::Preview,
    review::{
        Review,
        round::{Entry, Round},
    },
    theme::Palette,
};
use readback_backend::state::{OpenTabs, ReadingPosition};
use readback_core::{Projection, ReviewDocument, review_document};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Review,
    Preview(Projection),
    Edit,
}

impl From<Mode> for SurfaceKind {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Review => Self::Review,
            Mode::Edit => Self::Edit,
        }
    }
}

/// What a tab shows: Review over the document's text, a suggestion preview, or Edit.
pub(crate) enum Surface {
    Review,
    Preview(Box<Preview>),
    Edit,
}

pub struct Tab {
    /// A restored position waits for this tab's first parse, even in the background.
    resume: Option<usize>,
    confirmation: Option<SaveConfirmation>,
    pub(crate) copied_path: Option<crate::ui::Copied>,
    pub(crate) copied_clean: Option<crate::ui::Copied>,
    pub(crate) recovered: Option<LocalCopy>,
    word_counts: word_count::WordCounts,
    pub(crate) send_feedback: feedback::SendFeedback,
    /// The last revision compared and the changes since this tab's handoff.
    round: Option<(u64, Round)>,
    pub doc: Document,
    pub(crate) surface: Surface,
    pub review: Review,
    /// The source editor, created the first time Edit opens.
    editor: Option<SourceEditor>,
    /// The document revision the editor's text matches.
    editor_revision: u64,
    /// The parse of the document's text that Review, Edit's colors and the outline share.
    pub(crate) parse: ParseCache,
    /// The file changed on disk while this tab was inactive.
    pub(crate) external_changed: bool,
    pub(crate) outline: headings::Outline,
}

/// Text displaced by the last confirmed reload. Never apply it to a new
/// version's offsets or include it in outgoing feedback.
pub(crate) struct LocalCopy {
    pub markdown: Option<String>,
    pub draft: Option<String>,
    pub copied: Option<(&'static str, crate::ui::Copied)>,
}

/// A successful write belongs to this tab and exactly the revision it saved.
struct SaveConfirmation {
    revision: u64,
    until: f64,
    message: &'static str,
    undo: bool,
}

impl Tab {
    fn new(doc: Document) -> Self {
        let review = Review::new(
            String::new(),
            doc.path().parent().map(Path::to_path_buf),
            false,
        );
        Self {
            resume: None,
            confirmation: None,
            parse: ParseCache::default(),
            doc,
            surface: Surface::Review,
            review,
            editor: None,
            editor_revision: 0,
            external_changed: false,
            copied_path: None,
            copied_clean: None,
            recovered: None,
            word_counts: Default::default(),
            send_feedback: Default::default(),
            round: None,
            outline: Default::default(),
        }
    }

    /// Show the outcome of a reviewer-initiated save, leaving autosaves quiet.
    pub(crate) fn finish_save(
        &mut self,
        ctx: &egui::Context,
        result: anyhow::Result<()>,
        message: &'static str,
    ) -> Option<String> {
        if let Err(error) = result {
            return self.save_problem(error);
        }
        self.confirmation = Some(SaveConfirmation {
            revision: self.doc.revision(),
            until: ctx.input(|i| i.time) + crate::theme::SAVE_CONFIRMATION_HOLD,
            message,
            undo: false,
        });
        None
    }

    pub(crate) fn toggle_task(
        &mut self,
        ctx: &egui::Context,
        marker: readback_core::TaskMarker,
    ) -> Option<String> {
        if self.review.drafting() || !matches!(self.surface, Surface::Review) {
            return None;
        }
        let message = match marker {
            readback_core::TaskMarker::Editable { checked: true, .. } => "Unchecked · saved",
            _ => "Checked · saved",
        };
        let result = self.doc.toggle_task(marker);
        let problem = self.finish_save(ctx, result, message);
        if let Some(saved) = &mut self.confirmation {
            saved.undo = true;
        }
        self.sync_review();
        ctx.request_repaint();
        problem
    }

    pub(crate) fn save_confirmation(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<(&'static str, bool)> {
        let saved = self.confirmation.as_ref()?;
        let remaining = saved.until - ctx.input(|i| i.time);
        if remaining <= 0.0
            || self.doc.revision() != saved.revision
            || self.doc.state() != SaveState::Saved
            || self.review.drafting()
        {
            self.confirmation = None;
            return None;
        }
        ctx.request_repaint_after_secs(remaining as f32);
        Some((
            saved.message,
            saved.undo && matches!(self.surface, Surface::Review),
        ))
    }

    pub fn editor(&self) -> Option<&SourceEditor> {
        self.editor.as_ref()
    }

    pub fn editor_mut(&mut self) -> Option<&mut SourceEditor> {
        self.editor.as_mut()
    }

    pub fn path(&self) -> &Path {
        self.doc.path()
    }

    pub(crate) fn reload(&mut self) -> anyhow::Result<()> {
        let markdown = self.doc.dirty().then(|| self.doc.text().to_owned());
        let draft = self.review.unsaved_draft().map(|d| d.text.to_owned());
        self.doc.reload()?;
        if markdown.is_some() || draft.is_some() {
            self.recovered = Some(LocalCopy {
                markdown,
                draft,
                copied: None,
            });
        }
        self.review.clear_draft();
        self.sync_review();
        Ok(())
    }

    /// The file name, for tabs and the header.
    pub fn name(&self) -> String {
        crate::ui::file_name(self.path())
    }

    pub fn mode(&self) -> Mode {
        match self.surface {
            Surface::Edit => Mode::Edit,
            Surface::Review | Surface::Preview(_) => Mode::Review,
        }
    }

    /// Which text Review shows: none for the document with its review markup, or the
    /// [`Projection`] a read-only suggestion preview shows, every suggestion rejected
    /// (`Original`) or accepted (`Proposed`), without discussion.
    pub fn view(&self) -> Option<Projection> {
        match &self.surface {
            Surface::Preview(preview) => Some(preview.projection()),
            Surface::Review | Surface::Edit => None,
        }
    }

    /// Copy the view being previewed, defaulting to the proposed result.
    pub(crate) fn copy_projection(&self) -> Projection {
        self.view().unwrap_or(Projection::Proposed)
    }

    /// The Review that shows: a suggestion preview's, or the document's.
    pub(crate) fn shown_review(&self) -> &Review {
        match &self.surface {
            Surface::Preview(preview) => preview.review(),
            Surface::Review | Surface::Edit => &self.review,
        }
    }

    pub(crate) fn shown_review_mut(&mut self) -> &mut Review {
        match &mut self.surface {
            Surface::Preview(preview) => preview.review_mut(),
            Surface::Review | Surface::Edit => &mut self.review,
        }
    }

    fn reading_offset(&self) -> usize {
        let offset = match self.surface {
            Surface::Edit => self.editor().map(SourceEditor::caret),
            Surface::Review | Surface::Preview(_) => self.review.current_block_start(),
        };
        self.resume.or(offset).unwrap_or_default()
    }

    fn reading_position(&self) -> ReadingPosition {
        ReadingPosition {
            path: self.path().to_string_lossy().into_owned(),
            offset: self.reading_offset(),
        }
    }

    /// Whether a suggestion preview shows in place of Review.
    pub fn previewing(&self) -> bool {
        matches!(self.surface, Surface::Preview(_))
    }

    /// Give the editor the document's text if it changed outside the editor: on disk, by a
    /// reload or overwrite, or in Review.
    fn catch_up_editor(&mut self) {
        if let Some(editor) = &mut self.editor
            && self.editor_revision != self.doc.revision()
        {
            editor.load(self.doc.text());
            self.editor_revision = self.doc.revision();
        }
    }

    /// Edit's source editor, handing the document each edit made in it.
    pub(crate) fn show_editor(&mut self, ui: &mut egui::Ui, p: &Palette) {
        self.catch_up_editor();
        let revision = self.doc.revision();
        // Edit can open after this frame's `sync_reviews`: a short draft is parsed here,
        // so its first frame has its colors.
        if self.doc.text().len() <= INLINE_PARSE_LIMIT && self.parse.parsed(revision).is_none() {
            self.parse.parse_inline(revision, self.doc.text());
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        // The editor's text is the document's here, so a parse of this revision is of it.
        if let Some(parse) = self.parse.parsed(revision) {
            editor.color_from(parse);
        }
        // After the outline, which may be in a sheet that closed this frame.
        if self.outline.take_focus_editor(ui.ctx()) {
            editor.focus();
        }
        for change in editor.show(ui, p) {
            if !self.doc.apply(&change) {
                // Out of step: the document's text wins.
                editor.load(self.doc.text());
                break;
            }
        }
        self.editor_revision = self.doc.revision();
    }

    /// Remember exactly the revision just handed off, even when sending from Edit.
    pub(crate) fn start_round(&mut self) {
        self.sync_review();
        let round = Round::new(self.doc.text(), &self.review.session.parsed);
        self.round = Some((self.doc.revision(), round));
    }

    pub(crate) fn changes_since_handoff(&self) -> Option<&[Entry]> {
        self.round.as_ref().map(|(_, round)| round.entries())
    }

    /// Approval ends the session's wait. The threads stay in the Markdown.
    pub(crate) fn review_approved(&self) -> bool {
        self.send_feedback.phase() == feedback::Phase::Approved
            && !self.send_feedback.is_stale(self)
    }

    /// Give Review the current text if it changed since Review last saw it, parsing it
    /// unless the tab or Review already has its parse.
    pub fn sync_review(&mut self) {
        let revision = self.doc.revision();
        if self.parse.parsed(revision).is_none() {
            // Review's own edit, or a text it had before, is parsed already.
            let parse = match self.review.parse_of(self.doc.text()) {
                Some(parse) => parse.clone(),
                None => Arc::new(review_document(self.doc.text())),
            };
            self.parse.set(revision, parse);
        }
        self.offer_review();
        if let Surface::Preview(preview) = &mut self.surface {
            preview.sync(&self.review, revision);
        }
    }

    /// Give Review the tab's parse of the current text, if Review lacks it.
    fn offer_review(&mut self) {
        if let Some(parse) = self.parse.parsed(self.doc.revision())
            && !self.review_current()
        {
            self.review
                .set_parsed(self.doc.text().to_owned(), parse.clone());
            if let Some(offset) = self.resume.take() {
                self.review.resume(offset);
            }
        }
    }

    /// Whether Review shows the current text.
    fn review_current(&self) -> bool {
        (self.parse.parsed(self.doc.revision()))
            .is_some_and(|parse| Arc::ptr_eq(parse, &self.review.session.parsed))
    }

    /// Settle Review's comment draft into the document, then write it; see
    /// [`Document::save`].
    pub fn save(&mut self, write: Write) -> anyhow::Result<()> {
        if self.save_draft(write)? {
            return Ok(());
        }
        self.doc.save(write)
    }

    /// The composer and disk notice explain their own failures. Return only
    /// a problem the window still needs to surface.
    pub(crate) fn save_problem(&mut self, error: anyhow::Error) -> Option<String> {
        self.confirmation = None;
        if self.doc.failure().is_some() && !self.review.drafting() {
            return None;
        }
        self.review.report_error(format!("{error:#}"))
    }

    /// Save what Review's comment draft holds, as leaving Review does. On an error, including
    /// a document that changed since Review last showed it, the drafts stay open and
    /// nothing is written.
    pub fn settle_review(&mut self) -> anyhow::Result<()> {
        self.save_draft(Write::IfUnchanged).map(|_| ())
    }

    fn save_draft(&mut self, write: Write) -> anyhow::Result<bool> {
        let edit = self
            .review
            .settle_with(|source, markdown| self.doc.save_feedback(source, markdown, write))?;
        if edit.is_some() {
            // Review's parse of its edit becomes the tab's.
            self.sync_review();
        }
        Ok(edit.is_some())
    }

    /// The active surface, including the projection of a read-only preview.
    pub fn kind(&self) -> SurfaceKind {
        match &self.surface {
            Surface::Review => SurfaceKind::Review,
            Surface::Edit => SurfaceKind::Edit,
            Surface::Preview(preview) => SurfaceKind::Preview(preview.projection()),
        }
    }

    /// Save open comments before editing, and all changes before a preview. What can fail runs
    /// first, so a failure leaves the tab on its surface. Edit opens from Review: a preview
    /// returns to Review first.
    pub fn transition(&mut self, target: SurfaceKind) -> anyhow::Result<()> {
        let from = self.kind();
        if target == from {
            return Ok(());
        }
        match target {
            SurfaceKind::Preview(projection) => {
                self.save(Write::IfUnchanged)?;
                self.sync_review();
                self.surface = Surface::Preview(Box::new(Preview::new(
                    &self.review,
                    self.doc.revision(),
                    projection,
                )));
            }
            SurfaceKind::Review => {
                self.surface = Surface::Review;
                self.sync_review();
                // Review resumes at the passage holding Edit's caret.
                if from == SurfaceKind::Edit
                    && let Some(editor) = &self.editor
                {
                    self.review.go_to(editor.caret());
                }
            }
            SurfaceKind::Edit => {
                if matches!(from, SurfaceKind::Preview(_)) {
                    anyhow::bail!("Return to Review from the suggestion preview to edit.");
                }
                self.settle_review()?;
                self.surface = Surface::Edit;
                if self.editor.is_none() {
                    self.editor = Some(SourceEditor::new(self.doc.text()));
                    self.editor_revision = self.doc.revision();
                }
                self.catch_up_editor();
                // Edit opens with the caret at Review's current passage.
                let at = (self.review_current())
                    .then(|| self.review.current_block_start())
                    .flatten();
                if let Some(editor) = &mut self.editor {
                    editor.focus();
                    if let Some(at) = at {
                        editor.set_caret(at);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Parse short drafts in the same frame so the outline and Edit's colors stay
/// in sync with typing. Longer drafts normally use the parser thread.
const INLINE_PARSE_LIMIT: usize = 128 * 1024;

/// Core's parse of a document's text at a revision, made on the parser's thread.
struct Parsed {
    revision: u64,
    document: ReviewDocument,
}

/// A tab's parse of its document: the last revision parsed, which stays while a newer one
/// is parsed, and the parse pending on the parser's thread.
#[derive(Default)]
pub(crate) struct ParseCache {
    current: Option<(u64, Arc<ReviewDocument>)>,
    /// The pending parse belongs to this tab, never to another opening of its path.
    pending: Option<mpsc::Receiver<Parsed>>,
}

impl ParseCache {
    /// The parse of the text at `revision`, once there is one.
    pub(crate) fn parsed(&self, revision: u64) -> Option<&Arc<ReviewDocument>> {
        (self.current.as_ref())
            .filter(|(r, _)| *r == revision)
            .map(|(_, parse)| parse)
    }

    /// The last parse made, and the revision it is of.
    pub(crate) fn last(&self) -> Option<(u64, &Arc<ReviewDocument>)> {
        self.current.as_ref().map(|(r, parse)| (*r, parse))
    }

    /// Whether a parse is being made on the parser's thread.
    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether `revision` is neither parsed nor being parsed.
    fn needs(&self, revision: u64) -> bool {
        self.pending.is_none() && self.parsed(revision).is_none()
    }

    /// Take `parse` as the parse of `revision`, dropping any pending one.
    fn set(&mut self, revision: u64, parse: Arc<ReviewDocument>) -> &Arc<ReviewDocument> {
        self.pending = None;
        &self.current.insert((revision, parse)).1
    }

    fn parse_inline(&mut self, revision: u64, source: &str) -> &Arc<ReviewDocument> {
        self.set(revision, Arc::new(review_document(source)))
    }

    /// Take the pending parse once it has arrived, or once it never will, keeping it
    /// only if it is of `revision`.
    fn poll(&mut self, revision: u64) {
        let Some(pending) = &self.pending else {
            return;
        };
        let received = match pending.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            received => received.ok(),
        };
        self.pending = None;
        if let Some(parsed) = received.filter(|p| p.revision == revision) {
            self.current = Some((revision, Arc::new(parsed.document)));
        }
    }
}

/// A thread that parses the text of tabs not shown yet, so the window draws the active
/// document without first parsing every other one, and their rows still learn what waits
/// on the reviewer; it also parses a long draft in Edit, for its outline and its colors.
struct Parser {
    jobs: mpsc::Sender<(u64, String, mpsc::Sender<Parsed>)>,
}

impl Parser {
    /// Start the thread, which repaints `ctx` after each parse and ends with the parser.
    fn spawn(ctx: &egui::Context) -> std::io::Result<Self> {
        let (jobs, todo) = mpsc::channel::<(u64, String, mpsc::Sender<Parsed>)>();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("readback-parse".into())
            .spawn(move || {
                for (revision, source, done) in todo {
                    let document = review_document(&source);
                    // A closed tab drops its receiver; keep serving the other tabs.
                    let _ = done.send(Parsed { revision, document });
                    ctx.request_repaint();
                }
            })?;
        Ok(Self { jobs })
    }
}

/// The parser, started the first time a parse is queued and given up once it cannot start
/// or has stopped. Without it each tab parses as it is shown, and an outline inline.
#[derive(Default)]
enum Background {
    #[default]
    Idle,
    Running(Parser),
    Stopped,
}

impl Background {
    /// Parse `source` at `revision` on the parser's thread; none when there is no parser.
    fn queue(
        &mut self,
        ctx: &egui::Context,
        revision: u64,
        source: &str,
    ) -> Option<mpsc::Receiver<Parsed>> {
        if matches!(self, Self::Idle) {
            *self = match Parser::spawn(ctx) {
                Ok(parser) => Self::Running(parser),
                Err(e) => {
                    log::warn!("Could not start parsing documents in the background: {e}");
                    Self::Stopped
                }
            };
        }
        let Self::Running(parser) = self else {
            return None;
        };
        let (done, pending) = mpsc::channel();
        if parser
            .jobs
            .send((revision, source.to_owned(), done))
            .is_err()
        {
            *self = Self::Stopped;
            return None;
        }
        Some(pending)
    }
}

#[derive(Default)]
pub struct OpenDocuments {
    tabs: Vec<Tab>,
    recent: Vec<ReadingPosition>,
    active: Option<usize>,
    parser: Background,
}

/// Open documents retain their own positions in addition to this many closed tabs.
const RECENT_LIMIT: usize = 12;

impl OpenDocuments {
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub(crate) fn tab_mut(&mut self, index: usize) -> &mut Tab {
        &mut self.tabs[index]
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut()
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active
    }

    pub fn active(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }
    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.active.and_then(|i| self.tabs.get_mut(i))
    }
    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| t.doc.path().as_path() == path)
    }

    /// Open a document, or find it if it is already open. Returns its index.
    pub fn open(&mut self, path: &Path) -> anyhow::Result<usize> {
        if let Some(i) = self.index_of(path) {
            return Ok(i);
        }
        let doc = Document::open(path)?;
        if let Some(i) = self.index_of(doc.path()) {
            return Ok(i);
        }
        let mut tab = Tab::new(doc);
        tab.resume = self.forget_recent(tab.path());
        self.tabs.push(tab);
        Ok(self.tabs.len() - 1)
    }

    /// Recently closed documents, most recent first. Reopening removes the entry.
    pub(crate) fn recent(&self) -> &[ReadingPosition] {
        &self.recent
    }

    pub(crate) fn forget_recent(&mut self, path: &Path) -> Option<usize> {
        let i = self
            .recent
            .iter()
            .position(|p| Path::new(&p.path) == path)?;
        Some(self.recent.remove(i).offset)
    }

    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
    }

    /// Compare by reference so that a scroll frame allocates no reading history.
    pub(crate) fn reading_matches(&self, saved: &[ReadingPosition]) -> bool {
        let Some((open, recent)) = saved.split_at_checked(self.tabs.len()) else {
            return false;
        };
        recent == self.recent
            && self.tabs.iter().zip(open).all(|(tab, position)| {
                tab.path() == Path::new(&position.path) && tab.reading_offset() == position.offset
            })
    }

    pub(crate) fn reading_positions(&self) -> Vec<ReadingPosition> {
        self.tabs
            .iter()
            .map(Tab::reading_position)
            .chain(self.recent.iter().cloned())
            .collect()
    }

    pub fn activate(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = Some(index);
            self.tabs[index].external_changed = false;
            self.prepare_active();
        }
    }

    /// Review, its previews and the header all use the active tab's current parse.
    /// Other tabs wait for [`Self::sync_reviews`].
    fn prepare_active(&mut self) {
        if let Some(tab) = self.active_mut()
            && tab.mode() == Mode::Review
        {
            tab.sync_review();
        }
    }

    /// Remove a tab whose drafts are already settled; the next tab to the right becomes active.
    pub fn remove(&mut self, index: usize) {
        let tab = self.tabs.remove(index);
        self.recent.insert(0, tab.reading_position());
        self.recent.truncate(RECENT_LIMIT);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > index => Some(a - 1),
            Some(a) if a == index => Some(index.min(self.tabs.len() - 1)),
            other => other,
        };
        self.prepare_active();
    }

    /// Remove every tab, whose drafts are already settled.
    pub fn close_all(&mut self) {
        // Reopen the active tab first after a window close.
        let first = self.active().map(Tab::reading_position);
        let others = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != self.active)
            .map(|(_, tab)| tab.reading_position());
        self.recent = first
            .into_iter()
            .chain(others)
            .chain(self.recent.drain(..))
            .take(RECENT_LIMIT)
            .collect();
        self.tabs.clear();
        self.active = None;
    }

    /// Restore the tabs open at the last quit, dropping documents that can no longer be read.
    pub fn restore(&mut self, tabs: &OpenTabs, reading: Vec<ReadingPosition>) {
        self.recent = reading;
        for path in &tabs.order {
            if let Err(e) = self.open(Path::new(path)) {
                self.forget_recent(Path::new(path));
                log::info!("Not restoring a tab: {e:#}");
            }
        }
        self.recent.truncate(RECENT_LIMIT);
        self.active = tabs
            .active
            .as_deref()
            .and_then(|a| self.index_of(Path::new(a)))
            .or((!self.tabs.is_empty()).then_some(0));
        self.prepare_active();
    }

    /// The tab order and the active tab, as app state keeps them.
    pub fn open_tabs(&self) -> OpenTabs {
        let path = |t: &Tab| t.doc.path().to_string_lossy().into_owned();
        OpenTabs {
            order: self.tabs.iter().map(path).collect(),
            active: self.active().map(path),
        }
    }

    /// Before the chrome draws: keep the parses that arrived for text still current, give
    /// the active tab's Review its current text on the Review surface, and give every other
    /// tab's Review its tab's parse of the current text, which the parser makes when the
    /// tab lacks one. A Review holding a draft keeps the text the draft was written
    /// against. Parse the active tab's draft in Edit, for its outline and its colors;
    /// Review waits there until it shows again.
    pub fn sync_reviews(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            tab.parse.poll(tab.doc.revision());
        }
        self.prepare_active();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let revision = tab.doc.revision();
            if Some(i) != self.active {
                if !tab.review.drafting() {
                    tab.offer_review();
                }
                if tab.parse.needs(revision) {
                    // Without a parser the tab parses when it is shown.
                    tab.parse.pending = self.parser.queue(ctx, revision, tab.doc.text());
                }
            } else if tab.mode() == Mode::Edit {
                let text = tab.doc.text();
                if text.len() <= INLINE_PARSE_LIMIT {
                    if tab.parse.parsed(revision).is_none() {
                        tab.parse.parse_inline(revision, text);
                    }
                } else if tab.parse.needs(revision) {
                    match self.parser.queue(ctx, revision, text) {
                        Some(pending) => tab.parse.pending = Some(pending),
                        None => {
                            tab.parse.parse_inline(revision, text);
                        }
                    }
                }
            }
            // Advance only once the matching parse arrives, even with the header hidden.
            if let Some((compared, round)) = &mut tab.round
                && *compared != revision
                && let Some(parsed) = tab.parse.parsed(revision)
            {
                let external = tab.doc.adopted_from_disk_since(*compared);
                round.refresh(tab.doc.text(), parsed, external);
                *compared = revision;
            }
        }
    }

    /// Run any autosave due by `now` on the app's clock; returns the earliest one still
    /// pending.
    pub fn tick(&mut self, now: f64) -> Option<f64> {
        for tab in &mut self.tabs {
            tab.doc.tick(now);
        }
        self.tabs
            .iter()
            .filter_map(|t| t.doc.due())
            .min_by(f64::total_cmp)
    }

    /// Paths of every open document, for file events.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.tabs
            .iter()
            .map(|t| t.doc.path().to_path_buf())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Origin;

    #[test]
    fn a_round_remembers_a_disk_change_across_a_skipped_parse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dates.md");
        std::fs::write(&path, "On Monday.").unwrap();
        let ctx = egui::Context::default();
        let mut tabs = OpenDocuments::default();
        let index = tabs.open(&path).unwrap();
        tabs.activate(index);
        let tab = tabs.tab_mut(index);
        tab.start_round();

        // The next parse includes both a disk rewrite and a local comment.
        std::fs::write(&path, "On Tuesday.").unwrap();
        tab.doc.reload().unwrap();
        tab.doc
            .edit("On Tuesday.{>>Check date.<<}".into(), Origin::Review);
        tabs.sync_reviews(&ctx);
        let tab = tabs.tab_mut(index);
        let entries = tab.changes_since_handoff().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].detail, "“Monday” → “Tuesday”");

        // Replacing the same word locally supersedes the direct edit.
        tab.doc.edit("On Wednesday.".into(), Origin::Review);
        tabs.sync_reviews(&ctx);
        assert!(tabs.tabs[index].changes_since_handoff().unwrap().is_empty());
    }

    // Hold jobs in a channel to deliver a closed tab's result after its path reopens.
    #[test]
    fn reopened_tab_does_not_receive_closed_tabs_parse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("witness.md");
        std::fs::write(&path, "Original witness.").unwrap();
        let (jobs, todo) = mpsc::channel();
        let mut tabs = OpenDocuments {
            parser: Background::Running(Parser { jobs }),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        tabs.open(&path).unwrap();
        tabs.sync_reviews(&ctx);
        let (revision, source, old) = todo.try_recv().unwrap();
        tabs.close_all();
        std::fs::write(&path, "Replacement witness.").unwrap();
        tabs.open(&path).unwrap();
        tabs.sync_reviews(&ctx);
        let (new_revision, new_source, new) = todo.try_recv().unwrap();
        let _ = old.send(Parsed {
            revision,
            document: review_document(&source),
        });
        tabs.sync_reviews(&ctx);
        new.send(Parsed {
            revision: new_revision,
            document: review_document(&new_source),
        })
        .ok()
        .unwrap();
        tabs.sync_reviews(&ctx);
        use egui_kittest::kittest::Queryable;
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            crate::theme::install(ui.ctx());
            tabs.tabs[0].review.ui(ui);
        });
        harness.step();
        harness.get_by_label("Replacement witness.");
    }

    #[test]
    fn pending_parse_preserves_last_parse() {
        let mut cache = ParseCache::default();
        cache.parse_inline(1, "# Previous\n");
        let (tx, rx) = mpsc::channel();
        cache.pending = Some(rx);
        cache.poll(2);
        assert!(!cache.last().unwrap().1.sections.is_empty());
        tx.send(Parsed {
            revision: 2,
            document: review_document("# New\n"),
        })
        .ok()
        .unwrap();
        cache.poll(2);
        assert_eq!(cache.last().unwrap().0, 2);
    }

    #[test]
    fn obsolete_parse_keeps_last_parse_and_requests_latest() {
        let mut cache = ParseCache::default();
        cache.parse_inline(1, "# Previous\n");
        let (tx, rx) = mpsc::channel();
        cache.pending = Some(rx);
        assert!(!cache.needs(3));
        tx.send(Parsed {
            revision: 2,
            document: review_document("# Obsolete\n"),
        })
        .ok()
        .unwrap();
        cache.poll(3);
        assert_eq!(cache.last().unwrap().0, 1);
        assert!(cache.needs(3));
    }
}

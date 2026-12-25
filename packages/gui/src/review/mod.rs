//! Review: a read-only surface over core's review_document with our own selection model.
mod action;
mod coordinates;
mod diagrams;
mod draft;
mod feedback;
mod find;
pub mod layout;
mod links;
pub mod navigation;
mod paint;
mod rail;
pub(crate) mod round;
pub mod selection;
mod show_source;
mod task;
mod url;

use crate::{
    bindings,
    change::Change,
    icons::Icon,
    prose::{Column, Prose},
    theme::{
        Palette, RAIL_GAP, RAIL_WIDTH, Tone, WORKSPACE_PADDING,
        reading::{AUTOSCROLL_EDGE, AUTOSCROLL_STEP, END_ROOM},
        space,
    },
    ui::Button,
};
use coordinates::Coordinates;
use egui::{Event, Id, Key, Modifiers, Pos2, Rect, Response, ScrollArea, Sense, Ui, vec2};
use layout::{DiagramKey, Layout};
use readback_core::{ReviewDocument, ReviewId, SuggestionDecision, WaitsOn, review_document};
use selection::{Selection, TextSelection};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Time each frame may spend laying out blocks below the view.
const LAYOUT_BUDGET: Duration = Duration::from_millis(4);
/// How far down to lay out before the view's size is known.
const FIRST_LAYOUT_DEPTH: f32 = 2000.0;

/// What a frame of Review asks of the app.
pub enum Effect {
    /// A task change is shown only after its conditional write succeeds.
    ToggleTask(readback_core::TaskMarker),
    /// The Markdown after a review action (comment, label, reply, decision), to save.
    Edit {
        markdown: String,
        /// Show this only after the file write succeeds.
        confirmation: &'static str,
    },
    /// Something to tell the reviewer.
    Notice(String),
    /// A Markdown file a link points at, to open or focus in a tab, and the heading slug
    /// to go to there.
    Open(readback_backend::paths::DocumentPath, Option<String>),
}

/// Comments and replies ask the tab to write before updating the thread.
/// Accept edits returns an `Effect::Edit` so it follows the same disk conflict
/// and undo handling as other suggestion decisions.
struct FeedbackSave<'a> {
    write: &'a mut dyn FnMut(&str, &str) -> anyhow::Result<()>,
    confirmation: Option<&'static str>,
}

/// The active thread, and the row of its card the reviewer selected: 0 is its first
/// comment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Active {
    item: usize,
    row: usize,
}

impl Active {
    /// A thread made active as a whole: by its anchor, navigation or an edit.
    fn thread(item: usize) -> Self {
        Self { item, row: 0 }
    }
}

/// The document Review shows and where the reviewer is in it: the parse, its layout, the
/// draft, the selection, the current block and the active thread.
pub(crate) struct DocumentSession {
    source: String,
    pub(crate) parsed: Arc<ReviewDocument>,
    layout: Option<Layout>,
    draft: Option<draft::Draft>,
    text_selection: TextSelection,
    /// The navigation block, moved by j/k and clicks: always one of the blocks, and None
    /// only when there are none.
    current: Option<usize>,
    active: Option<Active>,
    /// The document's folder, for images with relative paths.
    base: Option<PathBuf>,
    /// The diagrams the reviewer chose to show as source, a layout input.
    sources: HashSet<DiagramKey>,
    /// The file is saved and the user is in Review, outside a preview.
    tasks_enabled: bool,
}

impl DocumentSession {
    fn layout(&self) -> Option<&Layout> {
        self.layout.as_ref()
    }

    /// A fresh layout of the parse at `key`, from the top.
    fn new_layout(&self, key: layout::Key) -> Layout {
        Layout::new(&self.parsed, key, self.base.clone(), &self.sources)
    }

    fn active_item(&self) -> Option<usize> {
        self.active.map(|a| a.item)
    }

    /// Lay out the blocks that start above `until_y`, then more within `budget`.
    fn extend_layout(&mut self, ctx: &egui::Context, until_y: f32, budget: Duration) {
        let Some(layout) = &mut self.layout else {
            return;
        };
        layout.extend(ctx, &self.parsed, until_y, Instant::now() + budget);
        if !layout.done() {
            ctx.request_repaint();
        }
    }

    /// Finish the layout, for what needs the whole document: find, and counting
    /// sentences.
    fn finish_layout(&mut self, ctx: &egui::Context) {
        self.extend_layout(ctx, f32::INFINITY, Duration::ZERO);
    }

    /// Lay out the document as far as `block`, for a move there.
    fn extend_to_block(&mut self, ctx: &egui::Context, block: usize) {
        let Some(layout) = &mut self.layout else {
            return;
        };
        layout.extend_to_block(ctx, &self.parsed, block);
        if !layout.done() {
            ctx.request_repaint();
        }
    }

    /// A disk rewrite can change text both above and below the reader. Prefer
    /// the same passage in the same section, then the nearest matching block.
    fn current_after_edit(&self, source: &str, parsed: &ReviewDocument) -> Option<usize> {
        let index = self.current?;
        let old = self.parsed.blocks.get(index)?;
        let Some(change) = Change::diff(&self.source, source) else {
            return Some(index);
        };
        if change.at <= old.from
            && old.to <= change.at + change.removed.len()
            && let Some(text) = self.source.get(old.from..old.to)
            && let Some((found, _)) = parsed
                .blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| {
                    block.kind == old.kind && source.get(block.from..block.to) == Some(text)
                })
                .min_by_key(|(i, block)| (block.section_key != old.section_key, index.abs_diff(*i)))
        {
            return Some(found);
        }
        // Adding review markup at the start can shift the block within its
        // mapped range. Prefer a block starting there to the one containing it.
        let from = change.map(old.from);
        let to = change.map(old.to);
        let first = parsed.blocks.partition_point(|b| b.from < from);
        if parsed.blocks.get(first).is_some_and(|b| b.from <= to) {
            Some(first)
        } else {
            parsed.block_at(from)
        }
    }

    /// Whether an item belongs to the document discussion: a standalone comment with no
    /// block before it.
    fn document_level(&self, item: usize) -> bool {
        let item = &self.parsed.items[item];
        item.block.is_none() && item.markup.is_standalone()
    }

    fn item_index(&self, id: ReviewId) -> Option<usize> {
        self.parsed.items.iter().position(|i| i.id() == id)
    }

    /// The item and thread position of a comment id.
    fn comment_index(&self, id: ReviewId) -> Option<(usize, usize)> {
        self.parsed
            .items
            .iter()
            .enumerate()
            .find_map(|(i, it)| it.comment_ids().position(|c| c == id).map(|k| (i, k)))
    }

    /// Whether `block` is `ancestor` or lies inside it.
    fn within(&self, block: usize, ancestor: usize) -> bool {
        let mut b = Some(block);
        while let Some(i) = b {
            if i == ancestor {
                return true;
            }
            b = self.parsed.blocks.get(i).and_then(|b| b.parent);
        }
        false
    }
}

pub struct Review {
    pub(crate) session: DocumentSession,
    /// Desired distance from the top of the view after a reload or when resuming.
    before_reload: Option<f32>,
    /// The button id includes the layout and run, so a reflow cancels the confirmation.
    copied_code: Option<(Id, crate::ui::Copied)>,
    /// This frame's layout replaced one at another text size or display.
    snap: bool,
    /// Actions asked for outside the rail (the header's), run with the frame's own.
    pending: Vec<action::Action>,
    /// Where the document was drawn on screen on the last frame.
    origin: Coordinates,
    viewport: Rect,
    /// Keyboard focus at the end of the last frame: egui drops focus on Escape before
    /// Review runs.
    focus_last_frame: Option<Id>,
    /// The link under the pointer and where it goes.
    hovered_link: Option<links::Hovered>,
    /// State owned by the rail, selection-menu and navigation modules.
    rail_state: rail::RailState,
    feedback: feedback::FeedbackState,
    task_press: Option<task::Press>,
    /// The one task identified by the reading bracket we actually drew.
    marked_task: Option<task::Target>,
    pub(crate) nav: navigation::NavState,
    find: find::FindState,
    /// A suggestion preview: no review actions, navigation, rail or selection menu.
    read_only: bool,
}

impl Review {
    fn feedback_surface(&mut self) -> feedback::Feedback<'_> {
        feedback::Feedback {
            session: &mut self.session,
            feedback: &mut self.feedback,
            origin: self.origin,
            viewport: self.viewport,
            focus_last_frame: self.focus_last_frame,
        }
    }

    pub(crate) fn waiting_on_reviewer(&self) -> impl Iterator<Item = usize> + '_ {
        self.session
            .parsed
            .waiting_on(WaitsOn::Reviewer)
            .map(|(i, _)| i)
    }

    /// Whether a comment draft is open, written against the text Review has.
    pub(crate) fn drafting(&self) -> bool {
        self.session.draft.is_some()
    }

    /// Review of `source`, whose relative image paths start at `base`; `read_only` for a
    /// suggestion preview.
    pub fn new(source: String, base: Option<PathBuf>, read_only: bool) -> Self {
        let mut review = Self {
            session: DocumentSession {
                source: String::new(),
                parsed: Arc::new(review_document("")),
                layout: None,
                draft: None,
                text_selection: TextSelection::default(),
                current: None,
                active: None,
                base,
                sources: HashSet::new(),
                tasks_enabled: !read_only,
            },
            snap: false,
            before_reload: None,
            copied_code: None,
            pending: vec![],
            origin: Coordinates::default(),
            viewport: Rect::NOTHING,
            focus_last_frame: None,
            hovered_link: None,
            rail_state: rail::RailState::default(),
            feedback: feedback::FeedbackState::default(),
            task_press: None,
            marked_task: None,
            nav: navigation::NavState::default(),
            find: find::FindState::default(),
            read_only,
        };
        review.replace_source(source);
        review
    }

    /// The document's folder, for images with relative paths.
    pub fn base(&self) -> Option<&Path> {
        self.session.base.as_deref()
    }

    /// Review's parse, if it is of `source`.
    pub(crate) fn parse_of(&self, source: &str) -> Option<&Arc<ReviewDocument>> {
        (self.session.source == source).then_some(&self.session.parsed)
    }

    /// Take a source from outside Review (an edit in Edit, undo, a change on disk) and
    /// `parsed`, core's parse of it, keeping the current block; the draft and the active
    /// thread go. Our own edits are already the source, so handing one back only shares
    /// its parse.
    pub(crate) fn set_parsed(&mut self, source: String, parsed: Arc<ReviewDocument>) {
        if source == self.session.source {
            self.session.parsed = parsed;
            return;
        }
        self.replace_parsed(source, parsed);
        self.session.active = None;
        self.session.draft = None;
    }

    /// Parse a new source; see [`Self::replace_parsed`].
    pub(crate) fn replace_source(&mut self, source: String) {
        if source == self.session.source {
            return;
        }
        let parsed = Arc::new(review_document(&source));
        self.replace_parsed(source, parsed);
    }

    /// Take a new source and its parse. What points into the old one goes: the layout,
    /// which starts again at the same key, the selection, the menus and the rail's
    /// confirmation; the current block follows its text through the change.
    fn replace_parsed(&mut self, source: String, parsed: Arc<ReviewDocument>) {
        self.before_reload = self.before_reload.or_else(|| self.current_in_view());
        let s = &mut self.session;
        let blocks_changed = s.parsed.blocks.len() != parsed.blocks.len();
        s.current = s
            .current_after_edit(&source, &parsed)
            .or_else(|| (!parsed.blocks.is_empty()).then_some(0));
        s.parsed = parsed;
        s.source = source;
        s.layout = s.layout.as_ref().map(|l| s.new_layout(l.key));
        s.text_selection = TextSelection::Empty;
        self.feedback.reset();
        self.task_press = None;
        self.marked_task = None;
        self.hovered_link = None;
        self.nav.source_changed(blocks_changed);
        self.rail_source_changed();
    }

    /// Lay out what the view shows and a screen below it, then more within the frame's
    /// budget.
    fn extend_to_view(&mut self, ctx: &egui::Context) {
        let below = if self.viewport.is_positive() {
            self.origin.document_pos(self.viewport.max).y + self.viewport.height()
        } else {
            FIRST_LAYOUT_DEPTH
        };
        self.session.extend_layout(ctx, below, LAYOUT_BUDGET);
    }

    /// Screen position of the drawn character at a source offset, for tests and agents.
    pub fn screen_pos_of(&self, offset: usize, end: bool) -> Option<Pos2> {
        let layout = self.session.layout()?;
        let pt = selection::point_at(layout, offset, end)?;
        let r = layout.runs[pt.run].char_rect(pt.ch);
        Some(self.origin.screen_pos(egui::pos2(r.min.x, r.center().y)))
    }

    /// Restore the reading position after reloading, reflow or a shorter viewport.
    fn prepare_layout(&mut self, ui: &mut Ui, has_rail: bool) -> Option<Column> {
        let prose = Prose::current(ui.ctx());
        let column = crate::prose::column(ui, prose, has_rail);
        let key = layout_key(ui.ctx(), prose, column.width)?;
        let previous = self.session.layout().map(|l| l.key);
        self.snap = previous.is_some_and(|old| old != key);
        let reflow = previous.is_some_and(|old| old.prose != prose || old.width != column.width);
        let mut position = self.before_reload.take();
        if position.is_none() && (reflow || ui.available_height() < self.viewport.height()) {
            position = self.current_in_view();
        }
        if previous != Some(key) {
            let s = &mut self.session;
            let mut layout = s.new_layout(key);
            if let Some(run) = s.text_selection.last_run() {
                layout.extend_to_run(ui.ctx(), &s.parsed, run);
                if run >= layout.runs.len() {
                    s.text_selection = TextSelection::Empty;
                    self.feedback.reset();
                }
            }
            s.layout = Some(layout);
        }
        if let Some(from_top) = position {
            self.keep_current(ui, from_top);
        }
        self.extend_to_view(ui.ctx());
        Some(column)
    }

    /// A frame: lay out what the view needs, then draw the document, the rail and the
    /// popups, collecting what the reviewer asked for, then run it all in one pass. Returns
    /// what the frame asks of the app, in order.
    pub fn ui(&mut self, ui: &mut Ui) -> Vec<Effect> {
        self.frame(ui, false, None)
    }

    pub(crate) fn ui_saving(
        &mut self,
        ui: &mut Ui,
        approved: bool,
        mut write: impl FnMut(&str, &str) -> anyhow::Result<()>,
    ) -> (Vec<Effect>, Option<&'static str>) {
        let mut save = FeedbackSave {
            write: &mut write,
            confirmation: None,
        };
        let effects = self.frame(ui, approved, Some(&mut save));
        (effects, save.confirmation)
    }

    fn frame(
        &mut self,
        ui: &mut Ui,
        approved: bool,
        save: Option<&mut FeedbackSave<'_>>,
    ) -> Vec<Effect> {
        let p = Palette::current(ui.ctx());
        let has_rail =
            !self.read_only && (self.drafting() || !self.session.parsed.items.is_empty());
        let Some(column) = self.prepare_layout(ui, has_rail) else {
            ui.ctx().request_repaint();
            return vec![];
        };
        self.find_bar(ui, p);
        let avail = ui.available_size();
        let mut actions = vec![];
        let mut effects = vec![];
        let mut toggled = None;
        self.keys(ui, &mut actions);
        let area = ScrollArea::both()
            .id_salt("review")
            .auto_shrink(false)
            .scroll_source(egui::containers::scroll_area::ScrollSource {
                drag: egui::containers::scroll_area::DragScroll::Never,
                ..Default::default()
            });
        let area = self.navigate(ui.ctx(), area, avail.y);
        let (leading, extra) = self.focus_padding();
        if extra > 0.0 {
            // A jump may exceed the previous frame's bounds on entry or resize.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
        }
        let width = if has_rail {
            avail
                .x
                .max(column.x + column.width + RAIL_GAP + RAIL_WIDTH + space::S7)
        } else {
            avail.x
        };
        let reveal = self.nav.reveal.take();
        let reveal_change = self.session.active_item().filter(|&item| {
            matches!(reveal, Some(navigation::Reveal::Rail))
                && !self.drafting()
                && self.session.long_suggestion(item)
        });
        let area = match reveal {
            Some(navigation::Reveal::Rail) => area.horizontal_scroll_offset(width - avail.x),
            Some(navigation::Reveal::Page) => area.horizontal_scroll_offset(0.0),
            None => area,
        };
        let output = area.show_viewport(ui, |ui, _viewport| {
            let height = self
                .session
                .layout()
                .map_or(0.0, |l| l.size.y)
                .max(self.rail_state.bottom)
                + extra
                + 2.0 * WORKSPACE_PADDING
                + END_ROOM;
            let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
            self.origin = Coordinates(rect.min + vec2(column.x, WORKSPACE_PADDING + leading));
            self.viewport = ui.clip_rect();
            effects.extend(self.pointer(ui, &resp));
            self.paint(ui, p);
            actions.extend(self.task_controls(ui, p));
            self.paint_navigation(ui, p);
            toggled = self.source_controls(ui);
            self.note_controls(ui);
            if !self.read_only {
                let rail = rail::Rail {
                    session: &mut self.session,
                    approved,
                    rail_state: &mut self.rail_state,
                    origin: self.origin,
                    snap: self.snap,
                    reveal_change,
                }
                .rail(ui, p);
                // A press away settles the draft before what the rail asked for runs.
                actions.extend(self.click_away(ui));
                actions.extend(self.rail_state.show_confirm(ui.ctx(), p));
                actions.extend(rail);
                actions.extend(self.feedback_surface().selection_menu(ui));
            }
        });
        // The document's view, where assistive technology and tests find what is in view.
        ui.interact(
            self.viewport,
            ui.scope_id().with("review-view"),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, "Document"));
        self.scrolled(
            output.state.clamped_offset().y,
            output.inner_rect.height(),
            output.content_size.y,
        );
        if let Some(key) = toggled {
            self.toggle_source(ui.ctx(), key);
        }
        actions.append(&mut self.pending);
        // A task never shares a write with a second gesture from this frame.
        if actions.len() > 1 {
            actions.retain(|a| !matches!(a, action::Action::Task(_)));
        }
        self.dispatch(ui.ctx(), actions, &mut effects, save);
        self.focus_last_frame = ui.memory(|m| m.focused());
        effects
    }

    /// How many words of the selection are drawn; None without a selection.
    pub(crate) fn selection_words(&self) -> Option<usize> {
        let sel = self.session.text_selection.selection()?;
        let layout = self.session.layout()?;
        Some(crate::words::words(&selection::selected_text(layout, sel)).count())
    }

    /// Review's keys, when nothing else has them: Escape, navigation, feedback and copy.
    fn keys(&mut self, ui: &Ui, actions: &mut Vec<action::Action>) {
        self.escape(ui, actions);
        // A field, a control or the rail's confirmation has the keys.
        if ui.ctx().memory(|m| m.focused().is_some()) || self.confirming() {
            return;
        }
        if !self.read_only {
            actions.extend(self.task_key(ui));
            self.navigation_keys(ui);
            actions.extend(self.feedback_keys(ui));
        }
        let (copy, copy_markdown) = ui.input_mut(|i| {
            (
                i.events.iter().any(|e| matches!(e, Event::Copy)),
                bindings::consume_exact(i, bindings::COPY_MARKDOWN),
            )
        });
        let (Some(sel), Some(layout)) = (
            self.session.text_selection.selection(),
            self.session.layout(),
        ) else {
            return;
        };
        if copy_markdown {
            // The source the selection covers: the file's bytes, or a preview's Markdown.
            if let Some(r) = selection::markdown_range(layout, &self.session.parsed, sel) {
                ui.ctx()
                    .copy_text(self.session.source[r.from..r.to].to_owned());
            }
        } else if copy {
            ui.ctx().copy_text(selection::selected_text(layout, sel));
        }
    }

    /// Escape, the one place Review takes it, by what it closes first: the draft the
    /// keyboard was in, then an open popup, then the selection and the active thread,
    /// then find. The rail's confirmation and find's field take their own Escape.
    fn escape(&mut self, ui: &Ui, actions: &mut Vec<action::Action>) {
        if self.confirming() {
            return;
        }
        // egui keeps focus through Escape only in a field that takes it, as the draft's
        // does; elsewhere it drops focus before Review runs.
        let last = self.focus_last_frame;
        let in_draft = last.is_some_and(|id| self.rail_state.composer.contains(&id));
        // Leave an otherwise unused Escape for the window's distraction-free view.
        if !in_draft
            && self.session.text_selection.selection().is_none()
            && self.session.active.is_none()
            && !self.find.find.is_open()
            && !self.feedback.is_open()
        {
            return;
        }
        let free = ui.ctx().memory(|m| m.focused().is_none());
        if !(in_draft || free) || !ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return;
        }
        if in_draft {
            actions.push(action::Action::CancelDraft);
            return;
        }
        let selection = self.session.text_selection.selection();
        if self.feedback.close(selection) {
            return;
        }
        if selection.is_none() && self.session.active.is_none() && self.find.find.is_open() {
            self.find.find.close();
        }
        self.session.text_selection.select(None);
        self.session.active = None;
        self.nav.reveal = Some(navigation::Reveal::Page);
    }

    /// The primary button in the document: a press starts a selection gesture (Shift
    /// extends the selection, or from the last click), a drag selects, and a release
    /// without a selection is a click. Presses over the rail's cards are theirs. Returns
    /// the document a followed link opens.
    fn pointer(&mut self, ui: &Ui, resp: &Response) -> Option<Effect> {
        let (pressed, down, released, pos, shift) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers.shift,
            )
        });
        let pos = pos?;
        let layout = self.session.layout()?;
        let doc_pos = self.origin.document_pos(pos);
        let over_card = self.over_card(pos)
            || self.over_note_control(doc_pos)
            || self.over_source_control(doc_pos)
            || layout.task_at(doc_pos).is_some();
        let hovered = layout
            .link_at(doc_pos)
            .filter(|_| resp.hovered() && !over_card)
            .map(|l| (layout.id, l.href.clone()));
        let link = self
            .hover_link(hovered)
            .filter(|t| !matches!(t, links::Target::Closed(_)))
            .cloned();
        let dragging = self.session.text_selection.dragging();
        if link.is_some() && !dragging {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if pressed && resp.hovered() && !over_card {
            // The document takes the keys back from a control, such as the view select.
            ui.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
            self.press(doc_pos, shift);
        } else if down && dragging {
            self.drag(ui, pos);
        }
        if released && self.session.text_selection.dragging() {
            return self.release(ui, resp, link);
        }
        None
    }

    /// A press in the text: the gesture's anchor, and its block becomes current.
    fn press(&mut self, doc_pos: Pos2, shift: bool) {
        let s = &mut self.session;
        let Some(layout) = &s.layout else {
            return;
        };
        let Some(point) = selection::hit(layout, doc_pos) else {
            return;
        };
        let from = match s.text_selection {
            TextSelection::Selected(sel) => Some(sel.anchor),
            TextSelection::Caret(caret) => Some(caret),
            TextSelection::Empty | TextSelection::Dragging { .. } => None,
        };
        let anchor = from.filter(|_| shift).unwrap_or(point);
        s.text_selection = TextSelection::Dragging {
            anchor,
            selection: Selection::new(anchor, point),
        };
        if let Some(b) = layout.runs[point.run].block {
            s.current = Some(b);
        }
    }

    /// A drag from the gesture's anchor selects to the pointer, scrolling the view when
    /// it nears an edge.
    fn drag(&mut self, ui: &Ui, pos: Pos2) {
        let doc_pos = self.origin.document_pos(pos);
        let s = &mut self.session;
        if let (Some(layout), TextSelection::Dragging { anchor, selection }) =
            (&s.layout, &mut s.text_selection)
            && let Some(point) = selection::hit(layout, doc_pos)
        {
            *selection = Selection::new(*anchor, point);
        }
        let clip = ui.clip_rect();
        let dy = if pos.y < clip.min.y + AUTOSCROLL_EDGE {
            AUTOSCROLL_STEP
        } else if pos.y > clip.max.y - AUTOSCROLL_EDGE {
            -AUTOSCROLL_STEP
        } else {
            0.0
        };
        if dy != 0.0 {
            ui.scroll_with_delta(vec2(0.0, dy));
            ui.ctx().request_repaint();
        }
    }

    /// The end of a gesture. One that selected nothing is a click at its anchor: it
    /// activates the review mark there, leaves the caret a Shift-click extends from, a
    /// double click selects the word, and it follows a link.
    fn release(&mut self, ui: &Ui, resp: &Response, link: Option<links::Target>) -> Option<Effect> {
        let s = &mut self.session;
        let TextSelection::Dragging {
            anchor: at,
            selection,
        } = s.text_selection
        else {
            return None;
        };
        let layout = s.layout.as_ref()?;
        if let Some(selection) = selection {
            s.text_selection = TextSelection::Selected(selection);
            return None;
        }
        s.active = layout.runs[at.run]
            .marks
            .iter()
            .find(|m| m.chars.contains(&at.ch))
            .and_then(|m| m.item)
            .map(Active::thread);
        s.text_selection = TextSelection::Caret(at);
        if resp.double_clicked()
            && let Some(word) = selection::word_at(layout, at)
        {
            s.text_selection = TextSelection::Selected(word);
        } else if s.active.is_some() {
            self.nav.reveal = Some(navigation::Reveal::Rail);
            ui.ctx().request_repaint();
        }
        if link.is_none() && !self.read_only && navigation::reading_focus::is_on(ui.ctx()) {
            let line = layout.runs[at.run].anchor_line(at.ch, layout.size.x);
            self.show_rect(ui.ctx(), line.rect);
        }
        link.and_then(|target| self.follow(ui.ctx(), target))
    }
}

/// What a layout depends on besides the source, as the window stands; None until the
/// app's fonts are installed, which a layout waits for.
fn layout_key(ctx: &egui::Context, prose: Prose, width: f32) -> Option<layout::Key> {
    let hinting = ctx.fonts(|f| {
        f.definitions()
            .font_data
            .get("SourceSans3")
            .map(|d| d.tweak.hinting == Some(true))
    })?;
    Some(layout::Key {
        theme: ctx.theme(),
        hinting,
        pixels_per_point: ctx.pixels_per_point(),
        prose,
        width,
    })
}

/// Accept or Reject for a suggestion, as its card and the selection menu show it.
fn decision_button(decision: SuggestionDecision) -> Button<'static> {
    match decision {
        SuggestionDecision::Accept => Button::new("Accept").icon(Icon::Check).tone(Tone::Success),
        SuggestionDecision::Reject => Button::new("Reject").icon(Icon::X).tone(Tone::Danger),
    }
}

/// Release keyboard focus from a control so Review's document keys resume.
pub(super) fn return_to_document(ctx: &egui::Context) {
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

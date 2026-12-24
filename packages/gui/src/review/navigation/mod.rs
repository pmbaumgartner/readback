//! Moving through the document: the current block, j/k and ,/. steps, selecting a
//! sentence with s/S, the header's position controls, waiting-on-you navigation, jumps
//! along links, reading focus and handing the current block over when
//! the reviewer scrolls by hand.
use crate::Direction;
pub(crate) mod reading_focus;
mod scroll;

pub(crate) use reading_focus::set_aria_current;

use super::{
    Review,
    layout::Layout,
    selection::{self, Point, Selection},
};
use crate::bindings::{
    self, NEXT_BLOCK, NEXT_ITEM, NEXT_LINE, NEXT_SENTENCE, PREVIOUS_BLOCK, PREVIOUS_ITEM,
    PREVIOUS_LINE, PREVIOUS_SENTENCE, READING_FOCUS,
};
use egui::{Context, ScrollArea, Ui};
use readback_core::{ReviewBlock, SectionKey};

/// What the header, the outline or a mode switch asks of Review on its next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Block(Direction),
    Line(Direction),
    Item(Direction),
    /// Select the next or previous sentence.
    Sentence(Direction),
    WaitingOnReviewer(Direction),
    /// Bring a particular review item and its card into view.
    FocusItem(usize),
    /// Make the block at a source offset current and bring it into view.
    Position(usize),
    /// Jump to a block along a link or via the outline, recording the departure.
    Follow(usize),
    /// Restore an exact block without adding another history entry.
    Revisit(usize),
}

/// A position within a particular view. Block indices are valid only as long
/// as the document still has the same number of blocks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bookmark {
    block: usize,
    total: usize,
}

/// Which side to bring into view once, when the two cannot fit together.
pub(super) enum Reveal {
    Page,
    Rail,
}

/// Navigation's own state.
#[derive(Default)]
pub struct NavState {
    pub(super) reveal: Option<Reveal>,
    pending: Vec<Command>,
    /// What the last step said about the ends of its stops.
    announcement: Option<String>,
    /// When a step pressed against an end, and towards which side.
    nudge: Option<(f64, f32)>,
    focus: reading_focus::Focus,
    selection_seen: Option<Selection>,
    /// The last link's origin for a footnote's return button.
    pub(super) link_origin: Option<usize>,
    /// A jump to add to the window's history after this frame.
    pub(crate) departure: Option<Bookmark>,
    scroll: scroll::ScrollState,
}

impl NavState {
    /// j, k, the review-item keys, s, S and f, when nothing has focus.
    fn keys(&mut self, ui: &Ui) {
        // Only the bare keys: Shift, Alt, Cmd or Ctrl make them something else.
        let ([j, k, next, previous, f], [s, shift_s]) = ui.input_mut(|i| {
            let bare = !i.modifiers.alt && !i.modifiers.shift;
            (
                [
                    NEXT_BLOCK,
                    PREVIOUS_BLOCK,
                    NEXT_ITEM,
                    PREVIOUS_ITEM,
                    READING_FOCUS,
                ]
                .map(|s| bare && i.consume_shortcut(&s)),
                [NEXT_SENTENCE, PREVIOUS_SENTENCE].map(|s| bindings::consume_exact(i, s)),
            )
        });
        for (pressed, command) in [
            (j, Command::Block(Direction::Forward)),
            (k, Command::Block(Direction::Back)),
            (next, Command::Item(Direction::Forward)),
            (previous, Command::Item(Direction::Back)),
            (s, Command::Sentence(Direction::Forward)),
            (shift_s, Command::Sentence(Direction::Back)),
        ] {
            if pressed {
                self.request(command);
            }
        }
        if f {
            reading_focus::toggle(ui.ctx());
        }
        if reading_focus::is_on(ui.ctx()) {
            for (key, direction) in [
                (NEXT_LINE, Direction::Forward),
                (PREVIOUS_LINE, Direction::Back),
            ] {
                if ui.input_mut(|i| bindings::consume_exact(i, key)) {
                    self.request(Command::Line(direction));
                }
            }
        }
    }

    /// Record feedback from a completed navigation step.
    fn completed(&mut self, ctx: &Context, said: Option<(String, f32)>) {
        if let Some((message, direction)) = said {
            self.announcement = Some(message);
            self.nudge = Some((ctx.input(|i| i.time), direction));
        }
    }

    /// Ask for a move on the next frame.
    pub fn request(&mut self, command: Command) {
        self.pending.push(command);
    }

    /// Forget the selection followed in the old source, and the block a jump left once
    /// the blocks are counted differently: its index may name another block now.
    pub(super) fn source_changed(&mut self, blocks_changed: bool) {
        self.selection_seen = None;
        if blocks_changed {
            self.link_origin = None;
            self.departure = None;
        }
    }
}

/// What a step at or against an end of its stops tells the reviewer, and the side to
/// nudge. Nothing between the ends.
fn boundary(
    (kind, plural): (&str, &str),
    count: usize,
    position: Option<usize>,
    direction: Direction,
) -> Option<(String, f32)> {
    let step = if direction == Direction::Forward {
        1.0
    } else {
        -1.0
    };
    let adjacent = if direction == Direction::Forward {
        "next"
    } else {
        "previous"
    };
    let blocked = position.is_none();
    if count == 0 {
        return Some((format!("No {plural} in this view."), step));
    }
    if count == 1 {
        let tail = if blocked {
            format!(" No {adjacent} {kind}.")
        } else {
            String::new()
        };
        return Some((
            format!("Only {kind} \u{b7} Start and end (1 of 1).{tail}"),
            step,
        ));
    }
    match position {
        None => Some((
            format!(
                "{} of {plural} \u{b7} No {adjacent} {kind}.",
                if direction == Direction::Forward {
                    "End"
                } else {
                    "Start"
                }
            ),
            step,
        )),
        Some(0) => Some((
            format!("Start of {plural} \u{b7} First {kind} (1 of {count})."),
            -1.0,
        )),
        Some(p) if p + 1 == count => Some((
            format!("End of {plural} \u{b7} Last {kind} ({count} of {count})."),
            1.0,
        )),
        Some(_) => None,
    }
}

impl Review {
    pub(crate) fn bookmark(&self) -> Option<Bookmark> {
        Some(Bookmark {
            block: self.session.current?,
            total: self.session.parsed.blocks.len(),
        })
    }

    pub(crate) fn revisit(&mut self, at: Bookmark) -> bool {
        if self.session.parsed.blocks.len() != at.total {
            return false;
        }
        self.nav.request(Command::Revisit(at.block));
        true
    }

    /// The current block's place among the document's blocks, counting from one.
    pub fn block_position(&self) -> Option<(usize, usize)> {
        self.bookmark().map(|at| (at.block + 1, at.total))
    }

    /// The current block; None only in a document without blocks.
    pub(super) fn current_block(&self) -> Option<&ReviewBlock> {
        self.session.current.map(|c| &self.session.parsed.blocks[c])
    }

    /// The key of the section holding the current block.
    pub fn current_section(&self) -> Option<&SectionKey> {
        Some(&self.current_block()?.section_key)
    }

    /// The start of the current block, as a source offset.
    pub fn current_block_start(&self) -> Option<usize> {
        Some(self.current_block()?.from)
    }

    /// Move to the block at a source offset, as choosing an outline heading does.
    pub fn go_to(&mut self, position: usize) {
        self.nav.request(Command::Position(position));
    }

    /// Set the reading position as soon as a restored tab has its first parse.
    pub(crate) fn resume(&mut self, position: usize) {
        if position <= self.session.source.len()
            && let Some(block) = self.session.parsed.block_at(position)
        {
            self.session.current = Some(block);
            // Use the same no-glide placement as a disk reload. A position near
            // the end must clamp to the new view rather than springing back.
            self.before_reload = (block != 0).then_some(crate::theme::space::S7);
        }
    }

    /// Whether a run belongs to the current block, for its accessible state.
    pub(super) fn in_current(&self, layout: &Layout, run: usize) -> bool {
        matches!((layout.runs[run].block, self.session.current), (Some(b), Some(c))
            if b == c || (self.session.within(b, c) && layout.task_for_block(c).is_none()))
    }

    /// Dispatch document navigation shortcuts to the navigator.
    pub(super) fn navigation_keys(&mut self, ui: &Ui) {
        self.nav.keys(ui);
    }

    /// Each frame before the document scrolls: follow the selection, run requested moves
    /// and apply reading focus. Returns the scroll area with any glide's offset for this
    /// frame.
    pub(super) fn navigate(&mut self, ctx: &Context, area: ScrollArea, height: f32) -> ScrollArea {
        let selection = self.session.text_selection.selection();
        if selection != self.nav.selection_seen {
            if let (Some(s), Some(layout)) = (selection, self.session.layout())
                && let Some(block) = layout.runs[s.focus.run].block
            {
                self.session.current = Some(block);
            }
            self.nav.selection_seen = selection;
        }
        self.prepare_focus(ctx, height);
        // Moves wait until the view has a size to place their targets in.
        if self.nav.scroll.ready() {
            for command in std::mem::take(&mut self.nav.pending) {
                self.run(ctx, command);
            }
        } else if !self.nav.pending.is_empty() {
            ctx.request_repaint();
        }
        self.glide(ctx, area)
    }

    fn run(&mut self, ctx: &Context, command: Command) {
        self.nav.announcement = None;
        self.nav.nudge = None;
        let said = match command {
            // A file may contain only document discussion.
            Command::WaitingOnReviewer(direction) => {
                self.step_waiting(ctx, direction);
                None
            }
            Command::FocusItem(item) => {
                if item < self.session.parsed.items.len() {
                    self.focus_item(ctx, item);
                }
                None
            }
            _ if self.session.parsed.blocks.is_empty() => return,
            Command::Block(direction) => self.step_block(ctx, direction),
            Command::Line(direction) => {
                self.step_line(ctx, direction);
                None
            }
            Command::Item(direction) => self.step_item(ctx, direction),
            Command::Sentence(direction) => self.step_sentence(ctx, direction),
            Command::Position(position) => {
                let position = position.max(self.session.parsed.blocks[0].from);
                self.session.current = self.session.parsed.block_at(position);
                self.scroll_current(ctx);
                None
            }
            Command::Follow(block) => {
                if block < self.session.parsed.blocks.len() {
                    self.nav.link_origin = self.session.current;
                    self.nav.departure = self.bookmark().filter(|at| at.block != block);
                    self.jump_to(ctx, block);
                }
                None
            }
            Command::Revisit(block) => {
                self.jump_to(ctx, block);
                None
            }
        };
        self.nav.completed(ctx, said);
    }

    /// Make a block current, without a selection, and bring it into view.
    fn jump_to(&mut self, ctx: &Context, block: usize) {
        if block < self.session.parsed.blocks.len() {
            self.session.text_selection.select(None);
            self.session.current = Some(block);
            self.scroll_current(ctx);
        }
    }

    fn step_block(&mut self, ctx: &Context, direction: Direction) -> Option<(String, f32)> {
        self.follow_view();
        let current = self.session.current?;
        let n = self.session.parsed.blocks.len();
        let next = if direction == Direction::Forward {
            (current + 1).min(n - 1)
        } else {
            current.saturating_sub(1)
        };
        self.jump_to(ctx, next);
        boundary(
            ("block", "blocks"),
            n,
            (next != current).then_some(next),
            direction,
        )
    }

    /// Select the sentence after the selection, or before it going back; without one, the
    /// sentence at the caret in the current block, or the block's first.
    fn step_sentence(&mut self, ctx: &Context, direction: Direction) -> Option<(String, f32)> {
        // Its ends count every sentence, so the whole document is laid out.
        self.session.finish_layout(ctx);
        if self.session.text_selection.selection().is_none() {
            self.follow_view();
        }
        let layout = self.session.layout()?;
        let all = selection::sentences(layout);
        let next = match self.session.text_selection.selection().map(|s| s.ordered()) {
            Some((_, end)) if direction == Direction::Forward => all
                .iter()
                .position(|(run, chars)| (*run, chars.end) > (end.run, end.ch)),
            Some((start, _)) => all
                .iter()
                .rposition(|(run, chars)| (*run, chars.start) < (start.run, start.ch)),
            None => match self
                .session
                .text_selection
                .caret()
                .filter(|c| self.in_current(layout, c.run))
            {
                Some(c) => all
                    .iter()
                    .rposition(|(run, chars)| *run == c.run && chars.start <= c.ch)
                    .or_else(|| {
                        all.iter()
                            .position(|(run, chars)| (*run, chars.start) >= (c.run, c.ch))
                    }),
                None => all
                    .iter()
                    .position(|(run, _)| self.in_current(layout, *run))
                    .or_else(|| {
                        all.iter()
                            .position(|(run, _)| layout.runs[*run].block > self.session.current)
                    }),
            },
        };
        if let Some(i) = next {
            let (run, chars) = all[i].clone();
            let sentence = Selection::new(
                Point {
                    run,
                    ch: chars.start,
                },
                Point { run, ch: chars.end },
            );
            let rect = sentence.map(|s| selection::bounds(layout, s));
            self.session.current = layout.runs[run].block.or(self.session.current);
            self.session.text_selection.select(sentence);
            if let Some(rect) = rect {
                self.show_rect(ctx, rect);
            }
        }
        boundary(("sentence", "sentences"), all.len(), next, direction)
    }

    fn step_item(&mut self, ctx: &Context, direction: Direction) -> Option<(String, f32)> {
        let current = self.session.current?;
        self.session.text_selection.select(None);
        let items = &self.session.parsed.items;
        let n = items.len();
        let next = match self.session.active_item().filter(|&i| i < n) {
            Some(i) if direction == Direction::Forward => (i + 1 < n).then_some(i + 1),
            Some(i) => i.checked_sub(1),
            None => {
                // A document comment, on no block, comes before every block.
                if direction == Direction::Forward {
                    items.iter().position(|i| i.block >= Some(current))
                } else {
                    items.iter().rposition(|i| i.block < Some(current))
                }
            }
        };
        if let Some(i) = next {
            self.focus_item(ctx, i);
        }
        boundary(("review item", "review items"), n, next, direction)
    }

    /// The previous or next thread waiting on the reviewer, wrapping at the ends.
    fn step_waiting(&mut self, ctx: &Context, direction: Direction) {
        let waiting: Vec<usize> = self.waiting_on_reviewer().collect();
        let n = waiting.len();
        if n == 0 {
            return;
        }
        let at = self
            .session
            .active_item()
            .and_then(|a| waiting.iter().position(|&w| w == a));
        let next = match at {
            Some(i) if direction == Direction::Forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None if direction == Direction::Forward => 0,
            None => n - 1,
        };
        self.focus_item(ctx, waiting[next]);
    }

    /// Select a review item, make its passage current and bring it into view; a
    /// document comment, on no block, leaves the current block alone.
    fn focus_item(&mut self, ctx: &Context, item: usize) {
        self.session.active = Some(super::Active::thread(item));
        let Some(block) = self.session.parsed.items[item].block else {
            self.glide_to(ctx, 0.0);
            self.nav.reveal = Some(Reveal::Rail);
            return;
        };
        self.session.extend_to_block(ctx, block);
        self.session.current = Some(block);
        if let Some(anchor) = self.session.layout().and_then(|l| l.anchors[item]) {
            let y = anchor.rect.top();
            let line = egui::Rect::from_x_y_ranges(
                0.0..=0.0,
                y..=y + crate::prose::Prose::current(ctx).line_height(),
            );
            if reading_focus::is_on(ctx) {
                self.show_rect(ctx, anchor.rect);
            } else {
                self.glide_to(ctx, self.centered_y(line));
            }
        } else {
            self.scroll_current(ctx);
        }
        self.nav.reveal = Some(Reveal::Rail);
    }

    /// Show a thread's anchor as stepping to the thread does, with its text selected,
    /// then return focus to the document.
    pub(super) fn locate(&mut self, ctx: &Context, item: usize) {
        self.focus_item(ctx, item);
        self.nav.reveal = Some(Reveal::Page);
        if let Some(layout) = self.session.layout() {
            let mut spans = layout.item_spans(item);
            let first = spans.next();
            let last = spans.last().or_else(|| first.clone());
            if let (Some((r0, a)), Some((r1, b))) = (first, last) {
                self.session.text_selection.select(Selection::new(
                    Point {
                        run: r0,
                        ch: a.start,
                    },
                    Point { run: r1, ch: b.end },
                ));
            }
        }
        super::return_to_document(ctx);
    }

    /// When the current block has left the view, the block nearest its middle takes
    /// over. A glide of our own is not the reviewer scrolling.
    fn follow_view(&mut self) {
        if let Some(layout) = self.session.layout.as_ref() {
            self.nav.follow_view(layout, &mut self.session.current);
        }
    }
}

impl NavState {
    fn follow_view(&self, layout: &Layout, current: &mut Option<usize>) {
        if self.scroll.gliding() {
            return;
        }
        // The view the document scrolls to this frame, in document space.
        let Some(view) = self.scroll.view_in_document(self.focus.mark()) else {
            return;
        };
        let visible =
            |r: &egui::Rect| r.is_positive() && r.max.y > view.min.y && r.min.y < view.max.y;
        if (*current)
            .and_then(|c| layout.blocks.get(c))
            .is_some_and(visible)
        {
            return;
        }
        let middle = view.center().y;
        let nearest = layout
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, r)| visible(r))
            .min_by(|a, b| {
                let d = |r: &egui::Rect| (r.center().y - middle).abs();
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|(i, _)| i);
        if nearest.is_some() {
            *current = nearest;
        }
    }
}

//! Lay out a ReviewDocument's Markdown tree as positioned galleys with a source range per
//! drawn character, in the reading typography theme.rs defines.
mod blocks;
mod diagrams;
mod images;
mod inline;
mod mdast;

use super::diagrams::Rendered;
use crate::{
    icons::Icon,
    prose::Prose,
    theme::{CONTROL_SM, NOTE_HEAD, Palette, space},
};
use blocks::BlockStyle;
use egui::{Color32, Context, Galley, Pos2, Rect, Stroke, Vec2, text::CCursor, vec2};
use mdast::number_footnotes;
pub(crate) use mdast::reference_key;
use readback_core::mdast::{Kind, alt};
use readback_core::source_map::CharSpan;
use readback_core::{Comparison, MarkKind, Markup, ReviewDocument, SectionKey, SourceRange};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// One laid-out piece of selectable text.
pub struct Run {
    /// For geometry; painting fetches it again from egui's cache (see paint).
    pub galley: Arc<Galley>,
    /// Top-left, relative to the document origin.
    pub pos: Pos2,
    /// Where each char came from.
    pub spans: Vec<CharSpan>,
    /// Review marks over this run.
    pub marks: Vec<MarkSpan>,
    /// Inline code char ranges, filled like a CSS inline background.
    pub code: Vec<(usize, usize)>,
    /// The navigation block that holds this run.
    pub block: Option<usize>,
    /// Links drawn in this run.
    pub links: Vec<Link>,
}

/// A review mark's chars in a run.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkSpan {
    /// The review item it belongs to; None for a bare highlight.
    pub item: Option<usize>,
    pub kind: MarkKind,
    pub chars: Range<usize>,
}

/// The connector brackets this rectangle. A passage aligns the note's
/// heading with a line, while a whole block aligns the two top edges.
#[derive(Clone, Copy)]
pub(super) struct NoteAnchor {
    pub rect: Rect,
    pub card_top: f32,
}

impl NoteAnchor {
    pub(super) fn block(rect: Rect) -> Self {
        Self {
            rect,
            card_top: rect.top(),
        }
    }
}

/// A block thread whose quoted selection is visible in the document.
pub(super) struct NoteQuote {
    pub label: String,
    pub body: String,
}

/// Bound the text laid out for a passage or suggestion preview.
pub(super) const QUOTE_LIMIT: usize = 140;

pub(super) fn quote_label(text: &str) -> String {
    let excerpt = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("“{excerpt}”")
}

/// A link's chars in its run and where it points.
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub href: Href,
}

/// Where a link points: a URL as written, or a footnote by its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Href {
    Url(String),
    Footnote(String),
}

/// A referenced footnote's definition as laid out: its key, its number and where its
/// control back to the reference goes, relative to the document.
pub struct Note {
    pub key: String,
    pub number: String,
    pub back: Rect,
}

/// Which Mermaid diagram a block is, for its Show source choice: the section holding it
/// and its place among that section's diagrams, so the choice holds through edits in
/// other sections and above it in its own.
pub type DiagramKey = (SectionKey, usize);

/// A control in the top-right corner of a diagram or code block.
pub(super) struct SourceControl {
    pub(super) action: SourceAction,
    pub(super) block: Option<usize>,
    pub(super) rect: Rect,
    pub(super) button: Rect,
}

pub(super) enum SourceAction {
    Toggle {
        key: DiagramKey,
        source: bool,
    },
    /// The code body is already in the run, without fences or visual wrapping.
    Copy {
        run: usize,
    },
}

impl SourceControl {
    const ROOM: f32 = CONTROL_SM + 2.0 * space::S2;

    fn new(action: SourceAction, block: Option<usize>, rect: Rect, right: f32) -> Self {
        let pos = rect.right_top() + vec2(-right - CONTROL_SM - space::S2, space::S2);
        Self {
            action,
            block,
            rect,
            button: Rect::from_min_size(pos, Vec2::splat(CONTROL_SM)),
        }
    }
}

impl Run {
    /// A saved quote must start and end on drawn character boundaries.
    /// A partial escape or a hidden link destination has no such passage.
    fn quoted_chars(&self, range: SourceRange) -> Option<Range<usize>> {
        let start = self
            .spans
            .iter()
            .position(|s| s.range().is_some_and(|r| r.from == range.from))?;
        let end = self
            .spans
            .iter()
            .rposition(|s| s.range().is_some_and(|r| r.to == range.to))?
            + 1;
        (start < end).then_some(start..end)
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.galley.size())
    }

    /// Where a char is drawn (an empty rect at its start), relative to the document.
    pub fn char_rect(&self, ch: usize) -> Rect {
        self.galley
            .pos_from_cursor(CCursor::new(ch))
            .translate(self.pos.to_vec2())
    }

    /// The row containing the marked character. At a soft wrap the insertion
    /// point can be on the preceding line, but the character is on the next.
    pub(super) fn anchor_line(&self, ch: usize, width: f32) -> NoteAnchor {
        let cursor = CCursor {
            prefer_next_row: true,
            ..CCursor::new(ch)
        };
        let row = self.galley.layout_from_cursor(cursor).row;
        let Some(row) = self.galley.rows.get(row) else {
            return NoteAnchor::block(Rect::from_min_size(self.pos, Vec2::ZERO));
        };
        let mut line = row.rect().translate(self.pos.to_vec2());
        // A narrower run can have more content to its right, e.g. another table cell.
        if self.galley.job.wrap.max_width < width {
            line.max.x = width;
        }
        NoteAnchor {
            rect: line,
            card_top: line.center().y - NOTE_HEAD,
        }
    }

    /// The text a link draws.
    pub fn link_text(&self, link: &Link) -> String {
        self.chars(link.from..link.to)
    }

    /// The drawn text of a range of the run's chars.
    pub fn chars(&self, chars: Range<usize>) -> String {
        self.galley
            .job
            .text
            .chars()
            .skip(chars.start)
            .take(chars.len())
            .collect()
    }

    /// Where a link's chars are drawn, one rect per row, relative to the document.
    pub fn link_rects(&self, link: &Link) -> impl Iterator<Item = Rect> {
        let at = self.pos.to_vec2();
        crate::rects::chars(&self.galley, link.from, link.to)
            .into_iter()
            .map(move |r| r.translate(at))
    }
}

pub(crate) enum Deco {
    Fill(Rect, Color32),
    Outline(Rect, Stroke),
    Text(Arc<Galley>, Pos2),
    /// A bullet: its centre and radius.
    Disc(Pos2, f32),
    /// A loaded image: where it is drawn, its loader URI and its alt text.
    Image(Rect, String, String),
    /// An icon, where it is drawn and its tint.
    Icon(Rect, Icon, Color32),
    /// A drawn Mermaid diagram and where it is drawn.
    Diagram(Rect, Arc<Rendered>),
    /// Why a diagram could not be drawn, under its source.
    Error(Arc<Galley>, Pos2),
}

/// What a layout depends on besides the source.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key {
    pub theme: egui::Theme,
    pub hinting: bool,
    pub pixels_per_point: f32,
    pub prose: Prose,
    pub width: f32,
}

/// A document laid out from the top, a few top-level blocks at a time: blocks above the
/// view first, then the rest over the following frames. Laid-out blocks never move.
pub struct Layout {
    pub key: Key,
    /// Tells this layout from every other, so what is gathered from one knows when the
    /// drawn text changed.
    pub id: u64,
    pub runs: Vec<Run>,
    pub(crate) decos: Vec<Deco>,
    /// The laid-out size, with the height estimated until layout is done.
    pub size: Vec2,
    /// Rect per ReviewDocument block, `Rect::NOTHING` until laid out.
    pub blocks: Vec<Rect>,
    /// Each item's first marked row, or the whole block out to the margin.
    /// None until laid out, or for an item on no block.
    pub(super) anchors: Vec<Option<NoteAnchor>>,
    pub(super) quotes: HashMap<usize, NoteQuote>,
    /// The footnote definitions laid out so far.
    pub notes: Vec<Note>,
    pub(super) source_controls: Vec<SourceControl>,
    pub(super) tasks: Vec<super::task::Task>,
    index: Index,
    cursor: Cursor,
}

/// What layout looks up as it goes, fixed for the layout.
struct Index {
    /// The body and the margin share a comparison for each visible suggestion.
    comparisons: Vec<OnceLock<Comparison>>,
    /// Top-level nodes in the order they are drawn: footnote definitions come last.
    order: Vec<usize>,
    block_of_path: HashMap<Vec<usize>, usize>,
    /// Each footnote identifier's number, in the order references are drawn.
    footnotes: HashMap<String, usize>,
    /// The document's folder, for images with relative paths.
    base: Option<PathBuf>,
    /// The diagrams the reviewer chose to show as source.
    sources: HashSet<DiagramKey>,
}

/// Where layout stopped.
#[derive(Default)]
struct Cursor {
    /// The next entry of the index's `order` to lay out.
    next: usize,
    y: f32,
    /// The margin owed below the last block, collapsed with the next one's.
    pending: f32,
    /// The furthest source offset the laid-out blocks reach: footnote definitions are
    /// laid out last, wherever they are in the source.
    reached: usize,
    /// The diagrams laid out so far in each section.
    diagrams: HashMap<SectionKey, usize>,
}

/// The horizontal span a block is laid out in.
#[derive(Clone, Copy)]
pub(super) struct Column {
    pub(super) x: f32,
    pub(super) w: f32,
}

/// A layout being continued: its index, and what it draws.
struct Builder<'a> {
    ctx: &'a Context,
    p: &'a Palette,
    doc: &'a ReviewDocument,
    prose: Prose,
    index: &'a Index,
    at: &'a mut Cursor,
    runs: &'a mut Vec<Run>,
    decos: &'a mut Vec<Deco>,
    blocks: &'a mut [Rect],
    notes: &'a mut Vec<Note>,
    source_controls: &'a mut Vec<SourceControl>,
    tasks: &'a mut Vec<super::task::Task>,
}

impl Layout {
    /// The link drawn at a point relative to the document.
    pub fn link_at(&self, pos: Pos2) -> Option<&Link> {
        self.runs
            .iter()
            .filter(|run| run.rect().contains(pos))
            .find_map(|run| {
                run.links
                    .iter()
                    .find(|link| run.link_rects(link).any(|r| r.contains(pos)))
            })
    }

    /// A layout at the key's text size, in a column as wide as its measure, with the
    /// diagrams in `sources` showing their source.
    pub fn new(
        doc: &ReviewDocument,
        key: Key,
        base: Option<PathBuf>,
        sources: &HashSet<DiagramKey>,
    ) -> Self {
        static LAYOUTS: AtomicU64 = AtomicU64::new(0);
        let top = &doc.mdast.children;
        let is_note = |i: &usize| matches!(top[*i].kind, Kind::FootnoteDefinition { .. });
        let order: Vec<usize> = (0..top.len())
            .filter(|i| !is_note(i))
            .chain((0..top.len()).filter(is_note))
            .collect();
        let mut footnotes = HashMap::new();
        for &i in &order {
            number_footnotes(&top[i], &mut footnotes);
        }
        Self {
            key,
            id: LAYOUTS.fetch_add(1, Ordering::Relaxed),
            runs: vec![],
            decos: vec![],
            size: vec2(key.width, 0.0),
            blocks: vec![Rect::NOTHING; doc.blocks.len()],
            anchors: vec![None; doc.items.len()],
            quotes: HashMap::new(),
            notes: vec![],
            source_controls: vec![],
            tasks: vec![],
            index: Index {
                comparisons: (0..doc.items.len()).map(|_| OnceLock::new()).collect(),
                order,
                block_of_path: doc
                    .blocks
                    .iter()
                    .enumerate()
                    .map(|(i, block)| (block.path.clone(), i))
                    .collect(),
                footnotes,
                base,
                sources: sources.clone(),
            },
            cursor: Cursor::default(),
        }
    }

    pub(super) fn comparison(&self, doc: &ReviewDocument, item: usize) -> Option<&Comparison> {
        let Markup::Suggestion { change, .. } = &doc.items[item].markup else {
            return None;
        };
        Some(self.index.comparisons[item].get_or_init(|| change.comparison()))
    }

    /// Review item whose marked ink contains a document-space point.
    pub fn mark_at(&self, at: Pos2) -> Option<usize> {
        self.runs
            .iter()
            .filter(|run| run.rect().contains(at))
            .find_map(|run| {
                run.marks
                    .iter()
                    .find(|m| {
                        crate::rects::ink(&run.galley, m.chars.start, m.chars.end)
                            .iter()
                            .any(|r| r.translate(run.pos.to_vec2()).contains(at))
                    })
                    .and_then(|m| m.item)
            })
    }

    /// Where a review item's marks are drawn: each run and its chars, in order.
    pub fn item_spans(&self, item: usize) -> impl Iterator<Item = (usize, Range<usize>)> + '_ {
        self.runs.iter().enumerate().flat_map(move |(r, run)| {
            run.marks
                .iter()
                .filter(move |m| m.item == Some(item))
                .map(move |m| (r, m.chars.clone()))
        })
    }

    pub fn done(&self) -> bool {
        self.cursor.next >= self.index.order.len()
    }

    /// Lay out the top-level blocks that start above `until_y`, then more until
    /// `deadline`, and anchor the items they draw.
    pub fn extend(&mut self, ctx: &Context, doc: &ReviewDocument, until_y: f32, deadline: Instant) {
        self.lay_out(ctx, doc, |b| b.at.y < until_y || Instant::now() < deadline);
    }

    /// Lay out the top-level blocks up to the one that draws `block`, for a move there.
    pub fn extend_to_block(&mut self, ctx: &Context, doc: &ReviewDocument, block: usize) {
        if self.blocks.get(block).is_some_and(|r| *r == Rect::NOTHING) {
            self.lay_out(ctx, doc, |b| b.blocks[block] == Rect::NOTHING);
        }
    }

    /// Rebuild as far as the end of a selection after reflowing the text.
    pub(super) fn extend_to_run(&mut self, ctx: &Context, doc: &ReviewDocument, run: usize) {
        if run >= self.runs.len() {
            self.lay_out(ctx, doc, |b| b.runs.len() <= run);
        }
    }

    /// Lay out top-level blocks, at least one, while `more` holds, and anchor the items
    /// they draw.
    fn lay_out(
        &mut self,
        ctx: &Context,
        doc: &ReviewDocument,
        more: impl Fn(&Builder<'_>) -> bool,
    ) {
        if self.done() {
            return;
        }
        let p = &Palette::current(ctx);
        let top = &doc.mdast.children;
        let width = self.key.width;
        let (first_run, first) = (self.runs.len(), self.cursor.next);
        let order = &self.index.order;
        let mut b = Builder {
            ctx,
            p,
            doc,
            prose: self.key.prose,
            index: &self.index,
            at: &mut self.cursor,
            runs: &mut self.runs,
            decos: &mut self.decos,
            blocks: &mut self.blocks,
            notes: &mut self.notes,
            source_controls: &mut self.source_controls,
            tasks: &mut self.tasks,
        };
        let style = BlockStyle {
            color: p.text,
            block: None,
            in_item: false,
            last_in_item: false,
            done: false,
            ordered_depth: 0,
        };
        let col = Column { x: 0.0, w: width };
        let mut path = vec![];
        while b.at.next < order.len() && (b.at.next == first || more(&b)) {
            let node = order[b.at.next];
            path.push(node);
            b.block(&top[node], &mut path, col, style);
            path.pop();
            b.at.next += 1;
            b.at.reached = b.at.reached.max(top[node].span.1);
        }
        let Cursor {
            next,
            y,
            pending,
            reached,
            ..
        } = *b.at;
        let height = if next < order.len() {
            // Grow the laid-out height by the share of the document still to come.
            let reached = reached.max(1) as f32;
            y * (doc.clean.text.len().max(1) as f32 / reached).max(1.0)
        } else {
            y + pending
        };
        self.size = vec2(width, height);
        self.anchor(doc, first_run);
    }

    /// Anchor the items not yet anchored: at their first mark in the runs from `first_run`
    /// on, or else at their block once it is laid out. A block's marks are laid out with
    /// it, so a mark never comes after its block.
    fn anchor(&mut self, doc: &ReviewDocument, first_run: usize) {
        for run in &self.runs[first_run..] {
            for m in &run.marks {
                if let Some(i) = m.item {
                    self.anchors[i]
                        .get_or_insert_with(|| run.anchor_line(m.chars.start, self.size.x));
                }
            }
        }
        for (i, item) in doc.items.iter().enumerate() {
            let Some(block) = item.block else { continue };
            if self.anchors[i].is_some() || self.blocks[block] == Rect::NOTHING {
                continue;
            }
            self.anchors[i] = self
                .anchor_quote(doc, i, block, first_run)
                .or_else(|| self.block_anchor(block));
        }
    }

    /// A quoted cell or code passage has no inline CriticMarkup. Give it
    /// the same hit area, selection and connector as a highlight.
    fn anchor_quote(
        &mut self,
        doc: &ReviewDocument,
        item: usize,
        block: usize,
        first_run: usize,
    ) -> Option<NoteAnchor> {
        let (range, body) = doc.quoted_selection(item)?;
        for run in &mut self.runs[first_run..] {
            if run.block != Some(block) {
                continue;
            }
            let Some(chars) = run.quoted_chars(range) else {
                continue;
            };
            let line = run.anchor_line(chars.start, self.size.x);
            let excerpt = run.chars(chars.start..chars.end.min(chars.start + QUOTE_LIMIT));
            self.quotes.insert(
                item,
                NoteQuote {
                    label: quote_label(&excerpt),
                    body: body.to_owned(),
                },
            );
            run.marks.push(MarkSpan {
                item: Some(item),
                kind: MarkKind::Highlight,
                chars,
            });
            return Some(line);
        }
        None
    }

    pub(super) fn block_anchor(&self, block: usize) -> Option<NoteAnchor> {
        let rect = self.blocks[block];
        (rect != Rect::NOTHING).then(|| NoteAnchor::block(rect.with_max_x(self.size.x)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_starting_at_a_soft_wrap_attaches_to_the_next_row() {
        egui::__run_test_ui(|ui| {
            let width = 80.0;
            let galley = ui.painter().layout(
                "First line followed by a second line".into(),
                egui::FontId::proportional(16.0),
                Color32::WHITE,
                width,
            );
            let start = galley.rows[0].glyphs.len();
            let run = Run {
                galley,
                pos: egui::pos2(10.0, 50.0),
                spans: vec![],
                marks: vec![],
                code: vec![],
                block: None,
                links: vec![],
            };
            let second = run.galley.rows[1].rect().translate(run.pos.to_vec2());
            assert_eq!(run.anchor_line(start, width).rect, second);
            // A table cell occupies only part of the column.
            assert_eq!(run.anchor_line(start, 400.0).rect.right(), 400.0);
        });
    }
}

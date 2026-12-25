//! One reading column. Keep rendered byte ranges until paint so search, page turns
//! and resizing agree even when a phrase spans several styles and terminal rows.
use super::{
    block::{Block, Display, Format, Ink, Origin},
    figures,
    images::Assets,
    syntax,
    text::{clean, wrap},
};
use ratatui_core::style::Modifier;
use readback_core::{
    Projected, Projection, ReviewDocument, ReviewSummary, TaskMarker,
    mdast::{self, AlertKind, Kind, Node},
};
use std::{borrow::Cow, collections::BTreeMap, ops::Range};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Point {
    pub block: usize,
    pub byte: usize,
}

/// A Markdown reference and the block that defines its note on this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Citation {
    pub point: Point,
    pub definition: usize,
}

impl Citation {
    pub(super) fn label(self, page: &Page) -> &str {
        page.blocks[self.definition]
            .definition
            .as_deref()
            .unwrap_or_default()
    }

    pub(super) fn text(self, page: &Page) -> &str {
        let text = &page.blocks[self.definition].text;
        text.strip_prefix(&format!("[{}] ", self.label(page)))
            .unwrap_or(text)
    }
}

pub(super) struct Row {
    pub block: usize,
    pub range: Range<usize>,
    pub line: usize,
}

fn wrapped(block: &Block, id: usize, width: usize) -> impl Iterator<Item = Row> {
    let available = width.saturating_sub(block.first.width()).max(2);
    let mut line = 0;
    wrap(&block.text, available).into_iter().map(move |range| {
        if range.start > 0 && block.text.as_bytes()[range.start - 1] == b'\n' {
            line += 1;
        }
        Row {
            block: id,
            range,
            line,
        }
    })
}

/// Most blocks only need new line breaks. Keep the input for the few whose
/// contents depend on the viewport. The projected tree is temporary.
enum Figure {
    Original(usize),
    Projected(Box<Node>),
}

fn figure(n: &Node, width: usize, images: &mut Assets, room: Option<usize>) -> Option<Block> {
    let mut b = Block::default();
    let base = Format::default();
    match &n.kind {
        Kind::Table { align } => b.table(n, width, align),
        Kind::ThematicBreak => b.push(&"─".repeat(width.min(22)), base.ink(Ink::Rule)),
        Kind::Code {
            value,
            lang: Some(lang),
            closed: true,
            ..
        } if lang.eq_ignore_ascii_case("mermaid") => {
            if let Some(diagram) = figures::render(value, width) {
                return Some(diagram);
            }
            syntax::code(&mut b, lang, value);
        }
        Kind::Paragraph
            if let [image] = n.children.as_slice()
                && let Kind::Image { url, alt } = &image.kind =>
        {
            let picture = images.preview(url, width, room)?;
            b.push(&"\n".repeat(picture.rows()), base);
            b.push(
                if alt.is_empty() { url } else { alt },
                base.ink(Ink::Muted).with(Modifier::ITALIC),
            );
            b.display = Display::Image(picture);
        }
        _ => return None,
    }
    Some(b)
}

pub(super) struct Expanded {
    pub width: usize,
    pub rows: Vec<Row>,
    pub replacement: Option<Block>,
}

impl Expanded {
    pub(super) fn new(page: &Page, id: usize, width: usize, replacement: Option<Block>) -> Self {
        let block = replacement.as_ref().unwrap_or(&page.blocks[id]);
        let rows = wrapped(block, id, width).collect();
        Self {
            width,
            rows,
            replacement,
        }
    }
}

pub(super) fn markdown_source(text: &str) -> Block {
    let mut block = Block::default();
    syntax::code(&mut block, "md", text.trim_end_matches(['\r', '\n']));
    block
}

/// Map offsets from the tree being drawn back to the same source revision.
struct Source<'a> {
    doc: &'a ReviewDocument,
    projected: Option<Projected<'a>>,
}

impl<'a> Source<'a> {
    fn new(doc: &'a ReviewDocument, side: Projection, summary: &ReviewSummary) -> Self {
        Self {
            doc,
            projected: (summary.suggestions > 0).then(|| doc.clean.project(side)),
        }
    }

    fn offset(&self, at: usize) -> Option<usize> {
        match &self.projected {
            Some(view) => view.source_at(at),
            None => self.doc.clean.to_source.get(at).copied(),
        }
    }

    fn block(&self, at: usize) -> Option<usize> {
        self.doc.block_at(self.offset(at)?)
    }

    fn origin(&self, node: &Node) -> Origin {
        let (start, end) = node.span;
        let Some(from) = self.offset(start) else {
            return Origin::Unmapped;
        };
        let Some(id) = self.doc.block_at(from) else {
            return Origin::Unmapped;
        };
        let block = &self.doc.blocks[id];
        // Map the last included byte, since closing markup can intervene
        // before the next visible byte.
        if start < end
            && from == block.from
            && self
                .offset(end - 1)
                .is_some_and(|last| last + 1 == block.to)
        {
            Origin::Whole(id)
        } else {
            Origin::Nearby(id)
        }
    }

    fn task(&self, at: usize) -> TaskMarker {
        match &self.projected {
            Some(view) => self.doc.projected_task_marker(view, at),
            None => self.doc.task_marker(at),
        }
    }
}

/// Use Core's IDs, including its duplicate numbering. Section shortcuts omit
/// some levels, and a heading inside a list is part of the rendered list item.
pub(super) fn heading_source(doc: &ReviewDocument, slug: &str) -> Option<usize> {
    let section = doc
        .sections
        .iter()
        .find(|s| s.level > 0 && s.slug == slug)?;
    doc.block_at(section.from)
}

/// Check a new reader's original view before opening a pane. No wrapping or
/// loading image files is needed to see which headings it can display.
pub(super) fn initial_heading(doc: &ReviewDocument, slug: &str) -> Option<usize> {
    let id = heading_source(doc, slug)?;
    let source = Source::new(doc, Projection::Original, &doc.summary());
    let visible = if let Some(view) = &source.projected {
        mdast::parse(&view.text).is_some_and(|tree| {
            tree.children.iter().any(|node| {
                matches!(node.kind, Kind::Heading { .. }) && source.block(node.span.0) == Some(id)
            })
        })
    } else {
        doc.blocks[id].path.len() == 1
    };
    visible.then_some(id)
}

#[derive(Default)]
pub(super) struct Suggestion {
    /// Where this side starts in the projected Markdown, if it is present.
    pub start: Option<usize>,
    pub comparison: std::cell::OnceCell<readback_core::Comparison>,
}

#[derive(Default)]
pub(super) struct Page {
    pub width: usize,
    pub blocks: Vec<Block>,
    pub rows: Vec<Option<Row>>,
    pub starts: Vec<usize>,
    pub headings: Vec<usize>,
    pub sections: Vec<usize>,
    definitions: BTreeMap<String, usize>,
    figures: BTreeMap<usize, Figure>,
    /// Item index to screen block, including items invisible in this projection.
    pub notes: Vec<usize>,
    /// Counts for the whole document, including items hidden in this projection.
    pub summary: ReviewSummary,
    /// Empty without suggestions. Otherwise indexed by item, just like notes.
    pub suggestions: Vec<Suggestion>,
    /// Discussions by rendered block, in reading order.
    pub threads: BTreeMap<usize, Vec<usize>>,
}

impl Page {
    pub(super) fn new(
        doc: &ReviewDocument,
        side: Projection,
        width: usize,
        images: &mut Assets,
    ) -> Self {
        let mut page = Self {
            width,
            summary: doc.summary(),
            ..Self::default()
        };
        let source = Source::new(doc, side, &page.summary);
        if let Some(projected) = &source.projected {
            if let Some(tree) = mdast::parse(&projected.text) {
                page.collect(tree.children.into_iter().map(Cow::Owned), images, &source);
            } else {
                let mut block = Block::default();
                block.push(&projected.text, Format::default());
                page.add(block);
            }
        } else {
            page.collect(
                doc.mdast.children.iter().map(Cow::Borrowed),
                images,
                &source,
            );
        }
        if page.blocks.is_empty() {
            let mut blank = Block::default();
            blank.push(
                if doc.items.is_empty() {
                    "Empty document"
                } else {
                    "No visible text · . review"
                },
                Format::default().ink(Ink::Muted),
            );
            page.add(blank);
        }
        // Skip a solitary document title in the running contents. The outline
        // still lists every heading, including nested subsections.
        let depth = page
            .headings
            .iter()
            .map(|&i| page.blocks[i].heading)
            .min()
            .unwrap_or(1);
        page.sections = page
            .headings
            .iter()
            .copied()
            .filter(|&i| page.blocks[i].heading == depth)
            .collect();
        if page.sections.len() == 1 {
            let children: Vec<_> = page
                .headings
                .iter()
                .copied()
                .filter(|&i| page.blocks[i].heading == depth + 1)
                .collect();
            page.sections = if children.len() >= 2 {
                children
            } else {
                page.headings.clone()
            };
        }
        page.notes = doc
            .items
            .iter()
            .map(|item| page.at_source(item.block))
            .collect();
        if page.has_suggestions() {
            page.suggestions
                .resize_with(page.notes.len(), Default::default);
            let mut omitted = 0;
            for mark in &doc.clean.marks {
                if !side.keeps(mark.kind) {
                    omitted += mark.range.to - mark.range.from;
                } else if let Some(item) = mark.item {
                    page.suggestions[item].start = Some(mark.range.from - omitted);
                }
            }
        }
        for (i, &block) in page.notes.iter().enumerate() {
            page.threads.entry(block).or_default().push(i);
        }
        page
    }

    pub(super) fn has_suggestions(&self) -> bool {
        self.summary.suggestions > 0
    }

    pub(super) fn has_footnotes(&self) -> bool {
        !self.definitions.is_empty()
    }

    pub(super) fn citations(&self, block: usize) -> impl Iterator<Item = Citation> + '_ {
        self.blocks[block]
            .references
            .iter()
            .filter_map(move |reference| {
                Some(Citation {
                    point: Point {
                        block,
                        byte: reference.at,
                    },
                    definition: *self.definitions.get(&reference.label.to_lowercase())?,
                })
            })
    }

    pub(super) fn visible_citations(
        &self,
        rows: Range<usize>,
    ) -> impl Iterator<Item = Citation> + '_ {
        self.rows[rows].iter().flatten().flat_map(|row| {
            self.citations(row.block)
                .filter(move |c| row.range.contains(&c.point.byte))
        })
    }

    pub(super) fn at_source(&self, source: Option<usize>) -> usize {
        self.blocks
            .partition_point(|b| b.origin.position() < source)
            .min(self.blocks.len() - 1)
    }

    /// Unlike reading positions, a hidden heading must never fall forward to
    /// the next visible block.
    pub(super) fn heading_at(&self, source: usize) -> Option<usize> {
        self.headings
            .iter()
            .copied()
            .find(|&i| self.blocks[i].origin.position() == Some(source))
    }

    pub(super) fn resize_figure(
        &self,
        id: usize,
        doc: &ReviewDocument,
        images: &mut Assets,
        size: (usize, usize),
    ) -> Option<Block> {
        let node = match self.figures.get(&id)? {
            Figure::Original(index) => &doc.mdast.children[*index],
            Figure::Projected(node) => node,
        };
        let (width, height) = size;
        // Leave a row for the caption.
        figure(node, width, images, Some(height - 1))
    }

    fn add(&mut self, block: Block) {
        let id = self.blocks.len();
        if let Some(label) = &block.definition {
            self.definitions.entry(label.to_lowercase()).or_insert(id);
        }
        if let Some(prev) = self.blocks.last()
            && !(block.list && prev.list)
        {
            self.rows.push(None);
        }
        if block.heading > 0 {
            self.headings.push(id);
        }
        self.starts.push(self.rows.len());
        self.rows.extend(wrapped(&block, id, self.width).map(Some));
        self.blocks.push(block);
    }

    fn collect<'a>(
        &mut self,
        nodes: impl Iterator<Item = Cow<'a, Node>>,
        images: &mut Assets,
        source: &Source<'_>,
    ) {
        for (index, node) in nodes.enumerate() {
            if let Some(mut b) = figure(&node, self.width, images, None) {
                b.origin = source.origin(&node);
                let input = match node {
                    Cow::Owned(node) => Figure::Projected(Box::new(node)),
                    Cow::Borrowed(_) => Figure::Original(index),
                };
                self.figures.insert(self.blocks.len(), input);
                self.add(b);
            } else {
                self.collect_text(&node, source, "");
            }
        }
    }

    fn collect_text(&mut self, n: &Node, source: &Source<'_>, indent: &str) {
        let mut b = Block {
            origin: source.origin(n),
            pieces: source.projected.as_ref().map(|_| Vec::new()),
            first: indent.to_owned(),
            ..Block::default()
        };
        let base = Format::default();
        let mut style = base;
        match &n.kind {
            Kind::Frontmatter => return,
            Kind::List { ordered, start } => {
                for (i, c) in n.children.iter().enumerate() {
                    let label = match c.kind {
                        Kind::ListItem {
                            checked: Some(true),
                            ..
                        } => "☑ ".into(),
                        Kind::ListItem {
                            checked: Some(false),
                            ..
                        } => "☐ ".into(),
                        _ if *ordered => format!("{}. ", start.saturating_add(i)),
                        _ => "• ".into(),
                    };
                    self.collect_text(c, source, &format!("{indent}{label}"));
                }
                return;
            }
            Kind::ListItem { marker, .. } => {
                // A list item can have several paragraphs on either side of a nested list.
                b.list = true;
                b.task = marker.map(|at| source.task(at));
                b.rest = " ".repeat(b.first.width());
                for child in &n.children {
                    if matches!(child.kind, Kind::List { .. }) {
                        let nested = " ".repeat(b.first.width().min(self.width / 3));
                        if !b.text.is_empty() || b.task.is_some() {
                            // Neither fragment represents the whole parent.
                            b.origin = Origin::nearby(b.origin.position());
                            self.add(b);
                        }
                        self.collect_text(child, source, &nested);
                        b = Block {
                            origin: Origin::nearby(source.block(child.span.1)),
                            pieces: source.projected.as_ref().map(|_| Vec::new()),
                            first: nested.clone(),
                            rest: nested,
                            list: true,
                            ..Block::default()
                        };
                    } else {
                        if matches!(child.kind, Kind::Paragraph | Kind::Code { .. })
                            && !b.text.is_empty()
                        {
                            b.push("\n", base);
                        }
                        b.inline(child, style);
                    }
                }
                if !b.text.is_empty() || b.task.is_some() {
                    self.add(b);
                }
                return;
            }
            Kind::Heading { depth } => {
                b.heading = *depth;
                style = match depth {
                    1 => base.with(Modifier::BOLD),
                    2 => base.ink(Ink::Heading).with(Modifier::BOLD),
                    3 => base.with(Modifier::BOLD),
                    _ => base.ink(Ink::Code).with(Modifier::BOLD | Modifier::ITALIC),
                };
            }
            Kind::Code { value, lang, .. } => {
                syntax::code(&mut b, lang.as_deref().unwrap_or_default(), value);
                self.add(b);
                return;
            }
            Kind::Blockquote | Kind::Alert { .. } => {
                if let Kind::Alert { kind } = &n.kind {
                    let ink = match kind {
                        AlertKind::Note => Ink::Accent,
                        AlertKind::Tip => Ink::Green,
                        AlertKind::Important => Ink::Violet,
                        AlertKind::Warning => Ink::Amber,
                        AlertKind::Caution => Ink::Red,
                    };
                    b.display = Display::Alert(ink);
                    b.first = "▌ ".into();
                    b.push(
                        &format!("{}\n", kind.title()),
                        base.ink(ink).with(Modifier::BOLD),
                    );
                } else {
                    b.display = Display::Quote;
                    b.first = "│ ".into();
                    style = base.ink(Ink::Code).with(Modifier::ITALIC);
                }
                b.rest = b.first.clone();
            }
            Kind::FootnoteDefinition { label } => {
                b.definition = Some(clean(label));
                b.push(&format!("[{label}] "), base.ink(Ink::Link))
            }
            _ => {}
        }
        b.inline(n, style);
        self.add(b);
    }

    /// Exclusive end in document rows, without the inter-block separator.
    pub(super) fn end(&self, block: usize) -> usize {
        self.row(Point {
            block,
            byte: usize::MAX,
        }) + 1
    }

    pub(super) fn row(&self, point: Point) -> usize {
        let start = self.starts[point.block];
        let end = self
            .starts
            .get(point.block + 1)
            .copied()
            .unwrap_or(self.rows.len());
        let after = self.rows[start..end]
            .partition_point(|r| r.as_ref().is_some_and(|r| r.range.start <= point.byte));
        start + after.saturating_sub(1)
    }

    pub(super) fn point(&self, row: usize) -> Point {
        self.rows[row..]
            .iter()
            .flatten()
            .next()
            .map(|r| Point {
                block: r.block,
                byte: r.range.start,
            })
            .unwrap_or_default()
    }
}

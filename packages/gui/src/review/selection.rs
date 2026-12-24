//! Review's selection model: points between drawn characters, and how a selection
//! resolves to a source range.
use super::layout::Layout;
use crate::rects;
use egui::{Pos2, Rect, vec2};
use readback_core::mdast::{Kind, Node};
use readback_core::source_map::CharSpan;
use readback_core::{CleanText, ReviewDocument, SourceRange};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// A boundary between drawn characters: run index and char index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub run: usize,
    pub ch: usize,
}

/// Where the reviewer is in the drawn text; only one of these at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TextSelection {
    #[default]
    Empty,
    /// Where a click that selected nothing left off: Shift-click extends from it, and s
    /// starts at its sentence.
    Caret(Point),
    Selected(Selection),
    /// The primary button is held: the gesture's anchor, and what it selects so far.
    Dragging {
        anchor: Point,
        selection: Option<Selection>,
    },
}

impl TextSelection {
    /// The last run needed to keep this gesture valid after a reflow.
    pub(super) fn last_run(self) -> Option<usize> {
        match self {
            Self::Empty => None,
            Self::Caret(p)
            | Self::Dragging {
                anchor: p,
                selection: None,
            } => Some(p.run),
            Self::Selected(s)
            | Self::Dragging {
                selection: Some(s), ..
            } => Some(s.ordered().1.run),
        }
    }

    pub(super) fn selection(&self) -> Option<Selection> {
        match *self {
            Self::Selected(s) => Some(s),
            Self::Dragging { selection, .. } => selection,
            Self::Empty | Self::Caret(_) => None,
        }
    }

    pub(super) fn caret(&self) -> Option<Point> {
        match *self {
            Self::Caret(c) => Some(c),
            _ => None,
        }
    }

    pub(super) fn dragging(&self) -> bool {
        matches!(self, Self::Dragging { .. })
    }

    /// Select `selection`, or nothing; either ends a gesture and leaves no caret.
    pub(super) fn select(&mut self, selection: Option<Selection>) {
        *self = selection.map_or(Self::Empty, Self::Selected);
    }
}

/// Drawn text from `anchor`, where the selection started, to `focus`, where it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub focus: Point,
}

impl Selection {
    /// The selection between two points; None when they are the same.
    pub fn new(anchor: Point, focus: Point) -> Option<Self> {
        (anchor != focus).then_some(Self { anchor, focus })
    }

    pub fn ordered(&self) -> (Point, Point) {
        (self.anchor.min(self.focus), self.anchor.max(self.focus))
    }

    /// The chars of a run the selection covers, when it touches the run.
    pub fn chars_in(&self, layout: &Layout, run: usize) -> Option<Range<usize>> {
        let (a, b) = self.ordered();
        (a.run..=b.run).contains(&run).then(|| {
            let len = layout.runs[run].spans.len();
            let end = if run == b.run { b.ch.min(len) } else { len };
            let start = if run == a.run { a.ch.min(end) } else { 0 };
            start..end
        })
    }

    /// Each run the selection touches and the chars it covers there, in document order.
    pub fn runs(self, layout: &Layout) -> impl DoubleEndedIterator<Item = (usize, Range<usize>)> {
        let (a, b) = self.ordered();
        (a.run..=b.run).filter_map(move |r| Some((r, self.chars_in(layout, r)?)))
    }
}

/// The point nearest a document position: the closest run, then the char under x.
pub fn hit(layout: &Layout, pos: Pos2) -> Option<Point> {
    let distance = |run: &super::layout::Run| {
        let r = run.rect().expand2(vec2(0.0, 0.5));
        let dy = (r.min.y - pos.y).max(pos.y - r.max.y).max(0.0);
        let dx = (r.min.x - pos.x).max(pos.x - r.max.x).max(0.0);
        dy * 1000.0 + dx
    };
    let (run, r) = layout
        .runs
        .iter()
        .enumerate()
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
    let c = r.galley.cursor_from_pos(pos - r.pos);
    Some(Point { run, ch: c.index.0 })
}

/// The source spans of the selected chars, in document order.
fn spans(layout: &Layout, sel: Selection) -> impl DoubleEndedIterator<Item = CharSpan> + '_ {
    sel.runs(layout)
        .flat_map(|(r, chars)| layout.runs[r].spans[chars].iter().copied())
}

/// The source range a selection resolves to. One with an end inside a literal (code,
/// escapes) takes in the whole literal.
pub fn source_range(
    layout: &Layout,
    literals: &[SourceRange],
    sel: Selection,
) -> Option<SourceRange> {
    let (from, to) = ends(layout, sel)?;
    Some(widen(SourceRange { from, to }, literals))
}

/// The source bytes from a selection's first drawn char to its last.
fn ends(layout: &Layout, sel: Selection) -> Option<(usize, usize)> {
    let (a, b) = sel.ordered();
    if a == b {
        return None;
    }
    // Adjacent changes in a substitution can interleave original and
    // proposed words on screen. Include every selected source byte even
    // when the last selected word precedes the first in the file.
    if a.run == b.run && layout.runs[a.run].marks.len() >= 2 {
        let mut selected = spans(layout, sel).filter_map(CharSpan::range);
        let first = selected.next()?;
        return Some(selected.fold((first.from, first.to), |(from, to), r| {
            (from.min(r.from), to.max(r.to))
        }));
    }
    let (first_run, last_run) = (&layout.runs[a.run].spans, &layout.runs[b.run].spans);
    // A point after a run's last char starts after it; one before a run's first char
    // ends before it, so a selection across a block boundary keeps the boundary.
    let start = match first_run.last().and_then(|s| s.range()) {
        Some(r) if a.ch >= first_run.len() => r.to,
        _ => spans(layout, sel).find_map(CharSpan::range)?.from,
    };
    let end = match last_run.first().and_then(|s| s.range()) {
        Some(r) if b.ch == 0 => r.from,
        _ => spans(layout, sel).rev().find_map(CharSpan::range)?.to,
    };
    (start < end).then_some((start, end))
}

/// `range` grown until no span in `spans` overlaps it without lying inside it.
fn widen(mut range: SourceRange, spans: &[SourceRange]) -> SourceRange {
    loop {
        let before = range;
        for s in spans {
            if s.from < range.to && s.to > range.from {
                range.from = range.from.min(s.from);
                range.to = range.to.max(s.to);
            }
        }
        if range == before {
            return range;
        }
    }
}

/// The Markdown source a selection covers, for Copy as Markdown: from its first drawn
/// char to its last, widened so it cuts no review markup (with its thread), literal or
/// inline construct (a link, emphasis, code, an image) in half.
pub fn markdown_range(
    layout: &Layout,
    doc: &ReviewDocument,
    sel: Selection,
) -> Option<SourceRange> {
    let (from, to) = ends(layout, sel)?;
    let mut spans = doc.literals.clone();
    spans.extend(doc.items.iter().map(|i| SourceRange {
        from: i.offset,
        to: i.end_offset,
    }));
    inline_spans(&doc.mdast, &doc.clean, &mut spans);
    Some(widen(SourceRange { from, to }, &spans))
}

/// The source ranges of the inline constructs under `node`.
fn inline_spans(node: &Node, clean: &CleanText, out: &mut Vec<SourceRange>) {
    if matches!(
        node.kind,
        Kind::Emphasis
            | Kind::Strong
            | Kind::Delete
            | Kind::Link { .. }
            | Kind::Image { .. }
            | Kind::InlineCode { .. }
            | Kind::FootnoteReference { .. }
            | Kind::Html { .. }
    ) {
        out.push(clean.source_range(readback_core::CleanRange {
            from: node.span.0,
            to: node.span.1,
        }));
    }
    for child in &node.children {
        inline_spans(child, clean, out);
    }
}

/// The drawn text of a selection, one line per run.
pub fn selected_text(layout: &Layout, sel: Selection) -> String {
    sel.runs(layout)
        .map(|(r, chars)| layout.runs[r].chars(chars))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The point before the drawn char whose source starts at `offset`, or with
/// `end` after the one whose source ends there.
pub fn point_at(layout: &Layout, offset: usize, end: bool) -> Option<Point> {
    layout.runs.iter().enumerate().find_map(|(run, r)| {
        r.spans.iter().enumerate().find_map(|(i, &s)| {
            let r = s.range()?;
            let hit = if end {
                r.to == offset
            } else {
                r.from == offset
            };
            hit.then_some(Point {
                run,
                ch: if end { i + 1 } else { i },
            })
        })
    })
}

/// The bounds of a selection's drawn chars, in document space.
pub fn bounds(layout: &Layout, sel: Selection) -> Rect {
    sel.runs(layout)
        .flat_map(|(r, chars)| {
            let run = &layout.runs[r];
            rects::chars(&run.galley, chars.start, chars.end)
                .into_iter()
                .map(|rect| rect.translate(run.pos.to_vec2()))
        })
        .fold(Rect::NOTHING, |acc, r| acc.union(r))
}

/// The sentences Review draws, in document order: each run's (Unicode's sentence
/// boundaries, UAX #29) as its chars without the space around them. A sentence never
/// crosses a run, so never a block; text outside any block, or drawn from no source,
/// has none.
pub fn sentences(layout: &Layout) -> Vec<(usize, Range<usize>)> {
    let mut found = vec![];
    for (run, r) in layout.runs.iter().enumerate() {
        if r.block.is_none() {
            continue;
        }
        let text = &r.galley.job.text;
        // Sentences come in order, so the char count carries on from the last one.
        let (mut byte, mut ch) = (0, 0);
        let mut ch_at = |at: usize| {
            ch += text[byte..at].chars().count();
            byte = at;
            ch
        };
        for (at, s) in text.split_sentence_bound_indices() {
            if s.trim().is_empty() {
                continue;
            }
            let from = at + (s.len() - s.trim_start().len());
            let to = at + s.trim_end().len();
            let chars = ch_at(from)..ch_at(to);
            let drawn = r.spans.get(chars.clone()).unwrap_or_default();
            if drawn.iter().any(|s| s.range().is_some()) {
                found.push((run, chars));
            }
        }
    }
    found
}

/// The word around a point, as a double-click selects it; None between words.
pub fn word_at(layout: &Layout, at: Point) -> Option<Selection> {
    let text = &layout.runs[at.run].galley.job.text;
    let byte = text
        .char_indices()
        .nth(at.ch)
        .map_or(text.len(), |(i, _)| i);
    let word = crate::words::word_at(text, byte)?;
    let ch = |byte: usize| text[..byte].chars().count();
    Selection::new(
        Point {
            run: at.run,
            ch: ch(word.start),
        },
        Point {
            run: at.run,
            ch: ch(word.end),
        },
    )
}

impl super::DocumentSession {
    pub(super) fn map_selection(&self, sel: Selection) -> Option<SourceRange> {
        let layout = self.layout.as_ref()?;
        let (a, b) = sel.ordered();
        let blocked: Vec<usize> = (a.run..=b.run)
            .filter_map(|r| layout.runs[r].block)
            .filter(|&block| !self.parsed.blocks[block].holds_markers)
            .collect();
        if blocked.is_empty() {
            return source_range(layout, &self.parsed.literals, sel);
        }
        let blocks = &self.parsed.blocks;
        let fallback = SourceRange {
            from: blocks[blocked[0]].from,
            to: blocks[blocked[blocked.len() - 1]].to,
        };
        Some(source_range(layout, &[], sel).unwrap_or(fallback))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use readback_core::{ReviewDocument, review_document};

    /// Lay out a whole document with the app's fonts and hand it to `check`.
    fn laid_out(source: &str, check: impl FnOnce(&Layout, &ReviewDocument)) {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut check = Some(check);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let doc = review_document(source);
            let key = super::super::layout::Key {
                theme: egui::Theme::Light,
                hinting: false,
                pixels_per_point: 1.0,
                prose: crate::prose::Prose::default(),
                width: crate::theme::MEASURE,
            };
            let mut layout = Layout::new(&doc, key, None, &std::collections::HashSet::new());
            layout.extend(ui.ctx(), &doc, f32::INFINITY, std::time::Instant::now());
            if let Some(check) = check.take() {
                check(&layout, &doc);
            }
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn shared_words_appear_once_and_both_edits_address_one_suggestion() {
        let source = "Trip: {~~Arrive Friday by train.~>Arrive Monday by bus.~~}{>>Earlier?<<}";
        laid_out(source, |layout, doc| {
            let run = &layout.runs[0];
            assert_eq!(
                run.galley.job.text,
                "Trip: Arrive FridayMonday by trainbus."
            );
            let spans: Vec<_> = layout
                .item_spans(0)
                .map(|(id, chars)| {
                    assert_eq!(id, 0);
                    run.chars(chars)
                })
                .collect();
            assert_eq!(spans, ["Friday", "Monday", "train", "bus"]);
            // Across the join, source bytes from the second half of the
            // markup can precede bytes from the first half on screen.
            let sel = Selection {
                anchor: Point {
                    run: 0,
                    ch: run.marks[1].chars.start,
                },
                focus: Point {
                    run: 0,
                    ch: run.marks[2].chars.end,
                },
            };
            let range = markdown_range(layout, doc, sel).unwrap();
            assert_eq!(&source[range.from..range.to], &source["Trip: ".len()..]);
        });
    }

    #[test]
    fn a_one_word_insertion_keeps_the_space_before_the_following_word() {
        laid_out("{~~It is ready.~>It is not ready.~~}", |layout, _| {
            let run = &layout.runs[0];
            assert_eq!(run.galley.job.text, "It is not ready.");
            assert_eq!(run.marks.len(), 1);
            assert_eq!(run.chars(run.marks[0].chars.clone()), "not");
        });
    }

    #[test]
    fn table_notes_bracket_their_row_and_fall_back_to_the_block_for_repeated_values() {
        let source = "> | Name | Qty |\n> | --- | ---: |\n> | {==first==}{>>x | y<<} | 5 |\n> | last | 5 |\n\n\
                      {>>@ai:codex: `last`: Q: keep?<<}{>>Yes<<}\n\n{>>`5`: check count<<}";
        laid_out(source, |layout, doc| {
            assert_eq!(
                doc.diagnostics[0].code,
                readback_core::DiagnosticCode::UnsafeTableRowThread
            );
            assert_eq!(doc.items.len(), 3);
            let block = layout.blocks[0];
            for (item, text) in ["first", "last"].into_iter().enumerate() {
                let (run, chars) = layout.item_spans(item).next().unwrap();
                let run = &layout.runs[run];
                assert_eq!(run.chars(chars), text);
                let rect = layout.anchors[item].unwrap().rect;
                assert_eq!(rect.right(), layout.size.x);
                assert!(rect.contains(run.rect().center()));
                assert!(rect.height() < block.height());
                assert_eq!(layout.mark_at(run.rect().center()), Some(item));
            }
            assert_eq!(layout.anchors[2].unwrap().rect, block);
            assert!(layout.item_spans(2).next().is_none());
        });
    }

    #[test]
    fn a_quote_cannot_select_only_part_of_an_entity_or_a_link_destination() {
        let source =
            "| Name |\n| --- |\n| A &amp; [B](url) |\n\n{>>`amp`: entity<<}\n\n{>>`url`: link<<}";
        laid_out(source, |layout, _| {
            for item in 0..2 {
                assert_eq!(layout.anchors[item].unwrap().rect, layout.blocks[0]);
                assert!(layout.item_spans(item).next().is_none());
            }
        });
    }

    /// A drawn passage whose text appears once in the source, so its source bounds are
    /// known without the source map.
    struct Candidate {
        run: usize,
        chars: (usize, usize),
        source: (usize, usize),
    }

    fn candidates(layout: &Layout, doc: &ReviewDocument, source: &str) -> Vec<Candidate> {
        let mut found = vec![];
        for (run, r) in layout.runs.iter().enumerate() {
            let text: Vec<char> = r.galley.job.text.chars().collect();
            // Words and word pairs, by char index.
            let mut words = vec![];
            let mut i = 0;
            while i < text.len() {
                if text[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < text.len() && !text[i].is_whitespace() {
                    i += 1;
                }
                words.push((start, i));
            }
            let pairs = words.windows(2).map(|w| (w[0].0, w[1].1));
            for (a, b) in words.iter().copied().chain(pairs) {
                let drawn: String = text[a..b].iter().collect();
                let Some(at) = source.find(&drawn) else {
                    continue;
                };
                if source[at + 1..].contains(&drawn)
                    || drawn.contains('\\')
                    || source[..at].ends_with('\\')
                {
                    continue;
                }
                let (from, to) = (at, at + drawn.len());
                // Literal text (code, escapes) has its own expansion rules.
                if doc.literals.iter().any(|l| from < l.to && to > l.from) {
                    continue;
                }
                found.push(Candidate {
                    run,
                    chars: (a, b),
                    source: (from, to),
                });
            }
        }
        found
    }

    #[test]
    fn corpus_selections_resolve_to_their_exact_source() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/markdown");
        let (mut checked, mut crossed) = (0, 0);
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let source = std::fs::read_to_string(&path).unwrap();
            laid_out(&source, |layout, doc| {
                let select = |a: &Candidate, b: &Candidate| {
                    let sel = Selection {
                        anchor: Point {
                            run: a.run,
                            ch: a.chars.0,
                        },
                        focus: Point {
                            run: b.run,
                            ch: b.chars.1,
                        },
                    };
                    source_range(layout, &doc.literals, sel)
                };
                let found = candidates(layout, doc, &source);
                for c in &found {
                    assert_eq!(
                        select(c, c),
                        Some(SourceRange {
                            from: c.source.0,
                            to: c.source.1
                        }),
                        "{path:?} {:?}",
                        c.source
                    );
                    checked += 1;
                }
                for pair in found.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    if a.run != b.run && a.source.0 < b.source.0 {
                        assert_eq!(
                            select(a, b),
                            Some(SourceRange {
                                from: a.source.0,
                                to: b.source.1
                            }),
                            "{path:?}"
                        );
                        crossed += 1;
                    }
                }
            });
        }
        assert!(
            checked > 50 && crossed > 10,
            "{checked} checked, {crossed} crossed"
        );
    }

    #[test]
    fn a_double_click_takes_the_word_edit_takes() {
        let source = "Keep snake_case and don't split.\n";
        laid_out(source, |layout, _| {
            let run = layout
                .runs
                .iter()
                .position(|r| r.galley.job.text.contains("snake"))
                .unwrap();
            let text = &layout.runs[run].galley.job.text;
            for word in ["snake_case", "don't"] {
                let ch = text[..text.find(word).unwrap()].chars().count() + 2;
                let sel = word_at(layout, Point { run, ch }).unwrap();
                let (_, chars) = sel.runs(layout).next().unwrap();
                let drawn: String = text.chars().skip(chars.start).take(chars.len()).collect();
                let at = source.find(word).unwrap();
                let edit = crate::words::word_at(source, at + 2).unwrap();
                assert_eq!((drawn.as_str(), &source[edit]), (word, word));
            }
        });
    }
}

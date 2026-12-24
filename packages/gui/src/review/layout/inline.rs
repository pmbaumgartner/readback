//! Inline text shaping, mark collection, and run placement.
use super::{
    Builder, Column, Href, Link, MarkSpan, Run,
    mdast::{label, reference_key},
};
use crate::theme::{
    CODE_GAP, CODE_PAD, SUBSTITUTION_GAP, Tone, face,
    reading::{FOOTNOTE_SCALE, UNDERLINE},
    stroke, weight,
};
use egui::{Align, Color32, Galley, Pos2, Stroke, TextFormat, pos2, text::LayoutJob};
use readback_core::mdast::{Kind, Node, alt, value};
use readback_core::source_map::{CharSpan, TextMap, map_text};
use readback_core::{ComparisonKind, MarkKind, Markup};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent text style flags"
)]
pub(super) struct Style {
    pub(super) size: f32,
    pub(super) line_height: f32,
    pub(super) weight: u16,
    pub(super) italic: bool,
    pub(super) mono: bool,
    pub(super) color: Color32,
    pub(super) link: bool,
    pub(super) strike: bool,
    pub(super) code_bg: bool,
    pub(super) letter_spacing: f32,
}

/// Inline content being collected into one run.
#[derive(Default)]
pub(super) struct Inline {
    pub(super) job: LayoutJob,
    pub(super) spans: Vec<CharSpan>,
    pub(super) marks: Vec<MarkSpan>,
    pub(super) code: Vec<(usize, usize)>,
    pub(super) links: Vec<Link>,
    /// Space owed before the next text, as after inline code.
    pub(super) gap: f32,
    /// The review mark of the last text appended.
    pub(super) mark: Option<MarkKind>,
}

impl Inline {
    /// Append text, after any space owed. egui drops leading space at the start of a
    /// wrapped row, so a gap never pushes a line in from the column's edge.
    fn append(&mut self, text: &str, mut leading: f32, format: TextFormat, mark: Option<MarkKind>) {
        leading += std::mem::take(&mut self.gap);
        self.job.append(text, leading, format);
        self.mark = mark;
    }

    /// Record a contiguous marked char range, extending the previous one when it is the
    /// same mark's.
    fn record_mark(&mut self, item: Option<usize>, kind: MarkKind, chars: std::ops::Range<usize>) {
        if let Some(last) = self.marks.last_mut()
            && (last.item, last.kind, last.chars.end) == (item, kind, chars.start)
        {
            last.chars.end = chars.end;
        } else {
            self.marks.push(MarkSpan { item, kind, chars });
        }
    }

    /// Whether anything but a line break comes before the next text on its row.
    fn mid_row(&self) -> bool {
        !self.job.text.is_empty() && !self.job.text.ends_with('\n')
    }
}

impl Builder<'_> {
    pub(super) fn prose(&self, color: Color32) -> Style {
        Style {
            size: self.prose.size,
            line_height: self.prose.line_height(),
            weight: weight::REGULAR,
            italic: false,
            mono: false,
            color,
            link: false,
            strike: false,
            code_bg: false,
            letter_spacing: 0.0,
        }
    }

    pub(super) fn format(&self, s: &Style, mark: Option<MarkKind>) -> TextFormat {
        let family = if s.mono {
            self.prose.mono_font()
        } else {
            self.prose.text_font()
        };
        let (font_id, coords) = face(family, s.size, s.weight, s.italic);
        let mut f = TextFormat {
            font_id,
            coords,
            color: s.color,
            line_height: Some(s.line_height),
            extra_letter_spacing: s.letter_spacing,
            ..Default::default()
        };
        if s.link {
            f.underline = Stroke::new(UNDERLINE, self.p.accent);
        }
        if s.strike {
            f.strikethrough = Stroke::new(stroke::STRIKE, s.color);
        }
        match mark {
            Some(MarkKind::Addition | MarkKind::SubstitutionReplacement) => {
                let tone = self.p.tone(Tone::Success);
                f.color = tone.ink;
                f.underline = Stroke::new(UNDERLINE, tone.tone);
            }
            Some(MarkKind::Deletion | MarkKind::SubstitutionOriginal) => {
                let tone = self.p.tone(Tone::Danger);
                f.color = tone.ink;
                f.strikethrough = Stroke::new(UNDERLINE, tone.tone);
            }
            _ => {}
        }
        f
    }

    /// The URL a link or an image points at.
    pub(super) fn url(n: &Node) -> Option<&str> {
        match &n.kind {
            Kind::Link { url } | Kind::Image { url, .. } => Some(url),
            _ => None,
        }
    }

    /// The review mark over a clean offset.
    fn mark_at(&self, unit: Option<usize>) -> Option<usize> {
        let unit = unit?;
        let marks = &self.doc.clean.marks;
        let i = marks.partition_point(|m| m.range.from <= unit);
        (i > 0 && marks[i - 1].range.to > unit).then(|| i - 1)
    }

    /// A footnote's number, or its label when nothing references it.
    pub(super) fn footnote_number(&self, n: &Node) -> String {
        self.index
            .footnotes
            .get(&reference_key(n))
            .map_or_else(|| label(n).to_owned(), ToString::to_string)
    }

    /// When both sides are in this literal, draw the common words once.
    /// Keep the original source map for every displayed character. For a
    /// change crossing Markdown nodes retain both fully styled sides.
    fn substitution(
        &self,
        index: usize,
        units: &[Option<usize>],
    ) -> Option<Vec<(Range<usize>, Option<usize>)>> {
        let marks = &self.doc.clean.marks;
        let (old, new) = (&marks[index], marks.get(index + 1)?);
        if old.kind != MarkKind::SubstitutionOriginal
            || new.kind != MarkKind::SubstitutionReplacement
            || old.item != new.item
            || units.first().copied()? != Some(old.range.from)
        {
            return None;
        }
        let Markup::Suggestion { change, .. } = &self.doc.items[old.item?].markup else {
            return None;
        };
        let clean = &self.doc.clean.text;
        let pair = &clean[old.range.from..new.range.to];
        // Escapes, entities and generated text can break the one-to-one map.
        if !pair
            .char_indices()
            .enumerate()
            .all(|(n, (i, _))| units.get(n) == Some(&Some(old.range.from + i)))
        {
            return None;
        }
        let comparison = self.index.comparisons[old.item?].get_or_init(|| change.comparison());
        if comparison.kind != ComparisonKind::Phrases {
            return None;
        }
        let mut pieces = Vec::new();
        let mut append = |bytes: Range<usize>, mark| {
            if !bytes.is_empty() {
                pieces.push((bytes, mark));
            }
        };
        let context = |a: Range<usize>, b: Range<usize>| {
            // An insertion or deletion can bring its own separating space.
            if a.len() >= b.len() { a } else { b }
        };
        let (mut a, mut b) = (old.range.from, new.range.from);
        for edit in &comparison.edits {
            let before = old.range.from + edit.original.start..old.range.from + edit.original.end;
            let after = new.range.from + edit.proposed.start..new.range.from + edit.proposed.end;
            append(context(a..before.start, b..after.start), None);
            (a, b) = (before.end, after.end);
            append(before, Some(index));
            append(after, Some(index + 1));
        }
        append(context(a..old.range.to, b..new.range.to), None);
        Some(pieces)
    }

    /// Append drawn text with its per-char source spans, split where review marks change.
    fn push(&self, out: &mut Inline, text: &str, map: &TextMap, s: &Style) {
        let units = &map.clean;
        let chars: Vec<char> = text.chars().collect();
        let mut append = |range: Range<usize>, mark: Option<usize>| {
            let base = out.spans.len();
            let kind = mark.map(|m| self.doc.clean.marks[m].kind);
            if let Some(m) = mark {
                let m = &self.doc.clean.marks[m];
                out.record_mark(m.item, m.kind, base..base + range.len());
            }
            let piece: String = chars[range.clone()].iter().collect();
            let leading = if kind == Some(MarkKind::SubstitutionReplacement)
                && out.mark == Some(MarkKind::SubstitutionOriginal)
            {
                self.px(SUBSTITUTION_GAP)
            } else {
                0.0
            };
            out.append(&piece, leading, self.format(s, kind), kind);
            out.spans.extend_from_slice(&map.spans[range]);
        };
        let mut start = 0;
        while start < chars.len() {
            let mark = self.mark_at(units[start]);
            if let Some(m) = mark
                && let Some(pieces) = self.substitution(m, &units[start..])
            {
                let pair = &self.doc.clean.marks[m..=m + 1];
                let text = &self.doc.clean.text[pair[0].range.from..pair[1].range.to];
                let end = start + text.chars().count();
                let at = |byte| start + units[start..end].partition_point(|&u| u < Some(byte));
                for (bytes, kind) in pieces {
                    append(at(bytes.start)..at(bytes.end), kind);
                }
                start = end;
            } else {
                let mut end = start + 1;
                while end < chars.len() && self.mark_at(units[end]) == mark {
                    end += 1;
                }
                append(start..end, mark);
                start = end;
            }
        }
    }

    pub(super) fn generated(&self, out: &mut Inline, text: &str, s: &Style) {
        let n = text.chars().count();
        out.append(text, 0.0, self.format(s, None), None);
        out.spans
            .extend(std::iter::repeat_n(CharSpan::Generated, n));
    }

    pub(super) fn mapped(&self, out: &mut Inline, n: &Node, s: &Style) {
        let value = value(n).unwrap_or("");
        let map = map_text(n, &self.doc.clean);
        let start = out.spans.len();
        // Inline code keeps clear of the words around it, past its fill's padding.
        if s.code_bg && out.mid_row() {
            out.gap = out.gap.max(self.px(CODE_PAD + CODE_GAP));
        }
        // Line breaks become spaces except in code; one char for one, so the map holds.
        if matches!(n.kind, Kind::Code { .. }) {
            self.push(out, value, &map, s);
        } else {
            self.push(out, &value.replace('\n', " "), &map, s);
        }
        if s.code_bg {
            out.code.push((start, out.spans.len()));
            out.gap = self.px(CODE_PAD + CODE_GAP);
        }
    }

    fn inline(&self, n: &Node, s: Style, out: &mut Inline) {
        match n.kind {
            Kind::Text { .. } => self.mapped(out, n, &s),
            Kind::InlineCode { .. } => self.mapped(
                out,
                n,
                &Style {
                    mono: true,
                    code_bg: true,
                    weight: s.weight.min(weight::REGULAR),
                    ..s
                },
            ),
            Kind::Html { .. } => self.mapped(
                out,
                n,
                &Style {
                    color: self.p.text_muted,
                    ..s
                },
            ),
            Kind::Break => self.generated(out, "\n", &s),
            Kind::Image { .. } => {
                let alt = alt(n).unwrap_or_default();
                self.generated(
                    out,
                    &format!("[image: {alt}]"),
                    &Style {
                        color: self.p.text_muted,
                        ..s
                    },
                );
            }
            Kind::FootnoteReference { .. } => self.footnote_reference(out, n, s),
            _ => {
                let link = matches!(n.kind, Kind::Link { .. });
                let s = match n.kind {
                    Kind::Emphasis => Style { italic: true, ..s },
                    Kind::Strong => Style {
                        weight: weight::SEMIBOLD,
                        ..s
                    },
                    Kind::Delete => Style { strike: true, ..s },
                    _ if link => Style { link: true, ..s },
                    _ => s,
                };
                let from = out.spans.len();
                for c in &n.children {
                    self.inline(c, s, out);
                }
                if let Some(url) = Self::url(n) {
                    out.links.push(Link {
                        from,
                        to: out.spans.len(),
                        href: Href::Url(url.to_owned()),
                    });
                }
            }
        }
    }

    /// A footnote reference: its number, raised and smaller, as a link. Every digit
    /// maps to the whole reference in the source.
    fn footnote_reference(&self, out: &mut Inline, n: &Node, s: Style) {
        let label = self.footnote_number(n);
        let (a, b) = n.span;
        let r = self
            .doc
            .clean
            .source_range(readback_core::CleanRange { from: a, to: b });
        let span = if r.to > r.from {
            CharSpan::source(r)
        } else {
            CharSpan::Generated
        };
        let mut format = self.format(
            &Style {
                size: s.size * FOOTNOTE_SCALE,
                link: true,
                ..s
            },
            None,
        );
        format.valign = Align::TOP;
        let count = label.chars().count();
        let from = out.spans.len();
        out.append(&label, 0.0, format, None);
        out.spans.extend(std::iter::repeat_n(span, count));
        out.links.push(Link {
            from,
            to: out.spans.len(),
            href: Href::Footnote(reference_key(n)),
        });
    }

    /// Inline children collected for one run (never empty, so the run has a height).
    pub(super) fn inline_run(&self, nodes: &[Node], s: Style) -> Inline {
        let mut out = Inline::default();
        for n in nodes {
            self.inline(n, s, &mut out);
        }
        if out.job.text.is_empty() {
            self.generated(&mut out, "", &s);
        }
        out
    }

    /// Lay out inline children as one run at (x, y) and advance y.
    pub(super) fn text_block(
        &mut self,
        nodes: &[Node],
        s: Style,
        col: Column,
        block: Option<usize>,
    ) {
        let out = self.inline_run(nodes, s);
        let (h, _) = self.place(out, pos2(col.x, self.at.y), col.w, block);
        self.at.y += h;
    }

    /// Make a run from inline output; returns its size.
    pub(super) fn place(
        &mut self,
        mut out: Inline,
        pos: Pos2,
        w: f32,
        block: Option<usize>,
    ) -> (f32, f32) {
        out.job.wrap.max_width = w.max(1.0);
        let galley = self.ctx.fonts_mut(|f| f.layout_job(out.job));
        let size = galley.size();
        self.runs.push(Run {
            galley,
            pos,
            spans: out.spans,
            marks: out.marks,
            code: out.code,
            block,
            links: out.links,
        });
        (size.y, size.x)
    }

    pub(super) fn label(&self, text: &str, s: &Style) -> Arc<Galley> {
        let mut job = LayoutJob::default();
        job.append(text, 0.0, self.format(s, None));
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }
}

//! The same controls sit below a discussion or in the footer when the
//! discussion is off screen. Only the active thread owns the letter keys.
use super::{
    Decision::{Accept, Reject, Resolve},
    Mode, Reader,
    action::Action,
    layout::Point,
    pointer::{Pointer, Target},
    text::{clean, source_rows, wrap},
};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use readback_core::{Comparison, ComparisonKind, Markup, Projection};
use unicode_width::UnicodeWidthStr;

/// The ink and the hit regions are built together. Each range includes
/// the shortcut and the verb, with the two blank cells between them inert.
#[derive(Default)]
pub(super) struct Controls {
    line: Line<'static>,
    targets: Vec<(std::ops::Range<u16>, Target)>,
}

impl Controls {
    pub(super) fn width(&self) -> usize {
        self.line.width()
    }

    pub(super) fn paint(&self, pointer: &mut Pointer, buf: &mut Buffer, area: Rect) {
        buf.set_line(area.x, area.y, &self.line, area.width);
        for (cells, target) in &self.targets {
            if cells.end <= area.width {
                pointer.add(
                    Rect::new(area.x + cells.start, area.y, cells.len() as u16, 1),
                    *target,
                );
            }
        }
    }
}

impl Reader {
    /// Reserve space for the shortcuts even when another thread has focus.
    /// Reply and Menu take 17 cells, after 22 for Accept/Reject or 12 for Resolve.
    pub(super) fn control_rows(&self, index: usize, width: usize) -> usize {
        match self.revision.doc().items[index].markup {
            Markup::Suggestion { .. } if width < 22 => 3,
            Markup::Suggestion { .. } if width < 39 => 2,
            Markup::Comment { .. } if width < 29 => 2,
            _ => 1,
        }
    }

    pub(super) fn controls(&self, index: usize, width: usize) -> Vec<Controls> {
        let count = self.control_rows(index, width);
        let mut rows = Vec::with_capacity(count);
        let mut row = Controls::default();
        let mut push = |start_row: bool, key: char, label, target| {
            if start_row {
                rows.push(std::mem::take(&mut row));
            }
            row.line.push_span("  ");
            let from = row.width() as u16;
            if self.mode.item() == Some(index) {
                row.line.push_span(Span::styled(
                    format!("{key} "),
                    Style::new().fg(self.palette.accent),
                ));
            }
            row.line
                .push_span(Span::styled(label, Style::new().fg(self.palette.text)));
            row.targets.push((from..row.width() as u16, target));
        };
        let key = |action: Action| action.key().unwrap_or(' ');
        let mut decide = |start_row, label, decision| {
            push(
                start_row,
                key(Action::Decide(decision)),
                label,
                Target::Decide(index, decision),
            );
        };
        if matches!(
            self.revision.doc().items[index].markup,
            Markup::Suggestion { .. }
        ) {
            decide(false, "Accept…", Accept);
            decide(count == 3, "Reject…", Reject);
        } else {
            decide(false, "Resolve…", Resolve);
        }
        let reply = key(Action::Reply(index));
        push(count >= 2, reply, "Reply", Target::Reply(index));
        push(false, '↵', "Menu", Target::Thread(index));
        rows.push(row);
        rows
    }

    /// Compute each comparison at most once per page, including when a long
    /// discussion needs many redraws to scroll to the end.
    pub(super) fn comparison(&self, index: usize) -> Option<&Comparison> {
        let Markup::Suggestion { change, .. } = &self.revision.doc().items[index].markup else {
            return None;
        };
        Some(
            self.page.suggestions[index]
                .comparison
                .get_or_init(|| change.comparison()),
        )
    }

    /// Only emphasize unambiguous rendered phrases. All edits use Core's source
    /// ids, even when the passage is repeated, formatted or hidden in this view.
    pub(super) fn phrase(&self, index: usize) -> Option<(Point, usize)> {
        let item = &self.revision.doc().items[index];
        let block = self.page.notes[index];
        let b = &self.page.blocks[block];
        if b.origin.position() != item.block {
            return None;
        }
        let needle = match &item.markup {
            Markup::Suggestion { change, .. } => change.text_for(self.side),
            Markup::Comment { anchor_text } => anchor_text.as_deref()?,
        }
        .trim();
        if needle.is_empty() {
            return None;
        }
        // A whole-paragraph comment can contain Markdown that was removed by
        // rendering. The source range proves which text to highlight even then.
        if matches!(item.markup, Markup::Comment { .. })
            && let Some(id) = b.origin.target()
            && !b.text.is_empty()
        {
            let prose = self.revision.doc().blocks[id].prose;
            if self.revision.snapshot().content[prose.from..prose.to].trim() == needle {
                return Some((Point { block, byte: 0 }, b.text.len()));
            }
        }
        let byte = b.text.find(needle)?;
        if b.text.rfind(needle) != Some(byte) {
            return None;
        }
        Some((Point { block, byte }, byte + needle.len()))
    }

    pub(super) fn highlights(&self, index: usize) -> Vec<(Point, usize)> {
        let Some(diff) = self.comparison(index) else {
            return self.phrase(index).into_iter().collect();
        };
        let Some(start) = self.page.suggestions[index].start else {
            return Vec::new();
        };
        let block = self.page.notes[index];
        let Some(pieces) = &self.page.blocks[block].pieces else {
            return Vec::new();
        };
        // The tree carries byte positions through formatting, escapes, and
        // repeated words. No text lookup is needed to align a suggestion.
        let mut hits = Vec::new();
        for edit in &diff.edits {
            let range = match self.side {
                Projection::Original => &edit.original,
                Projection::Proposed => &edit.proposed,
            };
            if range.is_empty() {
                continue;
            }
            let change = start + range.start..start + range.end;
            let first = pieces.partition_point(|(_, piece)| piece.span.1 <= change.start);
            for &(at, piece) in &pieces[first..] {
                let (from, to) = piece.span;
                if from >= change.end {
                    break;
                }
                if from == to || (!piece.exact && (from < change.start || to > change.end)) {
                    continue;
                }
                let byte = at + change.start.saturating_sub(from);
                let end = at + piece.len - to.saturating_sub(change.end);
                if let Some((_, last)) = hits.last_mut()
                    && *last == byte
                {
                    *last = end;
                } else {
                    hits.push((Point { block, byte }, end));
                }
            }
        }
        hits
    }

    pub(super) fn comparison_lines(
        &self,
        index: usize,
        width: usize,
        reuse_passage: bool,
    ) -> Vec<Line<'static>> {
        let Some(diff) = self.comparison(index) else {
            return Vec::new();
        };
        let p = &self.palette;
        let base = Style::new();
        let rewrite = diff.kind == ComparisonKind::Rewrite;
        let mut lines = Vec::new();
        if rewrite && reuse_passage {
            let label = match self.side {
                Projection::Original => "Original ↑",
                Projection::Proposed => "Proposed ↑",
            };
            lines.push(Line::styled(label, base.fg(p.muted)));
        }
        for edit in &diff.edits {
            // On a short confirmation, wrapping the extra context can push the
            // entire replacement off screen. Keep the exact changed phrases.
            let (removed, added) = if matches!(self.mode, Mode::Decide(..))
                && diff.kind == ComparisonKind::Phrases
                && diff.edits.len() > 1
                && edit.removed.width().max(edit.added.width()) + 2 > width
                && let Markup::Suggestion { change, .. } = &self.revision.doc().items[index].markup
            {
                (
                    &change.text_for(Projection::Original)[edit.original.clone()],
                    &change.text_for(Projection::Proposed)[edit.proposed.clone()],
                )
            } else {
                (edit.removed.as_str(), edit.added.as_str())
            };
            for (side, label, sign, value, fg, bg) in [
                (
                    Projection::Original,
                    "Original",
                    "− ",
                    removed,
                    p.danger,
                    p.deletion,
                ),
                (
                    Projection::Proposed,
                    "Proposed",
                    "+ ",
                    added,
                    p.success,
                    p.addition,
                ),
            ] {
                if value.is_empty() || (rewrite && reuse_passage && side == self.side) {
                    continue;
                }
                if rewrite {
                    lines.push(Line::styled(label, base.fg(fg).bold()));
                }
                let content = width - sign.width();
                let style = base.fg(fg).bg(bg);
                for line in value.split_inclusive('\n') {
                    let body = line.trim_end_matches(['\r', '\n']);
                    let mut text = body.trim_end_matches(' ').to_owned();
                    text.push_str(&"·".repeat(body.len() - text.len()));
                    if line.ends_with('\n') {
                        text.push('↵');
                    }
                    let rows = if diff.kind == ComparisonKind::Lines {
                        source_rows(&text, content)
                    } else {
                        let text = clean(&text.replace('\t', "⇥"));
                        wrap(&text, content)
                            .into_iter()
                            .map(|r| text[r].to_owned())
                            .collect()
                    };
                    for (i, row) in rows.into_iter().enumerate() {
                        lines.push(Line::from(vec![
                            Span::styled(if i == 0 { sign } else { "  " }, style),
                            Span::styled(row, style),
                        ]));
                    }
                }
            }
        }
        lines
    }
}

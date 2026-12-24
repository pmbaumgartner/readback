//! Terminal text is measured in cells. Keep byte ranges on grapheme boundaries.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

/// Wrap at a space when possible. A long word or a line of code can break at a
/// grapheme boundary. Each range points into the unwrapped, searchable text.
pub(super) fn wrap(text: &str, width: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0;
    let mut space = None;
    for (at, g) in text.grapheme_indices(true) {
        if matches!(g, "\n" | "\r\n" | "\r") {
            rows.push(start..at);
            start = at + g.len();
            used = 0;
            space = None;
            continue;
        }
        let size = g.width();
        if g == " " && at > start {
            space = Some(at);
        }
        if used + size > width && at > start {
            let end = space.take().unwrap_or(at);
            rows.push(start..end);
            start = end + usize::from(end < at || g == " ");
            used = text[start..at.max(start)].width();
        }
        if at >= start {
            used += size;
        }
    }
    if start < text.len() || rows.is_empty() || text.ends_with(['\r', '\n']) {
        rows.push(start..text.len());
    }
    rows
}

/// Wrap editable text and locate the row containing the insertion point.
pub(super) fn wrap_input(text: &str, cursor: usize, width: usize) -> (Vec<Range<usize>>, usize) {
    let mut lines = wrap(text, width);
    // A trailing space that wrapped off the right edge still has a caret after it.
    let len = text.len();
    if lines.last().is_some_and(|r| r.end < len) {
        lines.push(len..len);
    }
    let cursor_line = lines.partition_point(|r| r.start <= cursor) - 1;
    (lines, cursor_line)
}

pub(super) fn fit(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_owned();
    }
    let mut cells = 1;
    let mut s: String = text
        .graphemes(true)
        .take_while(|g| {
            cells += g.width();
            cells <= width
        })
        .collect();
    s.push('…');
    s
}

/// Source rows must not swallow the space at a soft wrap. Line endings and
/// tabs need a visible representation because raw controls can't be painted.
pub(super) fn source_rows(text: &str, width: usize) -> Vec<String> {
    let text = clean(
        &text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "⇥"),
    );
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut start = 0;
        let mut cells = 0;
        for (at, g) in line.grapheme_indices(true) {
            if cells + g.width() > width && start < at {
                lines.push(line[start..at].to_owned());
                cells = 0;
                start = at;
            }
            cells += g.width();
        }
        lines.push(line[start..].to_owned());
    }
    lines
}

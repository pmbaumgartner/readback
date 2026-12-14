//! Text rules behind the editing keys: word motion, and the current app's Markdown keys
//! (Enter continues a list item or quote; Tab nests lines by their list marker's width).
use std::ops::Range;

use crate::words::words;

/// Option+Left: to the start of the word the caret is in or after, back across lines.
/// Words are double-click's, so `don't` is one; each line is split on its own.
pub(crate) fn word_left(text: &str, at: usize) -> usize {
    let mut end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    loop {
        let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
        let before = words(&text[start..end])
            .map(|w| start + w.start)
            .take_while(|&s| s < at)
            .last();
        if let Some(word) = before {
            return word;
        }
        if start == 0 {
            return 0;
        }
        end = start - 1;
    }
}

/// Option+Right: to the end of the word the caret is in or before, on across lines.
pub(crate) fn word_right(text: &str, at: usize) -> usize {
    let mut start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    loop {
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let after = words(&text[start..end])
            .map(|w| start + w.end)
            .find(|&e| e > at);
        if let Some(word) = after {
            return word;
        }
        if end == text.len() {
            return end;
        }
        start = end + 1;
    }
}

/// The word around an offset, as a double-click selects it; otherwise the char after it.
pub(crate) fn word_at(text: &str, at: usize) -> Range<usize> {
    crate::words::word_at(text, at).unwrap_or_else(|| {
        let next = text[at..].chars().next().map_or(0, char::len_utf8);
        at..at + next
    })
}

/// Text that pasting over a selection turns into a link.
pub(crate) fn is_url(text: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| text.len() > scheme.len() && text.starts_with(scheme))
        && !text.contains(char::is_whitespace)
}

use readback_core::line::{prefix, spaced_list_marker as list_marker};

/// Backspace at a column: the innermost list or quote marker to remove, when the caret
/// sits right after the line's markers.
pub(crate) fn marker_before(line: &str, column: usize) -> Option<Range<usize>> {
    let p = prefix(line)?;
    (column == p.len).then_some(p.marker..p.len)
}

/// What Enter does at a column of a line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Newline {
    /// Insert this text: a newline and the next item's prefix, if any.
    Insert(String),
    /// The item is empty: remove its prefix (this many bytes) to end the list.
    EndItem(usize),
}

pub(crate) fn newline(line: &str, column: usize) -> Newline {
    match prefix(line) {
        Some(p) if column == line.len() && line[p.len..].trim().is_empty() => {
            Newline::EndItem(p.len)
        }
        Some(p) if column >= p.len => Newline::Insert(format!("\n{}", p.next)),
        _ => Newline::Insert("\n".into()),
    }
}

/// Tab and Shift+Tab over a block of whole lines: each line moves by its list marker's
/// width (which nests it under the item above), or by two spaces.
pub(crate) struct Reindent {
    pub text: String,
    /// Per line: its start in the old block, bytes removed and bytes inserted there.
    edits: Vec<(usize, usize, usize)>,
}

pub(crate) fn reindent(block: &str, outdent: bool) -> Reindent {
    let mut text = String::with_capacity(block.len() + 16);
    let mut edits = vec![];
    let mut start = 0;
    for (i, line) in block.split('\n').enumerate() {
        if i > 0 {
            text.push('\n');
        }
        let trimmed = line.trim_start_matches(' ');
        // A marker and its space, or two spaces.
        let marker = list_marker(trimmed).map_or(2, |len| len + 1);
        let indent = line.len() - trimmed.len();
        let (removed, inserted) = if outdent {
            (indent.min(marker), 0)
        } else {
            (0, marker)
        };
        text.extend(std::iter::repeat_n(' ', inserted));
        text.push_str(&line[removed..]);
        edits.push((start, removed, inserted));
        start += line.len() + 1;
    }
    Reindent { text, edits }
}

impl Reindent {
    /// Where an offset in the old block lands; one at a line start stays after the new indent.
    pub(crate) fn map(&self, offset: usize) -> usize {
        let mut out = offset;
        for &(start, removed, inserted) in &self.edits {
            if start > offset {
                break;
            }
            out = out + inserted - removed.min(offset - start);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_continues_lists_and_quotes_and_ends_empty_items() {
        let insert = |s: &str| Newline::Insert(s.to_owned());
        let at_end = |line: &str| newline(line, line.len());
        assert_eq!(at_end("- one"), insert("\n- "));
        assert_eq!(at_end("  * nested"), insert("\n  * "));
        assert_eq!(at_end("9. nine"), insert("\n10. "));
        assert_eq!(at_end("1)  wide"), insert("\n2)  "));
        assert_eq!(at_end("- [x] done"), insert("\n- [ ] "));
        assert_eq!(at_end("> quoted"), insert("\n> "));
        assert_eq!(at_end("> - in quote"), insert("\n> - "));
        assert_eq!(at_end("plain"), insert("\n"));
        assert_eq!(at_end("-not a list"), insert("\n"));
        assert_eq!(at_end("- "), Newline::EndItem(2));
        assert_eq!(at_end("> "), Newline::EndItem(2));
        assert_eq!(
            newline("- one", 0),
            insert("\n"),
            "before the marker: a plain newline"
        );
        assert_eq!(newline("- one two", 5), insert("\n- "));
    }

    #[test]
    fn backspace_after_markers_removes_the_innermost() {
        assert_eq!(marker_before("- one", 2), Some(0..2));
        assert_eq!(marker_before("  10. ten", 6), Some(2..6));
        assert_eq!(marker_before("- [ ] task", 6), Some(0..6));
        assert_eq!(marker_before("> quoted", 2), Some(0..2));
        assert_eq!(marker_before("> - in quote", 4), Some(2..4));
        assert_eq!(marker_before("- one", 3), None, "past the marker");
        assert_eq!(marker_before("- one", 1), None, "inside the marker");
        assert_eq!(marker_before("plain", 0), None);
    }

    #[test]
    fn tab_nests_list_items_by_marker_width_and_maps_offsets() {
        let r = reindent("- one\n10. ten\nplain", false);
        assert_eq!(r.text, "  - one\n    10. ten\n  plain");
        assert_eq!(r.map(0), 2);
        assert_eq!(
            r.map(6),
            12,
            "the start of the second line moves past both indents"
        );
        let r = reindent("    - one\n x", true);
        assert_eq!(r.text, "  - one\nx");
        assert_eq!(
            r.map(1),
            0,
            "an offset inside removed indent moves to the line start"
        );
        assert_eq!(r.map(11), 8);
    }

    #[test]
    fn word_motion_skips_punctuation_then_a_word() {
        let text = "one, two_2 (three)";
        assert_eq!(word_right(text, 0), 3);
        assert_eq!(word_right(text, 3), 10);
        assert_eq!(word_left(text, 10), 5);
        assert_eq!(word_left(text, 12), 5);
        assert_eq!(
            word_right(text, 17),
            text.len(),
            "past the last word: the end"
        );
        let lines = "don't\n\n- (stop)\n";
        assert_eq!(word_right(lines, 0), 5, "a contraction is one word");
        assert_eq!(word_right(lines, 5), 14, "across lines");
        assert_eq!(word_left(lines, 9), 0, "back across lines");
        assert_eq!(word_left(lines, 0), 0);
        assert_eq!(word_right(lines, 14), lines.len());
        assert_eq!(word_at(text, 6), 5..10);
        assert_eq!(word_at(text, 3), 0..3, "an offset touching a word takes it");
        assert_eq!(
            word_at(text, 4),
            4..5,
            "between non-word chars: the char after"
        );
    }

    #[test]
    fn non_ascii_list_items_do_not_panic() {
        assert_eq!(
            newline("- café", "- café".len()),
            Newline::Insert("\n- ".into())
        );
        assert_eq!(
            newline("- —x", "- —x".len()),
            Newline::Insert("\n- ".into())
        );
    }
}

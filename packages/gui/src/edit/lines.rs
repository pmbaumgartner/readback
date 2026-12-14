//! The source as one string with the byte offset where each line starts.
use std::ops::Range;

pub(crate) struct Lines {
    text: String,
    /// starts[i] is the byte offset of line i; starts[0] is 0.
    starts: Vec<usize>,
}

impl Lines {
    pub(crate) fn new(text: String) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { text, starts }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// The number of lines; a text ending in a newline has an empty last line.
    pub(crate) fn count(&self) -> usize {
        self.starts.len()
    }

    pub(crate) fn start(&self, line: usize) -> usize {
        self.starts[line]
    }

    /// Where a line's content ends, before its newline.
    pub(crate) fn end(&self, line: usize) -> usize {
        self.starts.get(line + 1).map_or(self.text.len(), |s| {
            let end = s - 1;
            if self.text[..end].ends_with('\r') {
                end - 1
            } else {
                end
            }
        })
    }

    pub(crate) fn line(&self, line: usize) -> &str {
        &self.text[self.start(line)..self.end(line)]
    }

    /// The line holding a byte offset.
    pub(crate) fn line_of(&self, byte: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte) - 1
    }

    /// Replace a byte range. Returns the lines that held it and how many lines replace them.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &str) -> (Range<usize>, usize) {
        let (first, last) = (self.line_of(range.start), self.line_of(range.end));
        let shift = with.len().wrapping_sub(range.len());
        self.text.replace_range(range.clone(), with);
        let breaks: Vec<usize> = with
            .match_indices('\n')
            .map(|(i, _)| range.start + i + 1)
            .collect();
        let added = breaks.len();
        self.starts.splice(first + 1..last + 1, breaks);
        for start in &mut self.starts[first + 1 + added..] {
            *start = start.wrapping_add(shift);
        }
        (first..last + 1, added + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{
        Change,
        tests::{change, edits, text},
    };
    use proptest::prelude::*;

    proptest! {
        /// The index is patched in place: one start off, and a line shows the wrong text or
        /// slicing it panics.
        #[test]
        fn replacing_keeps_the_line_index_in_step_with_the_text(
            text in text(16),
            edits in edits(8),
        ) {
            let mut lines = Lines::new(text);
            for edit in &edits {
                let before = lines.as_str().to_owned();
                let Change { at, removed, inserted } = change(&before, edit);
                let range = at..at + removed.len();
                let first = lines.line_of(range.start);
                let (replaced, count) = lines.replace(range.clone(), &inserted);
                let mut expected = before.clone();
                expected.replace_range(range, &inserted);
                prop_assert_eq!(lines.as_str(), expected.as_str());
                prop_assert_eq!(&lines.starts, &Lines::new(expected).starts);
                prop_assert_eq!(replaced.start, first);
                prop_assert_eq!(
                    lines.count(),
                    before.split('\n').count() - replaced.len() + count
                );
            }
        }
    }

    #[test]
    fn crlf_content_excludes_both_bytes_but_not_a_lone_cr() {
        let lines = Lines::new("a\r\n\r\nb\r".to_owned());
        assert_eq!(
            (0..lines.count())
                .map(|i| lines.line(i))
                .collect::<Vec<_>>(),
            ["a", "", "b\r"]
        );
    }

    #[test]
    fn lines_exclude_their_newline() {
        let lines = Lines::new("a\n\nbc\n".to_owned());
        let all: Vec<&str> = (0..lines.count()).map(|i| lines.line(i)).collect();
        assert_eq!(all, ["a", "", "bc", ""]);
        assert_eq!(lines.line_of(1), 0);
        assert_eq!(lines.line_of(2), 1);
        assert_eq!(lines.line_of(6), 3);
    }
}

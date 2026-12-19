//! Text shared by review assembly, projections and section indexing.
use crate::SourceRange;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Highlight,
    Addition,
    Deletion,
    SubstitutionOriginal,
    SubstitutionReplacement,
}

/// A half-open byte range in text stripped of review markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CleanRange {
    pub from: usize,
    pub to: usize,
}

/// A highlight or suggestion payload kept in the clean text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: MarkKind,
    pub range: CleanRange,
    /// Index in `ReviewDocument::items`, or `None` for a bare highlight.
    pub item: Option<usize>,
}

/// Text with review markup removed. Highlights and suggestions remain as marks.
/// Delimiters, attribution and threads disappear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanText {
    pub text: String,
    /// The source offset of each clean byte, then the source end.
    pub to_source: Vec<usize>,
    pub marks: Vec<Mark>,
}

impl CleanText {
    /// The span of source bytes that produced the clean bytes in `range`.
    pub fn source_range(&self, range: CleanRange) -> SourceRange {
        let CleanRange { from, to } = range;
        let start = self.to_source[from];
        SourceRange {
            from: start,
            to: if to > from {
                self.to_source[to - 1] + 1
            } else {
                start
            },
        }
    }
}

#[test]
fn source_ranges_stop_before_closing_markup_and_map_the_end_cursor() {
    let source = "a{++é++}";
    let clean = crate::review_document(source).clean;
    assert_eq!(clean.text, "aé");
    let end = clean.text.len();
    let span = clean.source_range(CleanRange { from: 1, to: end });
    assert_eq!(&source[span.from..span.to], "é");
    let cursor = clean.source_range(CleanRange { from: end, to: end });
    assert_eq!((cursor.from, cursor.to), (source.len(), source.len()));
}

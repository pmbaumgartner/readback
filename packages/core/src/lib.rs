//! Readback's review format. Public source offsets are UTF-8 byte offsets; lines and
//! columns are one-based, and columns count characters.
mod anchors;
mod clean;
mod comparison;
mod diagnostics;
mod edits;
mod error;
mod feedback;
mod grammar;
pub mod line;
mod marker;
pub mod mdast;
mod projection;
mod protocol;
mod question;
mod quote;
mod review;
mod sections;
pub mod source_map;
mod structure;
mod tasks;

pub use clean::{CleanRange, CleanText, Mark, MarkKind};
pub use comparison::{Comparison, ComparisonEdit, ComparisonKind};
pub use diagnostics::{Diagnostic, DiagnosticCode, Severity};
pub use edits::{
    CommentOn, CommentTarget, ReviewSourceEdit, SuggestionDecision, accept_with_edits, add_comment,
    add_document_comment, decide_suggestion, delete_comment, edit_comment, reply_to_thread,
};
pub use error::EditError;
pub use feedback::{FeedbackPreview, feedback_message, feedback_preview};
pub use grammar::{Markup, MarkupPart, ParsedComment, SuggestionKind, is_agent_handle};
pub use projection::{Projected, Projection, project_markdown};
pub use protocol::AGENT_REVIEW_PROTOCOL;
pub use question::{is_question, mark_question};
pub use review::{
    ApprovalBlocker, BlockAnchor, ReviewDocument, ReviewId, ReviewItem, ReviewSummary, WaitsOn,
    review_document,
};
pub use sections::{BlockKind, ReviewBlock, ReviewSection, SectionKey};
pub use tasks::TaskMarker;

/// A source range, as byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRange {
    pub from: usize,
    pub to: usize,
}

impl SourceRange {
    /// Whether `other` lies within this range.
    pub fn contains(self, other: SourceRange) -> bool {
        self.from <= other.from && other.to <= self.to
    }

    /// Whether the two ranges share a byte.
    pub fn intersects(self, other: SourceRange) -> bool {
        self.from.max(other.from) < self.to.min(other.to)
    }
}

/// Line starts in bytes, so locating a position only walks the line that holds it.
pub(crate) struct Lines<'a> {
    pub(crate) source: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(
                source
                    .match_indices(['\r', '\n'])
                    // For CRLF, start the next line after the LF.
                    .filter(|&(i, c)| c != "\r" || !source[i + 1..].starts_with('\n'))
                    .map(|(i, _)| i + 1),
            )
            .collect();
        Self { source, starts }
    }

    /// The index of the line holding a byte offset.
    fn index(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|s| *s <= byte)
            .saturating_sub(1)
    }

    /// The one-based line of a byte offset.
    pub(crate) fn line(&self, byte: usize) -> usize {
        self.index(byte) + 1
    }

    /// The one-based line and character column of a byte offset at a character boundary.
    pub(crate) fn location(&self, byte: usize) -> (usize, usize) {
        let i = self.index(byte);
        (i + 1, self.source[self.starts[i]..byte].chars().count() + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersection_requires_at_least_one_shared_byte() {
        let a = SourceRange { from: 1, to: 4 };
        for b in [
            SourceRange { from: 4, to: 5 },
            SourceRange { from: 2, to: 2 },
        ] {
            assert!(!a.intersects(b));
            assert!(!b.intersects(a));
        }
        assert!(a.intersects(SourceRange { from: 3, to: 5 }));
    }
}

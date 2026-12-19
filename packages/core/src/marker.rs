//! Review delimiters shared by the Markdown block scanner, grammar and edits.
use crate::DiagnosticCode;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Comment,
    Highlight,
    Addition,
    Deletion,
    Substitution,
}

impl Marker {
    pub(crate) const OPEN_WIDTH: usize = Self::Comment.open().len();
    pub(crate) const CLOSE_WIDTH: usize = Self::Comment.close().len();
    pub(crate) const SEPARATOR: &'static str = "~>";

    pub(crate) const ALL: [Self; 5] = [
        Self::Comment,
        Self::Highlight,
        Self::Addition,
        Self::Deletion,
        Self::Substitution,
    ];

    pub(crate) fn unclosed(self) -> DiagnosticCode {
        match self {
            Self::Comment => DiagnosticCode::UnclosedComment,
            Self::Highlight => DiagnosticCode::UnclosedHighlight,
            Self::Addition => DiagnosticCode::UnclosedAddition,
            Self::Deletion => DiagnosticCode::UnclosedDeletion,
            Self::Substitution => DiagnosticCode::UnclosedSubstitution,
        }
    }

    pub(crate) const fn open(self) -> &'static str {
        match self {
            Self::Comment => "{>>",
            Self::Highlight => "{==",
            Self::Addition => "{++",
            Self::Deletion => "{--",
            Self::Substitution => "{~~",
        }
    }

    pub(crate) const fn close(self) -> &'static str {
        match self {
            Self::Comment => "<<}",
            Self::Highlight => "==}",
            Self::Addition => "++}",
            Self::Deletion => "--}",
            Self::Substitution => "~~}",
        }
    }
}

#[test]
fn all_markers_use_the_byte_widths_assumed_by_edits() {
    for marker in Marker::ALL {
        assert_eq!(marker.open().len(), Marker::OPEN_WIDTH);
        assert_eq!(marker.close().len(), Marker::CLOSE_WIDTH);
    }
}

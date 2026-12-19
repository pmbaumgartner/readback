//! Markup problems reported by the parser, review assembly and edits.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// What a diagnostic reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticCode {
    UnclosedComment,
    UnclosedHighlight,
    UnclosedAddition,
    UnclosedDeletion,
    UnclosedSubstitution,
    NestedReview,
    UnsafeTableRowThread,
    UnparsedMarkdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: DiagnosticCode,
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

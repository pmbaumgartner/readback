//! Why a review edit was refused.
use crate::review::Diagnostic;

/// Why a review edit was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("Enter a comment or label.")]
    EmptyComment,
    /// Comment text holds `<<}`.
    #[error("Comment text cannot contain its closing delimiter `<<}}`.")]
    CommentDelimiter,
    /// Comment text starts with `@handle: `, which would read as its author.
    #[error("Comment text cannot start with an author handle and a colon, such as `@name: `.")]
    AuthorSyntax,
    #[error("Invalid or overlapping source splices.")]
    InvalidSplices,
    /// The edit would add this error diagnostic.
    #[error("{}", .0.message)]
    Diagnostic(Diagnostic),
    /// No review item starts at the offset.
    #[error("The review target no longer exists. Refresh the selection.")]
    TargetGone,
    /// No thread comment starts at the offset.
    #[error("The comment no longer exists. Refresh the selection.")]
    CommentGone,
    /// The comment would land in literal content or a suggestion's handle-only comment.
    #[error(
        "Cannot place a comment here: it would be literal content or a suggestion's handle-only comment, not a review thread. If the block is unclosed, close its fence or tag in Edit mode, then retry."
    )]
    Unplaceable,
    #[error("Select a suggestion to accept or reject.")]
    NotASuggestion,
    #[error("The replacement would add or hide review markup. Edit the wording and try again.")]
    ChangedReviewMarkup,
    #[error(
        "Cannot anchor selection after an unclosed code fence. Close the fence in Edit mode, then retry."
    )]
    UnclosedFence,
    #[error("Cannot anchor selection: expected a nonempty, in-bounds range.")]
    InvalidRange,
    #[error("Cannot anchor selection: boundary splits a source character or CRLF.")]
    SplitBoundary,
    #[error("Cannot anchor selection: selection intersects YAML frontmatter.")]
    InFrontmatter,
    #[error("Cannot anchor selection: no Markdown content selected.")]
    NoContent,
    #[error(
        "This selection partially overlaps existing review markup. Select its whole highlight or reply to its thread."
    )]
    PartialOverlap,
    #[error("The expanded selection overlaps existing review markup.")]
    ExpandedOverlap,
    #[error("Cannot highlight this selection without changing review delimiter boundaries.")]
    DelimiterBoundaries,
}

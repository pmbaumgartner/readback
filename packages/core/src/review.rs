use crate::mdast::Node;
use crate::{
    Lines, SourceRange,
    grammar::{
        Markup, MarkupPart, MarkupSpan, ParsedComment, ReviewMarkupItem, is_agent_handle, scan,
    },
    sections::{BlockKind, ReviewBlock, ReviewSection, block_at, document_index},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsOn {
    Agent,
    Reviewer,
}
/// The first issue the reviewer needs to address before approving a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalBlocker {
    MarkupError { line: usize },
    UndecidedSuggestions,
    WaitingOnAgent,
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
/// The block a comment without a highlight is on, as feedback describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockAnchor {
    pub kind: BlockKind,
    pub start_line: usize,
    pub end_line: usize,
    pub excerpt: String,
}
/// A review id: `s<n>` for a suggestion, `c<n>` for a thread comment. Suggestions and
/// comments count separately from 1, in document order, so an id names a current position
/// rather than an identity; `ReviewSourceEdit::ids` carries ids across an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReviewId {
    Comment(u32),
    Suggestion(u32),
}
impl std::fmt::Display for ReviewId {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Comment(n) => write!(f, "c{n}"),
            Self::Suggestion(n) => write!(f, "s{n}"),
        }
    }
}
/// A review item's ids: its suggestion's, for a suggestion, and its thread comments'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ItemIds {
    suggestion: Option<u32>,
    /// The first thread comment's number; the others follow it.
    first_comment: u32,
}
impl ItemIds {
    /// The suggestion's id, or else its first comment's.
    pub(crate) fn id(self) -> ReviewId {
        self.suggestion
            .map_or(ReviewId::Comment(self.first_comment), ReviewId::Suggestion)
    }
    /// The ids of a thread of `comments` comments.
    pub(crate) fn comments(self, comments: usize) -> impl Iterator<Item = ReviewId> {
        (self.first_comment..).take(comments).map(ReviewId::Comment)
    }
}
/// Numbers review items in document order.
#[derive(Default)]
struct Numbering {
    comments: u32,
    suggestions: u32,
}
impl Numbering {
    fn next(&mut self, item: &ReviewMarkupItem) -> ItemIds {
        let suggestion = matches!(item.markup(), Some(Markup::Suggestion { .. })).then(|| {
            self.suggestions += 1;
            self.suggestions
        });
        let first_comment = self.comments + 1;
        self.comments += item.thread().len() as u32;
        ItemIds {
            suggestion,
            first_comment,
        }
    }
}
/// Each review item in scanned markup (bare highlights are none) with its ids.
pub(crate) fn review_ids(
    markup: &[ReviewMarkupItem],
) -> impl Iterator<Item = (&ReviewMarkupItem, ItemIds)> {
    let mut numbering = Numbering::default();
    markup
        .iter()
        .filter(|i| i.is_review())
        .map(move |item| (item, numbering.next(item)))
}
/// An actionable review item, a comment thread or a suggestion (never a bare highlight),
/// with its 1-based `line` and `column`, the block it is on, who it waits on
/// (`waits_on`) and its review ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewItem {
    pub offset: usize,
    /// End of the item's own marker; `end_offset` also covers its thread.
    pub marker_end_offset: usize,
    pub end_offset: usize,
    pub markup: Markup,
    pub thread: Vec<ParsedComment>,
    /// For a comment without a highlight, the block it is on.
    pub block_anchor: Option<BlockAnchor>,
    pub line: usize,
    pub column: usize,
    pub waits_on: WaitsOn,
    ids: ItemIds,
    /// The item's block in `ReviewDocument::blocks`: the innermost one holding its first
    /// drawn character (a comment without a highlight draws none, so its position), or
    /// else the block ending last before it. None before every block, as for a document
    /// comment.
    pub block: Option<usize>,
}
impl ReviewItem {
    /// The suggestion's id, or else its first comment's.
    pub fn id(&self) -> ReviewId {
        self.ids.id()
    }
    /// Each thread comment's id.
    pub fn comment_ids(&self) -> impl Iterator<Item = ReviewId> {
        self.ids.comments(self.thread.len())
    }
    /// Whether the thread is a question: its last comment is one. `waits_on` says who is to
    /// answer it.
    pub fn is_question(&self) -> bool {
        self.thread.last().is_some_and(|c| c.question)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSummary {
    /// Comment items: standalone comments and highlights with a thread, however many
    /// comments each thread holds.
    pub comment_threads: usize,
    pub suggestions: usize,
    pub waiting_on_agent: usize,
    pub waiting_on_reviewer: usize,
}
fn review_thread_waits_on(thread: &[ParsedComment], author: Option<&str>) -> WaitsOn {
    let h = if let Some(last) = thread.last() {
        last.handle.as_deref()
    } else {
        author
    };
    if h.is_some_and(is_agent_handle) {
        WaitsOn::Reviewer
    } else {
        WaitsOn::Agent
    }
}
/// A review item, not placed in a block yet; `None` for a plain highlight.
fn review_item(lines: &Lines<'_>, item: ReviewMarkupItem, ids: ItemIds) -> Option<ReviewItem> {
    let ReviewMarkupItem {
        offset,
        marker_end_offset,
        end_offset,
        content,
    } = item;
    let crate::grammar::ScannedContent::Review { markup, thread } = content else {
        return None;
    };
    let (line, column) = lines.location(offset);
    let author = match &markup {
        Markup::Suggestion {
            suggestion_author, ..
        } => suggestion_author.as_deref(),
        Markup::Comment { .. } => None,
    };
    Some(ReviewItem {
        waits_on: review_thread_waits_on(&thread, author),
        offset,
        marker_end_offset,
        end_offset,
        markup,
        thread,
        block_anchor: None,
        line,
        column,
        ids,
        block: None,
    })
}
/// The feedback description of the block a comment is on.
fn block_anchor(lines: &Lines<'_>, block: &ReviewBlock) -> BlockAnchor {
    let body = &lines.source[block.from..block.to];
    let mut excerpt = String::new();
    for word in body.split_whitespace() {
        if excerpt.len() >= 80 * 4 {
            break;
        }
        if !excerpt.is_empty() {
            excerpt.push(' ');
        }
        excerpt.push_str(word);
    }
    BlockAnchor {
        kind: block.kind,
        start_line: lines.line(block.from),
        end_line: lines.line(block.to.saturating_sub(1).max(block.from)),
        excerpt: excerpt.chars().take(80).collect(),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Highlight,
    Addition,
    Deletion,
    SubstitutionOriginal,
    SubstitutionReplacement,
}
/// A half-open byte range in markup-stripped clean text, not source Markdown.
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
    /// The review item it belongs to, in `ReviewDocument::items`; None for a bare
    /// highlight.
    pub item: Option<usize>,
}
/// The source with review markup removed: highlight and suggestion payloads stay
/// as marks, while delimiters, attribution and threads disappear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanText {
    pub text: String,
    /// The source offset of each clean byte, then the source end.
    pub to_source: Vec<usize>,
    pub marks: Vec<Mark>,
}
impl CleanText {
    /// The source range of the clean bytes `from..to`: from its first byte to just past
    /// its last.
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
struct Stripper<'a> {
    source: &'a str,
    out: CleanText,
}
impl Stripper<'_> {
    fn copy(&mut self, from: usize, to: usize) {
        if to <= from {
            return;
        }
        self.out.text.push_str(&self.source[from..to]);
        self.out.to_source.extend(from..to);
    }
    fn mark(&mut self, kind: MarkKind, from: usize, to: usize, item: Option<usize>) {
        let start = self.out.to_source.len();
        self.copy(from, to);
        self.out.marks.push(Mark {
            kind,
            range: CleanRange {
                from: start,
                to: self.out.to_source.len(),
            },
            item,
        });
    }
}
/// Everything Review draws from one source revision, and what the CLI and feedback read:
/// its review items and diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewDocument {
    /// The source's tree, or `None` when it is `mdast`: a source without review markup
    /// is its own clean text.
    source_tree: Option<Node>,
    /// Where the source's review markup lies, bare highlights too.
    pub(crate) source_markup: Vec<MarkupSpan>,
    /// What each byte of the source's review markup is, for coloring the source: ranges
    /// in order, without overlaps.
    pub markup_parts: Vec<(std::ops::Range<usize>, MarkupPart)>,
    pub clean: CleanText,
    pub items: Vec<ReviewItem>,
    pub diagnostics: Vec<Diagnostic>,
    /// The Markdown tree of the clean text, with byte positions in it. A text node that
    /// opens with a backslash escape starts at the backslash.
    pub mdast: Node,
    pub sections: Vec<ReviewSection>,
    pub blocks: Vec<ReviewBlock>,
    /// Source ranges of literal text (code, escapes), where a selection may not end.
    pub literals: Vec<SourceRange>,
}
impl ReviewDocument {
    /// The Markdown tree of the source, with byte positions in it.
    pub(crate) fn source_tree(&self) -> &Node {
        self.source_tree.as_ref().unwrap_or(&self.mdast)
    }
    /// The innermost block holding a source position, ends included, or else the block
    /// that ends last before it.
    pub fn block_at(&self, position: usize) -> Option<usize> {
        block_at(&self.blocks, position)
    }
    /// The last section starting at or before a source offset.
    pub fn section_at(&self, position: usize) -> Option<&ReviewSection> {
        let n = self.sections.partition_point(|s| s.from <= position);
        self.sections[..n].last()
    }
    /// Items awaiting this participant, with their indices for review navigation.
    pub fn waiting_on(&self, side: WaitsOn) -> impl Iterator<Item = (usize, &ReviewItem)> {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, item)| item.waits_on == side)
    }
    pub fn summary(&self) -> ReviewSummary {
        let count = |f: &dyn Fn(&ReviewItem) -> bool| self.items.iter().filter(|i| f(i)).count();
        ReviewSummary {
            comment_threads: count(&|i| matches!(i.markup, Markup::Comment { .. })),
            suggestions: count(&|i| matches!(i.markup, Markup::Suggestion { .. })),
            waiting_on_agent: self.waiting_on(WaitsOn::Agent).count(),
            waiting_on_reviewer: self.waiting_on(WaitsOn::Reviewer).count(),
        }
    }
    /// Whether the reviewer can approve the text as it stands: all review markup was read,
    /// nothing waits on the agent and no suggestion is undecided. Threads waiting on the
    /// reviewer do not stand in the way.
    pub fn approvable(&self) -> bool {
        self.approval_blocker().is_none()
    }
    /// Fix unreadable markup first because it can hide further review items.
    pub fn approval_blocker(&self) -> Option<ApprovalBlocker> {
        if let Some(error) = self.first_error() {
            return Some(ApprovalBlocker::MarkupError { line: error.line });
        }
        let mut blocker = None;
        for item in &self.items {
            if matches!(item.markup, Markup::Suggestion { .. }) {
                return Some(ApprovalBlocker::UndecidedSuggestions);
            }
            if item.waits_on == WaitsOn::Agent {
                blocker = Some(ApprovalBlocker::WaitingOnAgent);
            }
        }
        blocker
    }
    /// The agent's questions waiting on the reviewer.
    pub fn unanswered_questions(&self) -> usize {
        self.waiting_on(WaitsOn::Reviewer)
            .filter(|(_, item)| item.is_question())
            .count()
    }
    /// Whether a markup error kept some review markup from being read.
    pub fn has_errors(&self) -> bool {
        self.first_error().is_some()
    }
    fn first_error(&self) -> Option<&Diagnostic> {
        self.diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
    }
}
pub fn review_document(source: &str) -> ReviewDocument {
    let lines = Lines::new(source);
    let crate::grammar::Scanned {
        structure,
        markup,
        mut diagnostics,
        mdast: source_tree,
    } = scan(&lines);
    // Without review markup the clean text is the source, whose parse then serves both.
    let reuse = markup.is_empty() && !structure.unparsed;
    let source_markup = markup.iter().map(ReviewMarkupItem::span).collect();
    // Strip the markup, numbering review items as they come: delimiters, attribution and
    // threads go, and highlight and suggestion payloads stay as marks.
    let mut s = Stripper {
        source,
        out: CleanText {
            text: String::new(),
            to_source: vec![],
            marks: vec![],
        },
    };
    let mut items = vec![];
    let mut numbering = Numbering::default();
    let mut cursor = 0;
    let mut markup_parts = vec![];
    for m in markup {
        s.copy(cursor, m.offset);
        cursor = m.end_offset;
        m.parts(&mut markup_parts);
        let item = m.is_review().then_some(items.len());
        m.for_each_body(|kind, body| s.mark(kind, body.from, body.to, item));
        if item.is_some() {
            let ids = numbering.next(&m);
            items.extend(review_item(&lines, m, ids));
        }
    }
    s.copy(cursor, source.len());
    s.out.to_source.push(source.len());
    let clean = s.out;
    // Where each item starts: its first drawn character, or its markup when it draws none.
    let mut drawn = vec![None; items.len()];
    for m in &clean.marks {
        if let Some(i) = m.item {
            drawn[i].get_or_insert(clean.to_source[m.range.from]);
        }
    }
    let starts: Vec<usize> = (drawn.iter().zip(&items))
        .map(|(at, i)| at.unwrap_or(i.offset))
        .collect();
    let (mdast, source_tree) = if reuse {
        (source_tree, None)
    } else {
        // Review shows text the parser fails on as its source.
        let mdast = crate::mdast::parse(&clean.text).unwrap_or_else(|| {
            if !diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::UnparsedMarkdown)
            {
                diagnostics.push(crate::grammar::unparsed(&lines));
            }
            crate::mdast::literal(&clean.text)
        });
        (mdast, Some(source_tree))
    };
    let (sections, blocks, tables) = document_index(&clean, &mdast, &starts);
    for (item, &at) in items.iter_mut().zip(&starts) {
        item.block = block_at(&blocks, at);
        if let Some(block) = item.block.map(|b| &blocks[b])
            && item.markup.is_standalone()
        {
            item.block_anchor = Some(block_anchor(&lines, block));
        }
        // A table anywhere, in a quote or a list too, keeps a thread in its row.
        if tables.iter().any(|t| t.from <= at && at <= t.to)
            && item
                .thread
                .iter()
                .any(|t| t.content.contains(['|', '\r', '\n']))
        {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: DiagnosticCode::UnsafeTableRowThread,
                message: "Table-row thread contains a pipe or newline; move the thread after the table to avoid corrupting its rows.".into(),
                offset: item.offset,
                line: item.line,
                column: item.column,
            });
        }
    }
    ReviewDocument {
        source_tree,
        source_markup,
        markup_parts,
        clean,
        items,
        diagnostics,
        mdast,
        sections,
        blocks,
        literals: structure.literal,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::mdast::Kind;
    #[test]
    fn waits_on_and_summary() {
        let i = review_document(
            "{++one++}{>>@ai:claude<<}\n\n{--two--}{>>@ai:codex<<}{>>Keep this.<<}\n\n{~~rough~>specific~~}{>>@alice<<}{>>@ai:codex: Please review.<<}",
        );
        assert_eq!(
            i.summary(),
            ReviewSummary {
                comment_threads: 0,
                suggestions: 3,
                waiting_on_agent: 1,
                waiting_on_reviewer: 2
            }
        );
        assert_eq!(
            i.items.iter().map(|i| i.waits_on).collect::<Vec<_>>(),
            vec![WaitsOn::Reviewer, WaitsOn::Agent, WaitsOn::Reviewer]
        );
    }
    #[test]
    fn a_thread_is_a_question_while_its_last_comment_is_one() {
        let d = review_document(
            "{==a==}{>>Q: why?<<}\n\n{==b==}{>>Q: why?<<}{>>Then switch it.<<}\n\n{==c==}{>>Too vague.<<}{>>@ai:codex: Question: cite or cut? I recommend citing.<<}",
        );
        let questions: Vec<_> = d
            .items
            .iter()
            .map(|i| (i.is_question(), i.waits_on))
            .collect();
        assert_eq!(
            questions,
            [
                (true, WaitsOn::Agent),
                (false, WaitsOn::Agent),
                (true, WaitsOn::Reviewer)
            ]
        );
        // Only the agent's question waits on the reviewer.
        assert_eq!(d.unanswered_questions(), 1);
    }
    #[test]
    fn approvable_once_nothing_waits_on_the_agent_and_no_suggestion_is_undecided() {
        use ApprovalBlocker::{MarkupError, UndecidedSuggestions, WaitingOnAgent};
        for (source, blocker) in [
            ("", None),
            ("{==Claim==}{>>Source?<<}{>>@ai:codex: The survey.<<}", None),
            ("{==Claim==}{>>Source?<<}", Some(WaitingOnAgent)),
            // An agent suggestion waits on the reviewer, but is undecided.
            ("{++text++}{>>@ai:codex<<}", Some(UndecidedSuggestions)),
            ("{>>Question?<<} {++text++}", Some(UndecidedSuggestions)),
            // Unread markup may hide feedback.
            (
                "{>>@ai:codex: Done.<<} {++unclosed",
                Some(MarkupError { line: 1 }),
            ),
            ("{++text++}\n\n{>>unclosed", Some(MarkupError { line: 3 })),
        ] {
            let document = review_document(source);
            assert_eq!(document.approval_blocker(), blocker, "{source}");
            assert_eq!(document.approvable(), blocker.is_none(), "{source}");
        }
    }
    #[test]
    fn block_anchors_crlf() {
        for (kind, block, lines) in [
            ("code", "```md\nexample\n```", (3, 5)),
            ("hr", "---", (3, 3)),
            ("table", "| A | B |\n| - | - |\n| a | b |", (3, 5)),
            ("blockquote", "> First\n>\n> Second", (3, 5)),
            ("alert", "> [!WARNING]\n> First\n>\n> Second", (3, 6)),
            // A comment after a list is on its last item.
            ("list-item", "- First\n  - Nested", (4, 4)),
        ] {
            let s = format!(
                "# Heading\r\n\r\n{}\r\n\r\n{{>>@human: Please check.<<}}",
                block.replace('\n', "\r\n")
            );
            let i = review_document(&s);
            assert_eq!(i.items.len(), 1);
            let a = i.items[0].block_anchor.as_ref().unwrap();
            // As CLI JSON and feedback text name it.
            assert_eq!(a.kind.to_string(), kind);
            assert_eq!((a.start_line, a.end_line), lines);
            assert!(!a.excerpt.is_empty());
        }
    }
    #[test]
    fn document_and_passage_threads_are_on_no_block() {
        for prefix in ["", "---\ntitle: Draft\n---\n\n"] {
            let i = review_document(&format!(
                "{prefix}{{>>@human: Document note.<<}}\n\n# Heading"
            ));
            assert!(i.items[0].block_anchor.is_none());
        }
        let i = review_document("Paragraph {>>Inline.<<}\n\n{==Passage==}{>>Highlighted.<<}");
        let inline = i.items[0].block_anchor.as_ref().unwrap();
        assert_eq!(
            (inline.kind, inline.excerpt.as_str()),
            (BlockKind::Paragraph, "Paragraph")
        );
        assert!(i.items[1].block_anchor.is_none());
        assert_eq!(i.items[1].markup.anchor_text(), Some("Passage"));
    }
    #[test]
    fn table_warning_is_nonfatal() {
        for body in ["pipe | inside", "line\nbreak"] {
            let r = review_document(&format!(
                "| A | B |\n| - | - |\n| {{==a==}}{{>>@human: {body}<<}} | b |"
            ));
            assert_eq!(r.diagnostics.len(), 1);
            assert_eq!(r.diagnostics[0].severity, Severity::Warning);
            assert_eq!(r.diagnostics[0].code, DiagnosticCode::UnsafeTableRowThread);
            assert_eq!(r.diagnostics[0].line, 3);
        }
        // A table in a block quote too.
        let r = review_document("> | A |\n> | - |\n> | {==a==}{>>x | y<<} |");
        assert_eq!(r.diagnostics.len(), 1);
        assert_eq!(r.diagnostics[0].code, DiagnosticCode::UnsafeTableRowThread);
        let r = review_document(
            "| A | B |\n| - | - |\n| {==a==}{>>Safe.<<} | b |\n\n{>>Pipe | and\nnewline.<<}",
        );
        assert!(r.diagnostics.is_empty());
        assert_eq!(r.summary().comment_threads, 2);
    }
    #[test]
    fn locations_count_line_breaks_and_unicode_characters() {
        for nl in ["\n", "\r\n", "\r"] {
            let doc = review_document(&format!("one{nl}é {{>>two<<}}{nl}😀 {{++broken"));
            let item = &doc.items[0];
            let error = &doc.diagnostics[0];
            assert_eq!((item.line, item.column), (2, 3), "{nl:?}");
            assert_eq!((error.line, error.column), (3, 3), "{nl:?}");
        }
    }
    #[test]
    fn frontmatter_locations_and_long_lines() {
        let i = review_document("---\r\ntitle: \"{++metadata++}\"\r\n---\r\n\r\n{++prose++}\r\n");
        assert_eq!(i.items.len(), 1);
        assert_eq!((i.items[0].line, i.items[0].column), (5, 1));
        let i = review_document(&format!("{} {{++live++}}", "x".repeat(150_000)));
        assert_eq!(i.items[0].column, 150002);
    }
    #[test]
    fn authored_comments_mentions_and_waits_on() {
        let i = review_document(
            "{>>@ai: Proposed text.<<}\n\n{>>@dave: Please revise.<<}\n\n{>>@dave should check<<}",
        );
        assert_eq!(
            i.items
                .iter()
                .map(|i| (
                    i.thread[0].content.as_str(),
                    i.thread[0].handle.as_deref(),
                    i.waits_on
                ))
                .collect::<Vec<_>>(),
            vec![
                ("Proposed text.", Some("@ai"), WaitsOn::Reviewer),
                ("Please revise.", Some("@dave"), WaitsOn::Agent),
                ("@dave should check", None, WaitsOn::Agent)
            ]
        );
        let i = review_document(
            "{++text++}{>>Explain this.<<}\n\n{>>Standalone<<}{>>Second comment<<}",
        );
        assert_eq!(i.items.len(), 2);
        assert_eq!(i.items[1].thread.len(), 2);
        assert_eq!(i.summary().waiting_on_agent, 2);
        assert!(review_document("{==remember==}").items.is_empty());
        // An agent's suggestion answering a reviewer comment, as the protocol shows it:
        // authored by the agent, and waits on the reviewer.
        let i = review_document(
            "{~~vague~>specific~~}{>>@ai:codex<<}{>>Too vague.<<}{>>@ai:codex: Named it.<<}",
        );
        assert_eq!(i.items.len(), 1);
        assert_eq!(i.items[0].waits_on, WaitsOn::Reviewer);
        assert!(matches!(
            &i.items[0].markup,
            crate::grammar::Markup::Suggestion { suggestion_author: Some(a), .. } if a == "@ai:codex"
        ));
        assert!(i.diagnostics.is_empty());
    }
    #[test]
    fn highlight_thread_location_summary_and_span() {
        let s = "# Draft\n\n{==Claim==}{>>Needs evidence.<<}{>>@ai:claude: Added a source.<<}";
        let i = review_document(s);
        assert!(i.diagnostics.is_empty());
        assert_eq!(i.items.len(), 1);
        let item = &i.items[0];
        assert_eq!((item.line, item.column), (3, 1));
        assert_eq!(&s[item.offset..item.end_offset], s.lines().nth(2).unwrap());
        assert_eq!(
            i.summary(),
            ReviewSummary {
                comment_threads: 1,
                suggestions: 0,
                waiting_on_agent: 0,
                waiting_on_reviewer: 1
            }
        );
    }
    #[test]
    fn review_document_ordinals_waits_on_and_clean_map() {
        let s = "😀 {==bare==} {++add++}{>>@ai<<}{>>Why?<<}\r\n\r\n{==Claim==}{>>Q<<}{>>@ai:codex: A<<}\r\n\r\n{~~old~>new~~}";
        let d = review_document(s);
        assert_eq!(d.clean.text, "😀 bare add\r\n\r\nClaim\r\n\r\noldnew");
        assert_eq!(
            d.items
                .iter()
                .map(|i| (
                    i.id().to_string(),
                    i.comment_ids().map(|c| c.to_string()).collect::<Vec<_>>(),
                    i.waits_on
                ))
                .collect::<Vec<_>>(),
            vec![
                ("s1".into(), vec!["c1".into()], WaitsOn::Agent),
                (
                    "c2".into(),
                    vec!["c2".into(), "c3".into()],
                    WaitsOn::Reviewer
                ),
                ("s2".into(), vec![], WaitsOn::Agent),
            ]
        );
        let (clean, source) = (d.clean.text.as_bytes(), s.as_bytes());
        assert_eq!(d.clean.to_source.len(), clean.len() + 1);
        assert_eq!(*d.clean.to_source.last().unwrap(), source.len());
        for (i, &at) in d.clean.to_source[..clean.len()].iter().enumerate() {
            assert_eq!(clean[i], source[at]);
        }
        let marks: Vec<_> = d
            .clean
            .marks
            .iter()
            .map(|m| {
                (
                    m.kind,
                    d.clean.text[m.range.from..m.range.to].to_owned(),
                    m.item,
                )
            })
            .collect();
        assert_eq!(
            marks,
            vec![
                (MarkKind::Highlight, "bare".into(), None),
                (MarkKind::Addition, "add".into(), Some(0)),
                (MarkKind::Highlight, "Claim".into(), Some(1)),
                (MarkKind::SubstitutionOriginal, "old".into(), Some(2)),
                (MarkKind::SubstitutionReplacement, "new".into(), Some(2)),
            ]
        );
        let paragraph = &d.mdast.children[1];
        assert_eq!(
            paragraph.children[0].kind,
            Kind::Text {
                value: "Claim".into()
            }
        );
    }
    #[test]
    fn frontmatter_closes_only_as_markdown_parses_it() {
        // Markdown ends frontmatter only at `---`, so a `...` line leaves the text as prose,
        // whose review markup is live.
        let d = review_document("---\ntitle: {++x++}\n...\n\nBody\n");
        assert_eq!(d.items.len(), 1);
        assert!(d.literals.is_empty());
    }
    #[test]
    fn diagnostic_error_contract() {
        let r = review_document("😀\r\n  {~~old~~}");
        assert_eq!(r.diagnostics.len(), 1);
        let d = &r.diagnostics[0];
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.code, DiagnosticCode::UnclosedSubstitution);
        assert_eq!((d.offset, d.line, d.column), (8, 2, 3));
    }
    #[test]
    fn a_fence_one_list_opens_and_another_cuts_off_parses() {
        // A parser has panicked on this document before.
        let d = review_document("* ~~~\n1.     code");
        assert!(d.diagnostics.is_empty());
        let lists = d.mdast.children.iter();
        assert_eq!(
            lists
                .filter(|n| matches!(n.kind, Kind::List { .. }))
                .count(),
            2
        );
    }
}

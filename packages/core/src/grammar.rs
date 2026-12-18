use crate::mdast::Node;
use crate::{
    Diagnostic, DiagnosticCode, EditError, Lines, MarkKind, Severity, SourceRange,
    structure::{SourceStructure, source_structure},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedComment {
    pub offset: usize,
    pub end_offset: usize,
    pub content: String,
    pub handle: Option<String>,
    /// Whether the comment is a question (`crate::is_question`).
    pub question: bool,
}
/// A suggested change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestionKind {
    Addition {
        text: String,
    },
    Deletion {
        text: String,
    },
    Substitution {
        original_text: String,
        replacement_text: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Markup {
    /// A standalone comment, or a highlight with a thread (`anchor_text`).
    Comment { anchor_text: Option<String> },
    Suggestion {
        change: SuggestionKind,
        suggestion_author: Option<String>,
    },
}
impl Markup {
    pub fn anchor_text(&self) -> Option<&str> {
        match self {
            Self::Comment { anchor_text } => anchor_text.as_deref(),
            Self::Suggestion { .. } => None,
        }
    }

    /// Whether this is a comment without a highlight.
    pub fn is_standalone(&self) -> bool {
        matches!(self, Self::Comment { anchor_text: None })
    }
}
/// A scanned CriticMarkup construct with UTF-8 byte offsets and any attached comment
/// `thread`. A highlight without a thread is a bare highlight: it carries no discussion.
/// `crate::review::ReviewItem` is an actionable one with its location, who it waits on
/// and its review ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScannedContent {
    Highlight(String),
    Review {
        markup: Markup,
        thread: Vec<ParsedComment>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReviewMarkupItem {
    pub(crate) offset: usize,
    pub(crate) marker_end_offset: usize,
    pub(crate) end_offset: usize,
    pub(crate) content: ScannedContent,
}
struct ParsedItem {
    offset: usize,
    marker_end_offset: usize,
    end_offset: usize,
    markup: Markup,
    thread: Vec<ParsedComment>,
}
impl ReviewMarkupItem {
    pub(crate) fn markup(&self) -> Option<&Markup> {
        match &self.content {
            ScannedContent::Review { markup, .. } => Some(markup),
            ScannedContent::Highlight(_) => None,
        }
    }
    pub(crate) fn anchor_text(&self) -> Option<&str> {
        match &self.content {
            ScannedContent::Highlight(text) => Some(text),
            ScannedContent::Review { markup, .. } => markup.anchor_text(),
        }
    }
    pub(crate) fn thread(&self) -> &[ParsedComment] {
        match &self.content {
            ScannedContent::Highlight(_) => &[],
            ScannedContent::Review { thread, .. } => thread,
        }
    }
    fn is_standalone(&self) -> bool {
        matches!(&self.content, ScannedContent::Review { markup, .. } if markup.is_standalone())
    }
    pub(crate) fn span(&self) -> MarkupSpan {
        MarkupSpan {
            offset: self.offset,
            marker_end_offset: self.marker_end_offset,
            end_offset: self.end_offset,
            highlight: self.anchor_text().is_some(),
        }
    }

    /// Visit payloads in source order, including empty spans.
    pub(crate) fn for_each_body(&self, mut visit: impl FnMut(MarkKind, SourceRange)) {
        let from = self.offset + Marker::OPEN_WIDTH;
        let to = self.marker_end_offset - Marker::CLOSE_WIDTH;
        match &self.content {
            ScannedContent::Review {
                markup: Markup::Comment { anchor_text: None },
                ..
            } => {}
            ScannedContent::Highlight(_)
            | ScannedContent::Review {
                markup: Markup::Comment { .. },
                ..
            } => visit(MarkKind::Highlight, SourceRange { from, to }),
            ScannedContent::Review {
                markup: Markup::Suggestion { change, .. },
                ..
            } => match change {
                SuggestionKind::Addition { .. } => {
                    visit(MarkKind::Addition, SourceRange { from, to })
                }
                SuggestionKind::Deletion { .. } => {
                    visit(MarkKind::Deletion, SourceRange { from, to })
                }
                SuggestionKind::Substitution { original_text, .. } => {
                    let separator = from + original_text.len();
                    visit(
                        MarkKind::SubstitutionOriginal,
                        SourceRange {
                            from,
                            to: separator,
                        },
                    );
                    visit(
                        MarkKind::SubstitutionReplacement,
                        SourceRange {
                            from: separator + Marker::SEPARATOR_WIDTH,
                            to,
                        },
                    );
                }
            },
        }
    }
    /// Whether this construct carries an actionable review.
    pub(crate) fn is_review(&self) -> bool {
        matches!(self.content, ScannedContent::Review { .. })
    }

    /// Add what each of the construct's bytes is: ranges in order, without overlaps.
    pub(crate) fn parts(&self, parts: &mut Vec<(std::ops::Range<usize>, MarkupPart)>) {
        type Parts = Vec<(std::ops::Range<usize>, MarkupPart)>;
        fn push(parts: &mut Parts, from: usize, to: usize, part: MarkupPart) {
            if from < to {
                parts.push((from..to, part));
            }
        }
        /// Delimiters around a body.
        fn delimited(parts: &mut Parts, from: usize, to: usize, part: MarkupPart) {
            let (body, close) = (from + Marker::OPEN_WIDTH, to - Marker::CLOSE_WIDTH);
            push(parts, from, body, MarkupPart::Marker);
            push(parts, body, close, part);
            push(parts, close, to, MarkupPart::Marker);
        }
        let (from, to) = (self.offset, self.marker_end_offset);
        let mut cursor = from;
        self.for_each_body(|kind, body| {
            push(parts, cursor, body.from, MarkupPart::Marker);
            let part = match kind {
                MarkKind::Highlight => MarkupPart::Highlight,
                MarkKind::Addition | MarkKind::SubstitutionReplacement => MarkupPart::Addition,
                MarkKind::Deletion | MarkKind::SubstitutionOriginal => MarkupPart::Deletion,
            };
            push(parts, body.from, body.to, part);
            cursor = body.to;
        });
        if !self.is_standalone() {
            push(parts, cursor, to, MarkupPart::Marker);
        }
        // A suggestion's author is a comment between it and its thread.
        let thread = self.thread().first().map_or(self.end_offset, |c| c.offset);
        if !self.is_standalone() && to < thread {
            delimited(parts, to, thread, MarkupPart::Comment);
        }
        for c in self.thread() {
            delimited(parts, c.offset, c.end_offset, MarkupPart::Comment);
        }
    }
}
/// Where a scanned construct lies, as `ReviewMarkupItem` offsets do, and whether it is
/// a highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MarkupSpan {
    pub(crate) offset: usize,
    pub(crate) marker_end_offset: usize,
    pub(crate) end_offset: usize,
    highlight: bool,
}
impl MarkupSpan {
    /// Whether a selection is exactly this highlight's body or complete marker.
    /// Attached comments are not part of the anchor.
    pub(crate) fn is_exact_anchor(self, range: SourceRange) -> bool {
        self.highlight
            && ((range.from == self.offset + Marker::OPEN_WIDTH
                && range.to == self.marker_end_offset - Marker::CLOSE_WIDTH)
                || (range.from == self.offset && range.to == self.marker_end_offset))
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Comment,
    Highlight,
    Addition,
    Deletion,
    Substitution,
}
impl Marker {
    pub(crate) const OPEN_WIDTH: usize = 3;
    pub(crate) const CLOSE_WIDTH: usize = 3;
    pub(crate) const SEPARATOR_WIDTH: usize = 2;
    const ALL: [Self; 5] = [
        Self::Comment,
        Self::Highlight,
        Self::Addition,
        Self::Deletion,
        Self::Substitution,
    ];
    fn unclosed(self) -> DiagnosticCode {
        match self {
            Self::Comment => DiagnosticCode::UnclosedComment,
            Self::Highlight => DiagnosticCode::UnclosedHighlight,
            Self::Addition => DiagnosticCode::UnclosedAddition,
            Self::Deletion => DiagnosticCode::UnclosedDeletion,
            Self::Substitution => DiagnosticCode::UnclosedSubstitution,
        }
    }
    fn open(self) -> &'static str {
        match self {
            Self::Comment => "{>>",
            Self::Highlight => "{==",
            Self::Addition => "{++",
            Self::Deletion => "{--",
            Self::Substitution => "{~~",
        }
    }
    fn close(self) -> &'static str {
        match self {
            Self::Comment => "<<}",
            Self::Highlight => "==}",
            Self::Addition => "++}",
            Self::Deletion => "--}",
            Self::Substitution => "~~}",
        }
    }
}
/// The length of the handle that starts `text`, if one does. A *handle* is the `@name`
/// or `@name:subname` token that opens an attributed comment; the *author* is who it
/// names. Each segment is non-empty ASCII `[A-Za-z0-9._-]+`.
fn handle_prefix(text: &str) -> Option<usize> {
    let segment = |at: usize| {
        let len = text.as_bytes()[at..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            .count();
        (len > 0).then_some(at + len)
    };
    if !text.starts_with('@') {
        return None;
    }
    let name = segment(1)?;
    Some(match text[name..].strip_prefix(':') {
        Some(_) => segment(name + 1).unwrap_or(name),
        None => name,
    })
}
/// Whether `text` is a handle alone.
pub(crate) fn is_valid_handle(text: &str) -> bool {
    handle_prefix(text) == Some(text.len())
}
/// Whether a handle names an agent: `@ai` or `@ai:<harness>`.
pub fn is_agent_handle(handle: &str) -> bool {
    handle == "@ai" || handle.starts_with("@ai:")
}
/// Split a leading `@handle:<ws+>` prefix from comment text, if present.
pub(crate) fn split_authored_comment(content: &str) -> (&str, Option<&str>) {
    let split = handle_prefix(content).and_then(|end| {
        let rest = content[end..].strip_prefix(':')?;
        let body = rest.trim_start_matches(char::is_whitespace);
        (body.len() < rest.len()).then_some((body, Some(&content[..end])))
    });
    split.unwrap_or((content, None))
}
/// Literal ranges sorted by start, as `source_structure` returns them, with the
/// running maximum of their ends so a lookup is a binary search.
struct Literals<'a> {
    ranges: &'a [SourceRange],
    max_end: Vec<usize>,
}
impl<'a> Literals<'a> {
    fn new(ranges: &'a [SourceRange]) -> Self {
        let max_end = ranges
            .iter()
            .scan(0, |max, r| {
                *max = r.to.max(*max);
                Some(*max)
            })
            .collect();
        Self { ranges, max_end }
    }
    /// The first range, in order, that contains `p`.
    fn containing(&self, p: usize) -> Option<&'a SourceRange> {
        let started = self.ranges.partition_point(|r| r.from <= p);
        let i = self.max_end[..started].partition_point(|end| *end <= p);
        self.ranges[..started].get(i)
    }
}
fn delimiter(s: &str, d: &str, from: usize, l: &Literals) -> Option<usize> {
    s[from..]
        .match_indices(d)
        .map(|(i, _)| i + from)
        .find(|p| l.containing(*p).is_none())
}
fn diagnostic(lines: &Lines, code: DiagnosticCode, message: String, p: usize) -> Diagnostic {
    let (line, column) = lines.location(p);
    Diagnostic {
        severity: Severity::Error,
        code,
        message,
        offset: p,
        line,
        column,
    }
}
/// The parser failed on the document, so some of it reads as plain text.
pub(crate) fn unparsed(lines: &Lines) -> Diagnostic {
    let message =
        "The Markdown parser failed on this document, so Readback reads it as plain text.";
    diagnostic(lines, DiagnosticCode::UnparsedMarkdown, message.into(), 0)
}
fn region(
    lines: &Lines,
    std::ops::Range { start, end }: std::ops::Range<usize>,
    l: &Literals,
    out: &mut Vec<ParsedItem>,
    diags: &mut Vec<Diagnostic>,
) {
    let s = lines.source;
    let mut p = start;
    while p < end {
        if let Some(r) = l.containing(p) {
            p = r.to;
            continue;
        }
        let Some(marker) = Marker::ALL
            .into_iter()
            .find(|m| s[p..end].starts_with(m.open()))
        else {
            // Every marker opens with `{`, so skip ahead to the next one.
            p = s.as_bytes()[p + 1..end]
                .iter()
                .position(|b| *b == b'{')
                .map_or(end, |i| p + 1 + i);
            continue;
        };
        let close = marker.close();
        let open_end = p + Marker::OPEN_WIDTH;
        let finish = delimiter(&s[..end], close, open_end, l);
        let sep = if marker == Marker::Substitution {
            delimiter(&s[..end], "~>", open_end, l)
        } else {
            None
        };
        let suggestion = |change| Markup::Suggestion {
            change,
            suggestion_author: None,
        };
        let mut thread = vec![];
        // The markup, once its close is found; a substitution also needs its `~>` first.
        let closed = finish.and_then(|q| {
            let body = &s[open_end..q];
            let markup = match marker {
                Marker::Comment => {
                    let (content, handle) = split_authored_comment(body);
                    thread.push(ParsedComment {
                        offset: p,
                        end_offset: q + Marker::CLOSE_WIDTH,
                        content: content.into(),
                        handle: handle.map(str::to_owned),
                        question: crate::is_question(content),
                    });
                    Markup::Comment { anchor_text: None }
                }
                Marker::Highlight => Markup::Comment {
                    anchor_text: Some(body.into()),
                },
                Marker::Addition => suggestion(SuggestionKind::Addition { text: body.into() }),
                Marker::Deletion => suggestion(SuggestionKind::Deletion { text: body.into() }),
                Marker::Substitution => {
                    let sep = sep.filter(|&sep| sep <= q)?;
                    suggestion(SuggestionKind::Substitution {
                        original_text: s[open_end..sep].into(),
                        replacement_text: s[sep + Marker::SEPARATOR_WIDTH..q].into(),
                    })
                }
            };
            Some((q, markup))
        });
        let Some((q, markup)) = closed else {
            let message = match marker {
                Marker::Comment => "Comment marker is missing closing `<<}`.".into(),
                Marker::Highlight => "Highlight marker is missing closing `==}`.".into(),
                Marker::Substitution => {
                    format!("Suggestion marker is missing `~>` or closing `{close}`.")
                }
                _ => format!("Suggestion marker is missing closing `{close}`."),
            };
            diags.push(diagnostic(lines, marker.unclosed(), message, p));
            p += 1;
            continue;
        };
        let body = &s[open_end..q];
        // An opener inside the body; the close may start with the opener's `{`.
        if let Some(n) = body
            .match_indices('{')
            .map(|(i, _)| open_end + i)
            .find(|n| {
                l.containing(*n).is_none()
                    && Marker::ALL.iter().any(|m| s[*n..q].starts_with(m.open()))
            })
        {
            diags.push(diagnostic(
                lines,
                DiagnosticCode::NestedReview,
                "Review markers cannot be nested.".into(),
                n,
            ));
        }
        let (offset, end_offset) = (p, q + Marker::CLOSE_WIDTH);
        out.push(ParsedItem {
            offset,
            marker_end_offset: end_offset,
            end_offset,
            markup,
            thread,
        });
        p = end_offset;
    }
}
/// A source's structure, its review markup in document order and the markup's
/// diagnostics.
pub(crate) struct Scanned {
    pub(crate) structure: SourceStructure,
    /// The GFM parse of the source, frontmatter first.
    pub(crate) mdast: Node,
    pub(crate) markup: Vec<ReviewMarkupItem>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}
/// What a byte of review markup is, for coloring its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkupPart {
    /// A delimiter: `{++`, `~>`, `<<}` and the rest.
    Marker,
    Addition,
    Deletion,
    Highlight,
    Comment,
}

#[cfg(test)]
pub(crate) fn scan_review_items(s: &str) -> (Vec<ReviewMarkupItem>, Vec<Diagnostic>) {
    let Scanned {
        markup,
        diagnostics,
        ..
    } = scan(&Lines::new(s));
    (markup, diagnostics)
}
pub(crate) fn scan(lines: &Lines<'_>) -> Scanned {
    let (c, mdast) = source_structure(lines.source);
    let (mut tokens, mut diagnostics) = (vec![], vec![]);
    if c.unparsed {
        diagnostics.push(unparsed(lines));
    }
    let literal = Literals::new(&c.literal);
    let mut start = 0;
    for b in &c.code {
        region(
            lines,
            start..b.from,
            &literal,
            &mut tokens,
            &mut diagnostics,
        );
        start = b.to;
    }
    region(
        lines,
        start..lines.source.len(),
        &literal,
        &mut tokens,
        &mut diagnostics,
    );
    let comment = |n: &ParsedItem, at: usize| n.markup.is_standalone() && n.offset == at;
    let mut items = vec![];
    let mut iter = tokens.into_iter().peekable();
    while let Some(mut item) = iter.next() {
        let end = item.end_offset;
        if let Markup::Suggestion {
            suggestion_author, ..
        } = &mut item.markup
            && let Some(mut n) = iter.next_if(|n| {
                comment(n, end)
                    && n.thread
                        .first()
                        .is_some_and(|c| c.handle.is_none() && is_valid_handle(&c.content))
            })
        {
            *suggestion_author = Some(n.thread.remove(0).content);
            item.end_offset = n.end_offset;
        }
        while let Some(n) = iter.next_if(|n| comment(n, item.end_offset)) {
            item.end_offset = n.end_offset;
            item.thread.extend(n.thread);
        }
        let content = match item.markup {
            Markup::Comment {
                anchor_text: Some(text),
            } if item.thread.is_empty() => ScannedContent::Highlight(text),
            markup => ScannedContent::Review {
                markup,
                thread: item.thread,
            },
        };
        items.push(ReviewMarkupItem {
            offset: item.offset,
            marker_end_offset: item.marker_end_offset,
            end_offset: item.end_offset,
            content,
        });
    }
    Scanned {
        structure: c,
        mdast,
        markup: items,
        diagnostics,
    }
}

pub(crate) fn check_comment_body_text(s: &str) -> Result<(), EditError> {
    if s.contains("<<}") {
        Err(EditError::CommentDelimiter)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// An addition's text.
    fn added(i: &ReviewMarkupItem) -> &str {
        match i.markup() {
            Some(Markup::Suggestion {
                change: SuggestionKind::Addition { text },
                ..
            }) => text,
            _ => panic!("not an addition"),
        }
    }
    #[test]
    fn markup_parts_split_delimiters_bodies_and_threads() {
        use MarkupPart::*;
        let s = "{~~a*b*~>c~~}{>>@claude<<} {==x==}{>>why<<} `{++code++}` {--y--}";
        let mut parts = vec![];
        for item in scan_review_items(s).0 {
            item.parts(&mut parts);
        }
        let parts: Vec<_> = parts.into_iter().map(|(r, part)| (&s[r], part)).collect();
        assert_eq!(
            parts,
            [
                ("{~~", Marker),
                ("a*b*", Deletion),
                ("~>", Marker),
                ("c", Addition),
                ("~~}", Marker),
                ("{>>", Marker),
                ("@claude", Comment),
                ("<<}", Marker),
                ("{==", Marker),
                ("x", Highlight),
                ("==}", Marker),
                ("{>>", Marker),
                ("why", Comment),
                ("<<}", Marker),
                ("{--", Marker),
                ("y", Deletion),
                ("--}", Marker),
            ]
        );
    }
    #[test]
    fn handles_and_authorship() {
        for h in ["@ai", "@ai:claude", "@a-b.c_1"] {
            assert!(is_valid_handle(h));
        }
        for h in [" @ai", "@ai ", "@a:b:c", "@", "@é"] {
            assert!(!is_valid_handle(h));
        }
        assert_eq!(
            split_authored_comment("@ai:claude: Added."),
            ("Added.", Some("@ai:claude"))
        );
        assert_eq!(
            split_authored_comment("@ai should check"),
            ("@ai should check", None)
        );
    }
    #[test]
    fn thread_grouping() {
        let s = "😀 {==Claim==}{>>Needs evidence.<<}{>>@ai:claude: Added a source.<<}";
        let (items, d) = scan_review_items(s);
        assert!(d.is_empty());
        let i = &items[0];
        assert_eq!(items.len(), 1);
        assert_eq!(i.offset, 5);
        assert_eq!(
            i.markup().unwrap(),
            &Markup::Comment {
                anchor_text: Some("Claim".into())
            }
        );
        assert_eq!(i.thread().len(), 2);
        assert_eq!(&s[i.offset..i.end_offset], &s[5..]);
    }
    #[test]
    fn suggestion_authors_and_nonadjacency() {
        let (v, d) = scan_review_items(
            "{++one++}{>>@ai:claude<<}\n{--two--}{>>@ai:codex<<}{>>Keep.<<}\n{~~rough~>specific~~}{>>@alice<<}{>>@ai: Review.<<}",
        );
        assert!(d.is_empty());
        assert_eq!(v.len(), 3);
        let suggestion = |change, author: &str| Markup::Suggestion {
            change,
            suggestion_author: Some(author.into()),
        };
        assert_eq!(
            v[0].markup().unwrap(),
            &suggestion(
                SuggestionKind::Addition { text: "one".into() },
                "@ai:claude"
            )
        );
        assert!(v[0].thread().is_empty());
        assert_eq!(
            v[1].markup().unwrap(),
            &suggestion(SuggestionKind::Deletion { text: "two".into() }, "@ai:codex")
        );
        assert_eq!(v[1].thread()[0].content, "Keep.");
        assert_eq!(
            v[2].markup().unwrap(),
            &suggestion(
                SuggestionKind::Substitution {
                    original_text: "rough".into(),
                    replacement_text: "specific".into()
                },
                "@alice"
            )
        );
        assert_eq!(scan_review_items("{++x++} {>>@ai<<}").0.len(), 2);
        assert!(!scan_review_items("{==bare==}").0[0].is_review());
        // A bare highlight is no thread for the item before it.
        let (v, _) = scan_review_items("{++x++}{==bare==}");
        assert!(v[0].thread().is_empty() && !v[1].is_review());
    }
    #[test]
    fn parse_failure_explains_the_fallback_at_the_start_of_the_document() {
        let d = unparsed(&Lines::new("A draft\n"));
        assert_eq!(d.code, DiagnosticCode::UnparsedMarkdown);
        assert_eq!(d.severity, Severity::Error);
        assert_eq!((d.offset, d.line, d.column), (0, 1, 1));
        assert!(d.message.contains("plain text"));
    }

    #[test]
    fn diagnostics_and_literal_ranges() {
        for (s, code) in [
            ("{++unfinished", DiagnosticCode::UnclosedAddition),
            ("{--unfinished", DiagnosticCode::UnclosedDeletion),
            ("{>>unfinished", DiagnosticCode::UnclosedComment),
            ("{==unfinished", DiagnosticCode::UnclosedHighlight),
            ("{~~old~~}", DiagnosticCode::UnclosedSubstitution),
            ("{++outer {--inner--}++}", DiagnosticCode::NestedReview),
        ] {
            assert_eq!(
                scan_review_items(s)
                    .1
                    .iter()
                    .map(|d| d.code)
                    .collect::<Vec<_>>(),
                vec![code]
            );
        }
        for s in [
            "`{++inserted++}`",
            "    {++inserted++}\n",
            "[x](https://e.com/{--a--})",
            "![x](https://e.com/{--a--})",
            "<https://e.com/{--a--}>",
            "<span title=\"{>>t<<}\">",
            "```md\n{++inserted++}\n```",
            "~~~\n{++inserted++}\n~~~",
            "```c\n{++i;}\n```\n\nprose\n\n```c\nj++}\n```",
            "```js\nconst label = `item ${++count} of ${~~total}`;\n```",
            "```blade\n{{-- Show the header --}}\n```",
            "```c\n{++unclosed fence",
        ] {
            let (v, d) = scan_review_items(s);
            assert!(v.is_empty(), "{s}");
            assert!(d.is_empty(), "{s}");
        }
        let (v, d) = scan_review_items("{++Use `++}` and `{--literal--}` here++}");
        assert!(d.is_empty());
        assert_eq!(added(&v[0]), "Use `++}` and `{--literal--}` here");
        // A close that starts with an opener's `{` nests nothing.
        for s in ["{==a{==}", "{++x{++}"] {
            assert_eq!(scan_review_items(s).1, [], "{s}");
        }
    }
    #[test]
    fn markers_cannot_cross_code_blocks() {
        for s in [
            "{++prose\n\n```c\nend++}\n```",
            "{++prose\n\n```c\ncode\n```\n\nend++}",
            "{++prose\n\n    code\n\nend++}",
        ] {
            let (v, d) = scan_review_items(s);
            assert!(v.is_empty());
            assert_eq!(d.len(), 1);
            assert_eq!(d[0].code, DiagnosticCode::UnclosedAddition);
        }
    }
    #[test]
    fn comments_containing_fenced_examples_and_subsequent_feedback() {
        let body = "Example:\n```js\nconst value = 1;\n```";
        let s = format!("{{>>{body}<<}}\n\n# Draft\n\n{{>>Another question<<}}");
        let (v, d) = scan_review_items(&s);
        assert!(d.is_empty());
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].thread()[0].content, body);
        assert_eq!(v[1].thread()[0].content, "Another question");
        // Escapes, raw HTML and code spans are literal in a comment across blank lines, so
        // it closes after them and the feedback after it is live.
        for s in [
            "{>>\\<<}\n\n```\nx<<}\n\n{++after++}",
            "{>><b title=\"<<}\">\n\n```\nx<<}\n\n{++after++}",
        ] {
            let (v, d) = scan_review_items(s);
            assert!(d.is_empty(), "{s:?}");
            assert_eq!(v.len(), 2, "{s:?}");
            assert_eq!(v[0].end_offset, s.rfind("<<}").unwrap() + 3, "{s:?}");
        }
        // Bare carriage returns break lines too.
        let s = "{>>`x\r\r<<}`<<}";
        assert_eq!(scan_review_items(s).0[0].end_offset, s.len());
    }
    #[test]
    fn unclosed_markers_in_code_are_literal() {
        for marker in [
            "{>>unfinished",
            "{++unfinished",
            "{--unfinished",
            "{~~unfinished",
            "{==unfinished",
        ] {
            for s in [
                format!("```md\n{marker}\n```\n"),
                format!("`{marker}`"),
                format!("    {marker}\n"),
            ] {
                let (v, d) = scan_review_items(&s);
                assert!(v.is_empty(), "{s}");
                assert!(d.is_empty(), "{s}");
            }
        }
        // Indented code that is a whole comment is code too.
        let (v, d) = scan_review_items("    {>>finished<<}\n\ntext\n");
        assert!(v.is_empty() && d.is_empty());
        let (v, d) = scan_review_items("{>>unclosed\n\n```md\nexample\n```\n");
        assert!(v.is_empty());
        assert_eq!((d[0].offset, d[0].line, d[0].column), (0, 1, 1));
    }
    #[test]
    fn nested_markdown_literal_tokens_keep_only_live_items() {
        let s = [
            "[a\\]b](https://e.com/{--destination--}) {++prose++}",
            "",
            "> ```",
            "> {++example++}",
            "> ```",
            "",
            "> [ref]: https://e.com/{++ref++}",
            ">",
            "> See [ref].",
            "",
            "- item",
            "\t```",
            "\t{++example++}",
            "\t```",
            "",
            "Text[^1].",
            "",
            "[^1]: Note",
            "",
            "    ```",
            "    {++example++} and {++unclosed",
            "    ```",
            "",
            "        {++example++}",
            "",
            "| a | a |",
            "| - | - |",
            "| x\\|y | `{++example++}` |",
            "",
            "```c",
            "{++code++}",
            "```",
            "",
            "{++after++}",
        ]
        .join("\n");
        let (v, d) = scan_review_items(&s);
        assert!(d.is_empty());
        assert_eq!(
            v.iter().map(added).collect::<Vec<_>>(),
            vec!["prose", "after"]
        );
        // An item holding a comment keeps its indentation in columns: a tab after its
        // marker, or a marker alone on its line.
        for s in [
            "-\tone {>>c<<}\n\n      {++live++}",
            "-\n  one {>>c<<}\n\n     {++live++}",
        ] {
            let (v, d) = scan_review_items(s);
            assert!(d.is_empty(), "{s:?}");
            assert_eq!(v.iter().filter_map(|i| i.markup()).count(), 2, "{s:?}");
        }
        // So does a footnote holding a comment or a definition, past its label.
        for (s, items) in [
            (
                "[^1]: one {>>c<<}\n\n    ```\n    {++code++}\n    ```\n\n\t{++live++}",
                2,
            ),
            ("[^1]:  [r]: /{++no++}\n\n    {++live++}", 1),
        ] {
            let (v, d) = scan_review_items(s);
            assert!(d.is_empty(), "{s:?}");
            assert_eq!(v.iter().filter_map(|i| i.markup()).count(), items, "{s:?}");
            let last = &v[v.len() - 1];
            assert_eq!(&s[last.offset..last.end_offset], "{++live++}", "{s:?}");
        }
        for item in v {
            assert_eq!(
                &s[item.offset..item.end_offset],
                format!("{{++{}++}}", added(&item))
            );
        }
    }
    #[test]
    fn definitions_image_alts_escapes_and_multiline_code_spans_are_literal() {
        let live = |s: &str| {
            let (v, d) = scan_review_items(s);
            assert!(d.is_empty(), "{s}");
            v.iter().map(|i| added(i).to_owned()).collect::<Vec<_>>()
        };
        for s in [
            "[x]: /{++no++}\n\n[x]",
            "![{++no++}](x)",
            "paragraph `before\n{>>inside code<<}\nafter`",
            r"\{++Escaped opening++}",
            r"[\{++no++}](x)",
            r"**\{++no++}**",
            r"\\\{++no++}",
        ] {
            assert!(live(s).is_empty(), "{s}");
        }
        assert_eq!(live("[a\\]b {++yes++}](https://e.com/{--no--})"), ["yes"]);
        // A code span's brackets do not end a link's label.
        assert_eq!(live("[`]` {++yes++}](https://e.com/{--no--})"), ["yes"]);
        assert!(live("[`[` text](https://e.com/{++no++})").is_empty());
        for s in [r"\\{++live++}", r"\*{++live++}"] {
            assert_eq!(live(s), ["live"], "{s}");
        }
        // A bare URL is text, so markup in it and against it is live. An autolink's is not.
        assert_eq!(live("{++see https://e.com/a++}"), ["see https://e.com/a"]);
        assert_eq!(
            live("https://e.com/{++live++} www.e.com{++too++}"),
            ["live", "too"]
        );
        assert!(live("<https://e.com/{++no++}>").is_empty());
    }
}

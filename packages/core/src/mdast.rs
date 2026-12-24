//! Readback's Markdown tree: pulldown-cmark's GFM events as nodes, with byte spans into
//! the parsed text.
use crate::line::line_break;
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    /// Byte offsets into the parsed text. A text node that opens with a backslash
    /// escape starts at the backslash.
    pub span: (usize, usize),
    pub children: Vec<Node>,
    /// A literal node's value as runs, in order, each with the parsed text it stands for.
    pub pieces: Vec<Piece>,
}

/// A run of a literal node's value and the parsed text it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// Its length in the value, in bytes.
    pub len: usize,
    /// Where the parsed text holds it; empty for text the parser supplied.
    pub span: (usize, usize),
    /// Whether the run is its span byte for byte. Any other run stands whole for its
    /// whole span: an escaped character, a character reference, a line break.
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Root,
    /// YAML frontmatter between `---` lines that open the document, with any byte order
    /// mark before it and up to one blank line after it.
    Frontmatter,
    Paragraph,
    Heading {
        depth: u8,
    },
    Blockquote,
    /// A GitHub alert: a quote whose first line is `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`,
    /// `[!WARNING]` or `[!CAUTION]` alone, which is not its content.
    Alert {
        kind: AlertKind,
    },
    List {
        ordered: bool,
        start: usize,
    },
    ListItem {
        checked: Option<bool>,
        /// Byte of the opening bracket, as reported by the task list parser.
        marker: Option<usize>,
    },
    /// Fenced or indented code, without its final line break.
    Code {
        value: String,
        fenced: bool,
        /// The first word of a fence's info string.
        lang: Option<String>,
        /// False for a fence that nothing closes; indented code is always closed.
        closed: bool,
    },
    /// Raw HTML: a block of it, or inline in a paragraph.
    Html {
        value: String,
        block: bool,
    },
    ThematicBreak,
    Table {
        align: Vec<Align>,
    },
    TableRow,
    TableCell,
    FootnoteDefinition {
        label: String,
    },
    FootnoteReference {
        label: String,
    },
    /// Text, its soft line breaks as `\n`.
    Text {
        value: String,
    },
    InlineCode {
        value: String,
    },
    /// A hard line break.
    Break,
    Emphasis,
    Strong,
    Delete,
    /// A link, references resolved.
    Link {
        url: String,
    },
    /// An image, its alt text in place of children.
    Image {
        url: String,
        alt: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    /// The title an alert of this kind draws.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
            Self::Caution => "Caution",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_GFM);

/// Parse a document: its frontmatter, then its body. None where the parser fails.
pub fn parse(text: &str) -> Option<Node> {
    // A byte order mark and frontmatter are not Markdown: the parser reads what follows
    // them.
    let mark = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let frontmatter = frontmatter(&text[mark..]).map(|len| mark + len);
    let mut root = parse_from(text, frontmatter.unwrap_or(mark))?;
    root.span.0 = 0;
    let frontmatter = frontmatter.map(|end| node(Kind::Frontmatter, (0, end)));
    root.children.splice(0..0, frontmatter);
    Some(root)
}

/// Parse `text` from `base` on as a document of its own, with spans in `text`. None
/// where the parser fails: a panic is caught, not reported.
pub(crate) fn parse_from(text: &str, base: usize) -> Option<Node> {
    std::panic::catch_unwind(|| {
        let mut builder = Builder {
            source: text,
            root: Frame {
                node: node(Kind::Root, (base, text.len())),
                cursor: base,
            },
            open: vec![],
        };
        for (event, range) in Parser::new_ext(&text[base..], OPTIONS).into_offset_iter() {
            builder.event(event, (base + range.start, base + range.end));
        }
        builder.finish()
    })
    .ok()
}

/// The length of the frontmatter that opens `text`: a `---` line, the lines to the next
/// one, and a blank line after it.
fn frontmatter(text: &str) -> Option<usize> {
    let open = 3 + line_break(text.strip_prefix("---")?);
    let close = (text[open..].match_indices("\n---"))
        .map(|(i, rule)| open + i + rule.len())
        .find(|end| line_break(&text[*end..]) > 0 || *end == text.len())?;
    let end = close + line_break(&text[close..]);
    (open > 3).then_some(end + line_break(&text[end..]))
}

/// Where a document's body starts: past the frontmatter in `tree`, or 0.
pub(crate) fn body_start(tree: &Node) -> usize {
    match tree.children.first() {
        Some(Node {
            kind: Kind::Frontmatter,
            span,
            ..
        }) => span.1,
        _ => 0,
    }
}

/// A tree that shows `source` as one literal code block, for text the parser failed on.
pub(crate) fn literal(source: &str) -> Node {
    let mut code = node(
        Kind::Code {
            value: String::new(),
            fenced: false,
            lang: None,
            closed: true,
        },
        (0, source.len()),
    );
    push(&mut code, source, (0, source.len()), true);
    Node {
        children: vec![code],
        ..node(Kind::Root, (0, source.len()))
    }
}

pub(crate) fn node(kind: Kind, span: (usize, usize)) -> Node {
    Node {
        kind,
        span,
        children: vec![],
        pieces: vec![],
    }
}

/// A node the parser has opened, and where the text none of its children covers starts.
struct Frame {
    node: Node,
    cursor: usize,
}

struct Builder<'a> {
    source: &'a str,
    root: Frame,
    /// The open nodes under the root, the outermost first.
    open: Vec<Frame>,
}

/// Whether a node holds blocks.
fn flow(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Root
            | Kind::Blockquote
            | Kind::Alert { .. }
            | Kind::ListItem { .. }
            | Kind::FootnoteDefinition { .. }
    )
}

/// Add a run to a literal node's value, joining it to the run before it where the two
/// are one stretch of source.
fn push(n: &mut Node, run: &str, span: (usize, usize), exact: bool) {
    let Some(value) = value_mut(&mut n.kind) else {
        return;
    };
    if run.is_empty() {
        return;
    }
    value.push_str(run);
    match n.pieces.last_mut() {
        Some(last) if exact && last.exact && last.span.1 == span.0 => {
            last.len += run.len();
            last.span.1 = span.1;
        }
        _ => n.pieces.push(Piece {
            len: run.len(),
            span,
            exact,
        }),
    }
}

/// Where a node's text ends: before the blanks and the line break after it.
fn text_end(source: &str, (start, end): (usize, usize)) -> usize {
    start
        + source[start..end]
            .trim_end_matches([' ', '\t', '\r', '\n'])
            .len()
}

/// Drop the line break that ends a code or HTML block's value.
fn drop_final_break(n: &mut Node) {
    if let Some(value) = value_mut(&mut n.kind)
        && value.ends_with('\n')
        && let Some(last) = n.pieces.last_mut()
    {
        value.pop();
        last.len = last.len.saturating_sub(1);
        last.span.1 -= usize::from(last.exact);
        if last.len == 0 {
            n.pieces.pop();
        }
    }
}

fn kind(tag: Tag) -> Kind {
    match tag {
        Tag::Heading { level, .. } => Kind::Heading { depth: level as u8 },
        Tag::BlockQuote(None) => Kind::Blockquote,
        Tag::BlockQuote(Some(kind)) => Kind::Alert {
            kind: match kind {
                BlockQuoteKind::Note => AlertKind::Note,
                BlockQuoteKind::Tip => AlertKind::Tip,
                BlockQuoteKind::Important => AlertKind::Important,
                BlockQuoteKind::Warning => AlertKind::Warning,
                BlockQuoteKind::Caution => AlertKind::Caution,
            },
        },
        Tag::CodeBlock(kind) => Kind::Code {
            value: String::new(),
            fenced: matches!(kind, CodeBlockKind::Fenced(_)),
            lang: match kind {
                CodeBlockKind::Fenced(info) => info.split_whitespace().next().map(str::to_owned),
                CodeBlockKind::Indented => None,
            },
            closed: true,
        },
        Tag::HtmlBlock => Kind::Html {
            value: String::new(),
            block: true,
        },
        Tag::List(start) => Kind::List {
            ordered: start.is_some(),
            start: start.unwrap_or(1) as usize,
        },
        Tag::Item => Kind::ListItem {
            checked: None,
            marker: None,
        },
        Tag::FootnoteDefinition(label) => Kind::FootnoteDefinition {
            label: label.into_string(),
        },
        Tag::Table(align) => Kind::Table {
            align: align
                .iter()
                .map(|a| match a {
                    Alignment::None => Align::None,
                    Alignment::Left => Align::Left,
                    Alignment::Center => Align::Center,
                    Alignment::Right => Align::Right,
                })
                .collect(),
        },
        Tag::TableHead | Tag::TableRow => Kind::TableRow,
        Tag::TableCell => Kind::TableCell,
        Tag::Emphasis => Kind::Emphasis,
        Tag::Strong => Kind::Strong,
        Tag::Strikethrough => Kind::Delete,
        Tag::Link {
            link_type: LinkType::Email,
            dest_url,
            ..
        } => Kind::Link {
            url: format!("mailto:{dest_url}"),
        },
        Tag::Link { dest_url, .. } => Kind::Link {
            url: dest_url.into_string(),
        },
        Tag::Image { dest_url, .. } => Kind::Image {
            url: dest_url.into_string(),
            alt: String::new(),
        },
        // A paragraph, and the kinds the options leave off.
        _ => Kind::Paragraph,
    }
}

impl Builder<'_> {
    fn top(&mut self) -> &mut Frame {
        self.open.last_mut().unwrap_or(&mut self.root)
    }

    fn event(&mut self, event: Event, span: (usize, usize)) {
        match event {
            Event::Start(tag) => self.start(kind(tag), span),
            Event::End(end) => {
                // A paragraph the parser left implicit ends with the node that holds it.
                if end != TagEnd::Paragraph && self.top().node.kind == Kind::Paragraph {
                    self.close();
                }
                self.close();
            }
            // A line of a code block or an HTML block.
            Event::Text(line) | Event::Html(line) if self.in_literal() => {
                let source = self.source;
                let top = self.top();
                // The parser reads a line break without its carriage return: the two
                // stand for it.
                let cr = source.get(top.cursor..span.0) == Some("\r") && line.starts_with('\n');
                let (lead, at) = (usize::from(cr), span.0 + usize::from(cr));
                push(&mut top.node, &line[..lead], (span.0 - lead, at), false);
                let exact = source[at..span.1] == line[lead..];
                push(&mut top.node, &line[lead..], (at, span.1), exact);
                top.cursor = span.1;
            }
            Event::Text(text) => self.text(&text, span),
            Event::SoftBreak => self.text("\n", span),
            Event::Code(value) => self.code(&value, span),
            Event::Html(value) | Event::InlineHtml(value) => {
                let mut html = node(
                    Kind::Html {
                        value: String::new(),
                        block: false,
                    },
                    span,
                );
                push(
                    &mut html,
                    &value,
                    span,
                    self.source[span.0..span.1] == *value,
                );
                self.inline(html);
            }
            Event::HardBreak => self.inline(node(Kind::Break, span)),
            Event::FootnoteReference(label) => {
                let label = label.into_string();
                self.inline(node(Kind::FootnoteReference { label }, span));
            }
            Event::Rule => {
                self.end_paragraph();
                let span = (span.0, text_end(self.source, span));
                self.attach(node(Kind::ThematicBreak, span));
            }
            Event::TaskListMarker(checked) => {
                if let Some(item) = (self.open.iter_mut().rev())
                    .find(|f| matches!(f.node.kind, Kind::ListItem { .. }))
                {
                    item.node.kind = Kind::ListItem {
                        checked: Some(checked),
                        marker: Some(span.0),
                    };
                }
                self.top().cursor = span.1;
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => {}
        }
    }

    fn in_literal(&self) -> bool {
        matches!(
            self.open.last().map(|f| &f.node.kind),
            Some(Kind::Code { .. } | Kind::Html { .. })
        )
    }

    fn start(&mut self, kind: Kind, span: (usize, usize)) {
        if matches!(
            kind,
            Kind::Emphasis | Kind::Strong | Kind::Delete | Kind::Link { .. } | Kind::Image { .. }
        ) {
            self.begin_paragraph(span.0);
        } else {
            self.end_paragraph();
        }
        let raw = &self.source[span.0..span.1];
        let cursor = span.0
            + match kind {
                // Past its opening line, which is not its content.
                Kind::Code { fenced: true, .. } => raw.find('\n').map_or(raw.len(), |i| i + 1),
                _ => 0,
            };
        self.open.push(Frame {
            node: node(kind, span),
            cursor,
        });
    }

    /// Open the paragraph the parser leaves implicit around a tight list item's text.
    fn begin_paragraph(&mut self, at: usize) {
        let top = self.top();
        if flow(&top.node.kind) {
            let cursor = top.cursor;
            self.open.push(Frame {
                node: node(Kind::Paragraph, (at, at)),
                cursor,
            });
        }
    }

    /// End an implicit paragraph where a block starts.
    fn end_paragraph(&mut self) {
        if self.top().node.kind == Kind::Paragraph {
            self.close();
        }
    }

    /// Add text to the open node: one text node holds a run of text and soft line breaks.
    fn text(&mut self, text: &str, span: (usize, usize)) {
        self.begin_paragraph(span.0);
        let source = self.source;
        let Frame {
            node: parent,
            cursor,
        } = self.top();
        // The parser reads an escaped character without its backslash, which nothing
        // else covers: the two stand for the character.
        let escaped = span.0 > *cursor
            && source.as_bytes()[span.0 - 1] == b'\\'
            && text
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_punctuation);
        let start = span.0 - usize::from(escaped);
        if !matches!(parent.children.last(), Some(n) if matches!(n.kind, Kind::Text { .. })) {
            let value = String::new();
            parent
                .children
                .push(node(Kind::Text { value }, (start, start)));
        }
        let Some(last) = parent.children.last_mut() else {
            return;
        };
        let exact = source[span.0..span.1] == *text;
        if escaped {
            push(last, &text[..1], (start, span.0 + 1), false);
            push(last, &text[1..], (span.0 + 1, span.1), exact);
        } else {
            push(last, text, span, exact);
        }
        last.span.1 = span.1;
        *cursor = span.1;
    }

    /// A code span: on one line its value is its source without the padding; over
    /// several lines it stands whole for what its backticks hold.
    fn code(&mut self, value: &str, span: (usize, usize)) {
        let ticks = (self.source[span.0..span.1].bytes())
            .take_while(|b| *b == b'`')
            .count();
        let inner = (span.0 + ticks, (span.0 + ticks).max(span.1 - ticks));
        let mut code = node(
            Kind::InlineCode {
                value: String::new(),
            },
            span,
        );
        match self.source[inner.0..inner.1].find(value) {
            Some(i) => push(
                &mut code,
                value,
                (inner.0 + i, inner.0 + i + value.len()),
                true,
            ),
            None => push(&mut code, value, inner, false),
        }
        self.inline(code);
    }

    /// Give the open node an inline child.
    fn inline(&mut self, child: Node) {
        self.begin_paragraph(child.span.0);
        self.attach(child);
    }

    /// End the innermost open node and give it to the node that holds it.
    fn close(&mut self) {
        let Some(Frame { mut node, cursor }) = self.open.pop() else {
            return;
        };
        let source = self.source;
        let (start, end) = node.span;
        // A cell is what its pipes hold, padding too.
        if node.kind != Kind::TableCell {
            node.span.1 = text_end(source, node.span);
        }
        if let (Some(first), Some(last)) = (node.children.first(), node.children.last()) {
            node.span = (start.min(first.span.0), node.span.1.max(last.span.1));
        }
        match &mut node.kind {
            // A fence that closes leaves its closing line after its content.
            Kind::Code { fenced, closed, .. } => {
                *closed = !*fenced
                    || (source.get(cursor..end)).is_some_and(|rest| rest.contains(['`', '~']));
                drop_final_break(&mut node);
            }
            Kind::Html { .. } => drop_final_break(&mut node),
            Kind::Image { alt, .. } => {
                *alt = node.children.iter().map(text).collect();
                node.children.clear();
            }
            _ => {}
        }
        self.attach(node);
    }

    /// Give the open node a child that has ended.
    fn attach(&mut self, child: Node) {
        let parent = self.top();
        parent.cursor = child.span.1;
        parent.node.children.push(child);
    }

    fn finish(mut self) -> Node {
        while !self.open.is_empty() {
            self.close();
        }
        let mut root = self.root.node;
        link_urls(&mut root);
        root
    }
}

/// Make each bare URL in the text under `n` a link, which the parser leaves as text:
/// GFM's autolink extension. A link's own text holds none.
fn link_urls(n: &mut Node) {
    if matches!(n.kind, Kind::Link { .. }) {
        return;
    }
    let mut children = Vec::with_capacity(n.children.len());
    for mut child in std::mem::take(&mut n.children) {
        let mut cuts = match &child.kind {
            Kind::Text { value } => urls(value),
            _ => vec![],
        };
        let Some(text) = value(&child).filter(|_| !cuts.is_empty()) else {
            link_urls(&mut child);
            children.push(child);
            continue;
        };
        // The text before each URL and the URL, in turn, then the text after the last.
        cuts.push(text.len());
        for (i, part) in cut(&child, text, &cuts).into_iter().enumerate() {
            let url = match value(&part) {
                None | Some("") => continue,
                Some(_) if i % 2 == 0 => {
                    children.push(part);
                    continue;
                }
                Some(url) if url.starts_with("www.") => format!("http://{url}"),
                Some(url) => url.to_owned(),
            };
            children.push(Node {
                span: part.span,
                children: vec![part],
                ..node(Kind::Link { url }, (0, 0))
            });
        }
    }
    n.children = children;
}

/// Where the bare URLs in a text node's value start and end, in turn. Each starts with
/// `www.`, `http://` or `https://` at the start of the text or after whitespace or one of
/// `*_~(`, and runs to whitespace or `<`, without the punctuation that ends it or a `)`
/// nothing in it opens.
fn urls(value: &str) -> Vec<usize> {
    let opens = |c: char| c.is_whitespace() || "*_~(".contains(c);
    let starts = value.match_indices(opens).map(|(i, c)| i + c.len());
    let mut cuts = vec![];
    let mut end = 0;
    for from in std::iter::once(0).chain(starts) {
        let rest = &value[from..];
        let prefix = ["https://", "http://", "www."]
            .iter()
            .find(|prefix| from >= end && rest.starts_with(**prefix));
        let Some(prefix) = prefix else {
            continue;
        };
        let url = rest.split(|c: char| c.is_whitespace() || c == '<').next();
        let url = url.unwrap_or(rest);
        end = from + url.len();
        let mut unopened = (url.matches(')').count()).saturating_sub(url.matches('(').count());
        let url = url.trim_end_matches(|c: char| match c {
            ')' => {
                let unmatched = unopened > 0;
                unopened = unopened.saturating_sub(1);
                unmatched
            }
            _ => "?!.,:*_~".contains(c),
        });
        if url.len() > prefix.len() {
            cuts.extend([from, from + url.len()]);
        }
    }
    cuts
}

/// A text node cut at offsets in its value, in order: the text up to each, from the one
/// before it.
fn cut(n: &Node, value: &str, cuts: &[usize]) -> Vec<Node> {
    let mut pieces = n.pieces.iter().peekable();
    // Where the piece at hand starts in the value, and the part being cut.
    let (mut start, mut from) = (0, 0);
    let part = |&to: &usize| {
        let mut part = node(
            Kind::Text {
                value: String::new(),
            },
            (0, 0),
        );
        while let Some(piece) = pieces.peek() {
            let (a, b) = (from.max(start), to.min(start + piece.len));
            if a < b {
                let span = match piece.exact {
                    true => (piece.span.0 + a - start, piece.span.0 + b - start),
                    false => piece.span,
                };
                push(&mut part, &value[a..b], span, piece.exact);
            }
            if start + piece.len > to {
                break;
            }
            start += piece.len;
            pieces.next();
        }
        from = to;
        if let (Some(first), Some(last)) = (part.pieces.first(), part.pieces.last()) {
            part.span = (first.span.0, last.span.1);
        }
        part
    };
    cuts.iter().map(part).collect()
}

fn value_mut(kind: &mut Kind) -> Option<&mut String> {
    match kind {
        Kind::Text { value }
        | Kind::InlineCode { value }
        | Kind::Code { value, .. }
        | Kind::Html { value, .. } => Some(value),
        _ => None,
    }
}

/// A literal node's text: text, code and raw HTML.
pub fn value(n: &Node) -> Option<&str> {
    match &n.kind {
        Kind::Text { value }
        | Kind::InlineCode { value }
        | Kind::Code { value, .. }
        | Kind::Html { value, .. } => Some(value),
        _ => None,
    }
}

/// An image's alt text.
pub fn alt(n: &Node) -> Option<&str> {
    match &n.kind {
        Kind::Image { alt, .. } => Some(alt),
        _ => None,
    }
}

/// A node's text without markup, as a name for what it holds: its literal text, image
/// alt text and a newline for each line break.
pub fn text(n: &Node) -> String {
    if n.kind == Kind::Break {
        return "\n".into();
    }
    match value(n).or_else(|| alt(n)) {
        Some(v) => v.to_owned(),
        None => n.children.iter().map(text).collect(),
    }
}

/// Whether review markers cannot go inside a node, so it takes a block thread: code,
/// tables, rules, images and block HTML.
/// Whether `n` is a Mermaid diagram: a closed fence whose language is `mermaid`. An
/// unclosed fence is still being typed, or broken, so it stays code.
pub fn is_diagram(n: &Node) -> bool {
    matches!(&n.kind, Kind::Code { fenced: true, closed: true, lang: Some(lang), .. }
        if lang.eq_ignore_ascii_case("mermaid"))
}

pub(crate) fn takes_block_thread(n: &Node) -> bool {
    matches!(
        n.kind,
        Kind::Code { .. }
            | Kind::Table { .. }
            | Kind::ThematicBreak
            | Kind::Image { .. }
            | Kind::Html { block: true, .. }
    )
}

/// The spans of the backslash escapes in a text node of `text`'s tree: each backslash
/// with the character it escapes.
pub fn escapes<'a>(n: &'a Node, text: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    (n.pieces.iter())
        .filter(|p| !p.exact && text.as_bytes().get(p.span.0) == Some(&b'\\'))
        .map(|p| p.span)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_runs_to_the_body() {
        for source in [
            "---\r\ntitle: x\r\n---\r\n\r\nbody",
            "\u{feff}---\ntitle: x\n---\n\nbody",
        ] {
            let tree = parse(source).unwrap();
            let body = source.find("body").unwrap();
            assert_eq!(body_start(&tree), body);
            assert_eq!(tree.children[1].span.0, body);
        }
    }

    #[test]
    fn alerts_carry_their_kind_and_a_marker_with_text_after_it_stays_quoted() {
        use AlertKind::*;
        for (marker, kind) in [
            ("NOTE", Note),
            ("tip", Tip),
            ("Important", Important),
            ("WARNING", Warning),
            ("CAUTION", Caution),
        ] {
            let tree = parse(&format!("> [!{marker}]\n> Body *text*\n")).unwrap();
            let alert = &tree.children[0];
            assert_eq!(alert.kind, Kind::Alert { kind });
            assert_eq!(text(alert), "Body text");
        }
        // As on GitHub, the marker line is the quote's first text.
        let source = "> [!NOTE] Heads *up*\n> next line";
        let quote = &parse(source).unwrap().children[0];
        assert_eq!(quote.kind, Kind::Blockquote);
        assert_eq!(text(&quote.children[0]), "[!NOTE] Heads up\nnext line");
    }

    #[test]
    fn standard_shapes_and_escaped_text_starts() {
        let source = "---\ntitle: 😀\n---\n\n\\*😀 **é**\n\n| a |\n| - |\n| b |\n\n- [x] done\n";
        let tree = parse(source).unwrap();
        let top = &tree.children;
        assert_eq!(top[0].kind, Kind::Frontmatter);
        let text = &top[1].children[0];
        assert_eq!(
            text.kind,
            Kind::Text {
                value: "*😀 ".into()
            }
        );
        assert_eq!(text.span.0, source.find("\\*").unwrap());
        assert_eq!(top[1].children[1].kind, Kind::Strong);
        assert!(matches!(top[2].kind, Kind::Table { .. }));
        let item = &top[3].children[0];
        assert_eq!(
            item.kind,
            Kind::ListItem {
                checked: Some(true),
                marker: source.find("[x]"),
            }
        );
        // A tight item's text is a paragraph, as a loose item's is.
        assert_eq!(item.children[0].kind, Kind::Paragraph);
    }

    #[test]
    fn bare_urls_are_links_without_what_ends_them() {
        let links = |source: &str| {
            let tree = parse(source).unwrap();
            (tree.children[0].children.iter())
                .filter_map(|n| match &n.kind {
                    Kind::Link { url } => {
                        Some((url.clone(), source[n.span.0..n.span.1].to_owned()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let link = |url: &str, text: &str| (url.to_owned(), text.to_owned());
        assert_eq!(
            links("See https://a.example/x_(y). And (www.b.example/z), *http://c.example*!"),
            [
                link("https://a.example/x_(y)", "https://a.example/x_(y)"),
                link("http://www.b.example/z", "www.b.example/z"),
            ]
        );
        // Not inside a word, a link's own text, or code.
        assert!(links("awww.b.example [http://c.example](u) `http://d.example`").len() == 1);
    }

    #[test]
    fn a_fence_knows_its_language_and_whether_it_closes() {
        let code = |source: &str| {
            let tree = parse(source).unwrap();
            let mut n = &tree.children[0];
            while !matches!(n.kind, Kind::Code { .. }) {
                n = &n.children[0];
            }
            n.clone()
        };
        let closed = |source: &str| matches!(code(source).kind, Kind::Code { closed: true, .. });
        let lang = |source: &str| match code(source).kind {
            Kind::Code { lang, .. } => lang,
            _ => None,
        };
        assert!(closed("~~~\ncode\n~~~\n"));
        assert!(closed("~~~\n~~~"));
        assert!(closed("> ~~~\n> code\n> ~~~\n"));
        assert!(!closed("~~~\ncode\n"));
        assert!(!closed("~~~rs"));
        assert!(!closed("> ~~~\n> code\n>\n"));

        assert_eq!(lang("```rust title=x\nfn\n```\n").as_deref(), Some("rust"));
        assert_eq!(lang("~~~\ncode\n~~~\n"), None);
        assert_eq!(lang("    indented\n"), None);

        let diagram = |source: &str| is_diagram(&code(source));
        assert!(diagram("```mermaid\ngraph LR\n```\n"));
        assert!(diagram("~~~ Mermaid\ngraph LR\n~~~"));
        assert!(diagram("> ```mermaid\n> graph LR\n> ```\n"));
        assert!(!diagram("```mermaid\ngraph LR\n"));
        assert!(!diagram("```mermaidjs\ngraph LR\n```\n"));
        assert!(!diagram("    mermaid\n"));
    }
}

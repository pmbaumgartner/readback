//! Markdown syntax that is opaque to the review grammar. All offsets are UTF-8 bytes.
use crate::SourceRange;
use crate::line::{backtick_run, code_end, line_break};
use crate::marker::Marker;
use crate::mdast::{self, Kind, Node};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SourceStructure {
    pub(crate) literal: Vec<SourceRange>,
    /// Code blocks: literal spans that no review marker can cross.
    pub(crate) code: Vec<SourceRange>,
    /// Whether the parser failed on some of the source, which then counts as prose.
    pub(crate) unparsed: bool,
}

/// The source's structure and its GFM parse.
pub(crate) fn source_structure(markdown: &str) -> (SourceStructure, Node) {
    let mut unparsed = false;
    let mut parsed = |tree: Option<Node>| {
        tree.unwrap_or_else(|| {
            unparsed = true;
            mdast::node(Kind::Root, (0, 0))
        })
    };
    let tree = parsed(mdast::parse(markdown));
    let mut out = SourceStructure::default();
    let mut masked = markdown.to_owned();
    let mut reparsed = None;
    loop {
        let root = reparsed.as_ref().unwrap_or(&tree);
        let mut walk = Walk {
            source: markdown,
            masked: &masked,
            out: &mut out,
        };
        let Err(comment) = walk.flow(root) else {
            break;
        };
        // A comment that opens a block is that block, whatever Markdown its text holds.
        // Where the parse reads on past one, parse again from the top-level block that
        // holds it, with a processing instruction in its place: an HTML block that ends
        // with its line.
        let restart = (root.children.iter().map(|n| n.span.0))
            .rfind(|start| *start <= comment.from)
            .unwrap_or(0);
        out.literal.retain(|r| r.from < restart);
        out.code.retain(|r| r.from < restart);
        let mask = format!("<?{}?>", "x".repeat(comment.to - comment.from - 4));
        masked.replace_range(comment.from..comment.to, &mask);
        reparsed = Some(parsed(mdast::parse_from(&masked, restart)));
    }
    out.unparsed |= unparsed;
    out.literal.sort_by_key(|r| r.from);
    out.code.sort_by_key(|r| r.from);
    (out, tree)
}

/// `end` past one line break, unless a blank line follows it.
fn past_line_break(text: &str, end: usize) -> usize {
    match line_break(&text[end..]) {
        n @ 1.. if line_break(&text[end + n..]) == 0 => end + n,
        _ => end,
    }
}

/// Find the closing `<<}` of a comment starting at `from` (past `{>>`), skipping
/// backslash escapes, inline code spans and raw HTML, which the review grammar reads as
/// literal, so `` {>>`<<}`<<} `` and `{>><b title="<<}">x<<}` agree with `grammar.rs`.
fn find_comment_close(text: &str, from: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = from;
    while i < b.len() {
        match b[i] {
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i += 2,
            b'`' => {
                let run = backtick_run(b, i);
                i = code_end(b, i + run, run).unwrap_or(i + run);
            }
            b'<' if b[i..].starts_with(Marker::Comment.close().as_bytes()) => {
                return Some(i + Marker::CLOSE_WIDTH);
            }
            b'<' => i = html_end(b, i).unwrap_or(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The end of the raw HTML that starts at `at`, as CommonMark reads it inline: a tag,
/// comment, processing instruction, declaration or CDATA section.
fn html_end(b: &[u8], at: usize) -> Option<usize> {
    let rest = &b[at..];
    let past = |from: usize, close: &[u8]| {
        rest[from..]
            .windows(close.len())
            .position(|w| w == close)
            .map(|i| at + from + i + close.len())
    };
    if let Some(comment) = rest.strip_prefix(b"<!--") {
        return match comment {
            [b'>', ..] => Some(at + 5),
            [b'-', b'>', ..] => Some(at + 6),
            _ => past(4, b"-->"),
        };
    }
    if rest.starts_with(b"<?") {
        return past(2, b"?>");
    }
    if rest.starts_with(b"<![CDATA[") {
        return past(9, b"]]>");
    }
    if rest.starts_with(b"<!") {
        return rest
            .get(2)
            .filter(|c| c.is_ascii_alphabetic())
            .and(past(2, b">"));
    }
    let blanks = |i: usize| {
        rest[i..]
            .iter()
            .take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
            .count()
    };
    let name = |i: usize, first: fn(&u8) -> bool, more: fn(&u8) -> bool| {
        let len = rest
            .get(i)
            .filter(|c| first(c))
            .map(|_| 1 + rest[i + 1..].iter().take_while(|c| more(c)).count())?;
        Some(i + len)
    };
    let closing = rest.get(1) == Some(&b'/');
    let tag = |c: &u8| c.is_ascii_alphanumeric() || *c == b'-';
    let mut i = name(1 + usize::from(closing), u8::is_ascii_alphabetic, tag)?;
    if !closing {
        let attribute = |c: &u8| c.is_ascii_alphabetic() || matches!(c, b'_' | b':');
        let more = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'-');
        while blanks(i) > 0
            && let Some(end) = name(i + blanks(i), attribute, more)
        {
            i = end;
            let value = i + blanks(i);
            if rest.get(value) != Some(&b'=') {
                continue;
            }
            let value = value + 1 + blanks(value + 1);
            i = match rest.get(value)? {
                q @ (b'"' | b'\'') => {
                    value + 1 + rest[value + 1..].iter().position(|c| c == q)? + 1
                }
                _ => {
                    let len = rest[value..]
                        .iter()
                        .take_while(|c| !c.is_ascii_whitespace() && !b"\"'=<>`".contains(c))
                        .count();
                    (len > 0).then_some(value + len)?
                }
            };
        }
    }
    i += blanks(i);
    if !closing && rest.get(i) == Some(&b'/') {
        i += 1;
    }
    (rest.get(i) == Some(&b'>')).then_some(at + i + 1)
}

// This is deliberately a block-boundary extension, not a global marker scan.
// In particular it must not interrupt a paragraph or a multiline code span.
fn comment_end(text: &str) -> Option<usize> {
    if !text.starts_with(Marker::Comment.open()) {
        return None;
    }
    let mut end = 0;
    loop {
        end = find_comment_close(text, end + Marker::OPEN_WIDTH)?;
        if !text[end..].starts_with(Marker::Comment.open()) {
            break;
        }
    }
    (end == text.len() || matches!(text.as_bytes()[end], b'\r' | b'\n')).then_some(end)
}

/// Records the structure of a parse of `masked`: `source` with a processing instruction
/// in place of each comment a parse read on past.
struct Walk<'a> {
    source: &'a str,
    masked: &'a str,
    out: &'a mut SourceStructure,
}

impl Walk<'_> {
    /// Record a container's blocks, or return the first comment that opens a block and
    /// leaves the parse after it speculative.
    fn flow(&mut self, parent: &Node) -> Result<(), SourceRange> {
        let source = self.source;
        let (from, to) = parent.span;
        // Where the text no block has covered starts: past a footnote's label, which reads
        // like a definition's.
        let mut gap = from
            + match parent.kind {
                Kind::FootnoteDefinition { .. } => source[from..to].find("]:").map_or(0, |i| i + 2),
                _ => 0,
            };
        for (i, node) in parent.children.iter().enumerate() {
            let start = node.span.0;
            if start < gap {
                continue;
            }
            self.definitions(gap, start);
            // Indented code that starts like a comment is code.
            let comment = (source.get(start..to))
                .filter(|_| !matches!(node.kind, Kind::Code { .. }))
                .and_then(comment_end);
            if let Some(end) = comment.map(|n| start + n) {
                // The extension runs before ordinary block tokenizers; its payload is
                // lexed inline, so blank lines and fences cannot swallow prose.
                gap = past_line_break(source, end);
                // The nodes the comment holds are speculative. Where none runs on past it
                // and it holds no link reference definition, the parse after it stands.
                let stands = self.masked.as_bytes().get(start) != Some(&b'{')
                    || !source[start..end].contains("]:")
                        && (parent.children[i..].iter())
                            .take_while(|n| n.span.0 < gap)
                            .all(|n| n.span.1 <= gap);
                if !stands {
                    return Err(SourceRange {
                        from: start,
                        to: end,
                    });
                }
                self.comment(start, gap);
                continue;
            }
            gap = node.span.1;
            match node.kind {
                Kind::List { .. } => node.children.iter().try_for_each(|i| self.flow(i))?,
                Kind::Blockquote | Kind::Alert { .. } | Kind::FootnoteDefinition { .. } => {
                    self.flow(node)?;
                }
                _ => Inline {
                    source,
                    base: 0,
                    out: self.out,
                }
                .node(node, false, false),
            }
        }
        self.definitions(gap, to);
        Ok(())
    }

    /// Record the link reference definitions between two blocks, which the parse reads
    /// and leaves out: the text from a bracket on, where a label ends in it.
    fn definitions(&mut self, from: usize, to: usize) {
        let gap = self.source.get(from..to).unwrap_or("");
        if let (true, Some(start)) = (gap.contains("]:"), gap.find('[')) {
            self.out.literal.push(SourceRange {
                from: from + start,
                to,
            });
        }
    }

    /// Record the literal text in a comment that opens a block. Blank lines must not
    /// split its inline code spans: its line breaks read as spaces, byte for byte.
    fn comment(&mut self, from: usize, to: usize) {
        let text = self.source[from..to].replace(['\r', '\n'], " ");
        let Some(tree) = mdast::parse(&text) else {
            self.out.unparsed = true;
            return;
        };
        Inline {
            source: &text,
            base: from,
            out: self.out,
        }
        .node(&tree, false, false);
    }
}

/// Records what is literal in a parse of `source`, text that starts at `base`.
struct Inline<'a> {
    source: &'a str,
    base: usize,
    out: &'a mut SourceStructure,
}

impl Inline<'_> {
    fn literal(&mut self, (from, to): (usize, usize)) -> SourceRange {
        let range = SourceRange {
            from: self.base + from,
            to: self.base + to,
        };
        self.out.literal.push(range);
        range
    }

    /// Record the literal text in a node: `label` in a link's text, `table` in a table.
    fn node(&mut self, node: &Node, label: bool, table: bool) {
        let (start, end) = node.span;
        match node.kind {
            Kind::Code { .. } => {
                let range = self.literal(node.span);
                self.out.code.push(range);
            }
            Kind::InlineCode { .. }
            | Kind::Html { .. }
            | Kind::Image { .. }
            | Kind::Frontmatter => {
                self.literal(node.span);
            }
            // A link's text is reviewable between its opening bracket and the rest of it.
            // An autolink is literal; a bare URL is text, and review markup in it is live.
            Kind::Link { .. } => match (self.source.as_bytes().get(start), node.children.last()) {
                (Some(b'['), Some(last)) => {
                    self.literal((start, start + 1));
                    self.literal((last.span.1, end));
                }
                (Some(b'[' | b'<'), _) => {
                    self.literal(node.span);
                    return;
                }
                _ => {}
            },
            Kind::Text { .. } => {
                for (from, to) in mdast::escapes(node, self.source) {
                    // Escaped label brackets and table pipes are unescaped before
                    // inline review markup is read, so they leave it live.
                    let escaped = self.source.as_bytes()[from + 1];
                    if !(label && matches!(escaped, b'[' | b']') || table && escaped == b'|') {
                        self.literal((from, to));
                    }
                }
            }
            _ => {}
        }
        for child in &node.children {
            self.node(
                child,
                label || matches!(node.kind, Kind::Link { .. }),
                table || matches!(node.kind, Kind::Table { .. }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_comments_must_end_at_a_block_boundary() {
        let thread = "{>>one<<}{>>two<<}";
        let second_body = thread.find("two").unwrap();
        assert_eq!(find_comment_close(thread, second_body), Some(thread.len()));
        for after in ["", "\nAfter", "\r\nAfter", "\rAfter"] {
            assert_eq!(comment_end(&format!("{thread}{after}")), Some(thread.len()));
        }
        assert_eq!(comment_end(&format!("{thread} more")), None);
        assert_eq!(comment_end("{>>one<<}{>>unfinished"), None);
    }

    #[test]
    fn block_comments_skip_literal_closing_markers() {
        for literal in [
            r#"<a data-x='a' title = "<<}" />"#,
            "<!-- <<} -->",
            "<?p <<} ?>",
            "<![CDATA[ <<} ]]>",
            "<!DOCTYPE <<}>",
            "`<<}`",
            r"\<<}",
        ] {
            let comment = format!("{{>>é {literal} more<<}}");
            let text = format!("{comment}\nAfter");
            assert_eq!(comment_end(&text), Some(comment.len()), "{literal}");
        }
    }
}

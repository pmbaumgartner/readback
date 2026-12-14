//! Where each drawn character of a literal node came from.
use crate::mdast::{Node, value};
use crate::{CleanRange, SourceRange, review::CleanText};

/// Where one drawn character came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharSpan {
    /// These source bytes.
    Source { from: u32, to: u32 },
    /// No source text: list markers, placeholders.
    Generated,
}

impl CharSpan {
    pub const fn source(r: SourceRange) -> Self {
        Self::Source {
            from: r.from as u32,
            to: r.to as u32,
        }
    }

    pub const fn range(self) -> Option<SourceRange> {
        match self {
            Self::Source { from, to } => Some(SourceRange {
                from: from as usize,
                to: to as usize,
            }),
            Self::Generated => None,
        }
    }
}

/// Source range and clean offset per drawn char.
pub struct TextMap {
    pub spans: Vec<CharSpan>,
    /// The clean offset of each char that has one.
    pub clean: Vec<Option<usize>>,
}

/// Where each char of a literal node's value came from, for a node of `clean`'s tree. A
/// char of an exact run has its own bytes; one of any other run has the whole run's.
pub fn map_text(n: &Node, clean: &CleanText) -> TextMap {
    let value = value(n).unwrap_or("");
    let mut map = TextMap {
        spans: Vec::with_capacity(value.len()),
        clean: Vec::with_capacity(value.len()),
    };
    let mut at = 0;
    for piece in &n.pieces {
        let run = value.get(at..at + piece.len).unwrap_or("");
        at += piece.len;
        for (i, c) in run.char_indices() {
            let (from, to) = if piece.exact {
                (piece.span.0 + i, piece.span.0 + i + c.len_utf8())
            } else {
                piece.span
            };
            if from < to {
                let source = clean.source_range(CleanRange { from, to });
                map.spans.push(CharSpan::source(source));
                map.clean.push(Some(from));
            } else {
                map.spans.push(CharSpan::Generated);
                map.clean.push(None);
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mdast::Kind;

    /// The first node of this kind: its value and the source each drawn char maps to.
    fn mapped(source: &str, is: fn(&Kind) -> bool) -> (String, Vec<String>) {
        fn find(n: &Node, is: fn(&Kind) -> bool) -> Option<&Node> {
            if is(&n.kind) {
                return Some(n);
            }
            n.children.iter().find_map(|c| find(c, is))
        }
        let doc = crate::review_document(source);
        let node = find(&doc.mdast, is).unwrap();
        let slices = (map_text(node, &doc.clean).spans.iter())
            .map(|s| {
                let r = s.range().expect("a char with a source");
                source[r.from..r.to].to_owned()
            })
            .collect();
        (value(node).unwrap().to_owned(), slices)
    }

    #[test]
    fn escapes_references_and_review_markup_map_to_their_source() {
        let text = |k: &Kind| matches!(k, Kind::Text { .. });
        let code = |k: &Kind| matches!(k, Kind::Code { .. });
        let (value, slices) = mapped("a\\*b &amp; {++new++} c", text);
        assert_eq!(value, "a*b & new c");
        assert_eq!(slices[1], "\\*");
        assert_eq!(slices[4], "&amp;");
        assert_eq!(slices[6], "n");
        // Any named reference Markdown knows, beside a mark in the same text.
        let (value, slices) = mapped("caf&eacute; {==here==}{>>note<<}", text);
        assert_eq!(value, "café here");
        assert_eq!(slices[3], "&eacute;");
        assert_eq!(slices[5], "h");
        let (_, slices) = mapped("> quoted\r\n> line", text);
        assert_eq!(slices[6], "\r\n");
        assert_eq!(slices.last().unwrap(), "e");
        let (value, slices) = mapped("```js\n  x\u{1f600}\n```\n", code);
        assert_eq!(value, "  x\u{1f600}");
        assert_eq!(slices[3], "\u{1f600}");
        let (_, slices) = mapped("say `` `x` `` now", |k| {
            matches!(k, Kind::InlineCode { .. })
        });
        assert_eq!(slices[0], "`");
        // A list item's indentation is not its code's, tabs included.
        let (value, slices) = mapped("1. a\n\n     ```\n \t   x\n     ```\n", code);
        assert_eq!(value, "  x");
        assert_eq!(slices, [" ", " ", "x"]);
    }
}

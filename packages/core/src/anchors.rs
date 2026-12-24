// Anchor planning and quoted selections in block threads. A block thread's first
// comment may start with an inline code span quoting text in one table cell or fenced
// code body of its block.
use crate::mdast::{Kind, Node};
use crate::quote::quote;
use crate::{CleanRange, EditError, ReviewDocument, SourceRange};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AnchorPlan {
    /// Highlight this range.
    Passage(SourceRange),
    /// Thread after the top-level block holding the selection's end, at `after`, the end
    /// of its text.
    Block { after: usize },
}

/// Byte spans of the table cell texts and fenced code bodies that meet `near`.
fn domains(tree: &Node, near: SourceRange) -> Vec<SourceRange> {
    fn walk(n: &Node, near: SourceRange, out: &mut Vec<SourceRange>) {
        let (start, end) = n.span;
        if !near.intersects(SourceRange {
            from: start,
            to: end,
        }) {
            return;
        }
        // What a node's first and last parts span.
        let within = |parts: &[(usize, usize)]| match (parts.first(), parts.last()) {
            (Some(first), Some(last)) => Some(SourceRange {
                from: first.0,
                to: last.1,
            }),
            _ => None,
        };
        match &n.kind {
            Kind::Code { fenced: true, .. } => {
                let runs: Vec<_> = n.pieces.iter().map(|p| p.span).collect();
                out.extend(within(&runs));
            }
            Kind::Code { .. } => {}
            Kind::Table { .. } => {
                for cell in n.children.iter().flat_map(|row| &row.children) {
                    let parts: Vec<_> = cell.children.iter().map(|c| c.span).collect();
                    out.extend(within(&parts));
                }
            }
            _ => {
                for c in &n.children {
                    walk(c, near, out);
                }
            }
        }
    }
    let mut out = vec![];
    walk(tree, near, &mut out);
    out
}
/// The selected text when it lies within one cell or code body of `block`.
fn selection<'a>(tree: &Node, block: &'a str, r: SourceRange) -> Option<&'a str> {
    if r.from >= r.to || !block.is_char_boundary(r.from) || !block.is_char_boundary(r.to) {
        return None;
    }
    domains(tree, r)
        .into_iter()
        .any(|d| d.contains(r))
        .then(|| &block[r.from..r.to])
}
/// A quote of `r`'s text for a block thread, if `r` lies within one table cell or
/// fenced code body.
pub(crate) fn block_quote(s: &str, tree: &Node, r: SourceRange) -> Option<String> {
    selection(tree, s, r).and_then(quote)
}

impl ReviewDocument {
    /// Recover a block thread's quoted range and remaining comment for display.
    /// The quote must identify one uninterrupted occurrence in a cell or
    /// fenced code body. The thread itself still belongs to the block.
    pub fn quoted_selection(&self, item: usize) -> Option<(SourceRange, &str)> {
        let item = self.items.get(item)?;
        let block = &self.blocks[item.block?];
        if !item.markup.is_standalone() || item.offset < block.to {
            return None;
        }
        let (needle, body) = crate::quote::split_quote(&item.thread.first()?.content)?;
        if needle.trim().is_empty() {
            return None;
        }
        let node = block
            .path
            .iter()
            .try_fold(&self.mdast, |n, &i| n.children.get(i))?;
        let mut found = None;
        for domain in domains(
            node,
            SourceRange {
                from: node.span.0,
                to: node.span.1,
            },
        ) {
            let text = self.clean.text.get(domain.from..domain.to)?;
            let Some(at) = text.find(needle) else {
                continue;
            };
            // Check from both ends to catch overlapping matches too.
            if found.is_some() || text.rfind(needle) != Some(at) {
                return None;
            }
            let from = domain.from + at;
            found = Some(self.clean.source_range(CleanRange {
                from,
                to: from + needle.len(),
            }));
        }
        // Never turn text inside or across existing markup into a second mark.
        let r = found?;
        if self
            .source_markup
            .iter()
            .any(|m| m.offset < r.to && r.from < m.end_offset)
        {
            return None;
        }
        Some((r, body))
    }
}

/// Decide whether a selection anchors inline (`{==...==}{>>...<<}`) or as a block thread
/// after its containing flow block. `tree` is the GFM parse of `s`.
pub(crate) fn plan_review_anchor(
    s: &str,
    tree: &Node,
    r: SourceRange,
) -> Result<AnchorPlan, EditError> {
    if r.from >= r.to || r.to > s.len() {
        return Err(EditError::InvalidRange);
    }
    for p in [r.from, r.to] {
        if !s.is_char_boundary(p)
            || (p > 0
                && s.as_bytes().get(p - 1) == Some(&b'\r')
                && s.as_bytes().get(p) == Some(&b'\n'))
        {
            return Err(EditError::SplitBoundary);
        }
    }
    if r.from < crate::mdast::body_start(tree) {
        return Err(EditError::InFrontmatter);
    }
    /// Emphasis, strong or strikethrough: its delimiters around its content.
    struct Shell {
        outer: SourceRange,
        content: SourceRange,
    }
    struct AnchorTraversal<'a> {
        source: &'a str,
        selection: SourceRange,
        prose: Vec<SourceRange>,
        atoms: Vec<SourceRange>,
        blocked: Vec<SourceRange>,
        shells: Vec<Shell>,
    }
    fn visit(n: &Node, state: &mut AnchorTraversal<'_>) -> Result<(), EditError> {
        let s = state.source;
        let span = SourceRange {
            from: n.span.0,
            to: n.span.1,
        };
        if !span.intersects(state.selection) {
            return Ok(());
        }
        match n.kind {
            Kind::Html { block: false, .. } => {
                state.atoms.push(span);
                return Ok(());
            }
            // Block feedback must land outside a closed fence.
            _ if crate::mdast::takes_block_thread(n) => {
                if let Kind::Code { closed: false, .. } = n.kind {
                    return Err(EditError::UnclosedFence);
                }
                state.blocked.push(span);
                return Ok(());
            }
            Kind::InlineCode { .. } => {
                state.atoms.push(span);
                return Ok(());
            }
            Kind::Text { .. } => {
                state.prose.push(span);
                for (from, to) in crate::mdast::escapes(n, s) {
                    state.atoms.push(SourceRange { from, to });
                }
            }
            Kind::Emphasis | Kind::Strong | Kind::Delete => {
                if let (Some(first), Some(last)) = (n.children.first(), n.children.last()) {
                    state.shells.push(Shell {
                        outer: span,
                        content: SourceRange {
                            from: first.span.0,
                            to: last.span.1,
                        },
                    });
                }
            }
            _ => {}
        }
        for c in &n.children {
            visit(c, state)?;
        }
        Ok(())
    }
    let mut state = AnchorTraversal {
        source: s,
        selection: r,
        prose: vec![],
        atoms: vec![],
        blocked: vec![],
        shells: vec![],
    };
    for n in &tree.children {
        visit(n, &mut state)?;
    }
    let AnchorTraversal {
        prose,
        atoms,
        blocked,
        shells,
        ..
    } = state;
    let Some(block) = tree
        .children
        .iter()
        .map(|n| SourceRange {
            from: n.span.0,
            to: n.span.1,
        })
        .rfind(|b| b.intersects(r))
    else {
        return Err(EditError::NoContent);
    };
    let mut sel = r;
    for a in &atoms {
        if sel.from > a.from && sel.from < a.to {
            sel.from = a.from;
        }
        if sel.to > a.from && sel.to < a.to {
            sel.to = a.to;
        }
    }
    // An anchor delimiter never sits next to an emphasis delimiter or inside a
    // delimiter run: such boundaries move outward over the invisible delimiters.
    // Boundaries within a shell's content stay, so the anchor never takes text
    // the reviewer did not select. Selecting exactly a shell's content anchors
    // the whole shell.
    loop {
        let previous = sel;
        for &Shell { outer, content } in &shells {
            if sel == content {
                sel = outer;
            } else if sel.intersects(outer) && !content.contains(sel) && !sel.contains(outer) {
                if sel.from > outer.from && sel.from <= content.from {
                    sel.from = outer.from;
                } else if sel.from >= content.to && sel.from < outer.to {
                    sel.from = outer.to;
                }
                if sel.to < outer.to && sel.to >= content.to {
                    sel.to = outer.to;
                } else if sel.to > outer.from && sel.to <= content.from {
                    sel.to = outer.from;
                }
                if sel.from >= sel.to {
                    // The selection held only delimiters.
                    sel = outer;
                }
            }
        }
        if sel == previous {
            break;
        }
    }
    let bytes = s.as_bytes();
    let starts = prose.iter().any(|p| {
        sel.from >= p.from && sel.from < p.to && !matches!(bytes[sel.from], b'\r' | b'\n')
    }) || atoms.iter().any(|a| a.from == sel.from)
        || shells.iter().any(|sh| sh.outer.from == sel.from);
    let ends = prose
        .iter()
        .any(|p| sel.to > p.from && sel.to <= p.to && !matches!(bytes[sel.to - 1], b'\r' | b'\n'))
        || atoms.iter().any(|a| a.to == sel.to)
        || shells.iter().any(|sh| sh.outer.to == sel.to);
    if blocked.is_empty() && starts && ends {
        return Ok(AnchorPlan::Passage(sel));
    }
    let after = block.from
        + s[block.from..block.to]
            .trim_end_matches([' ', '\t', '\r', '\n'])
            .len();
    Ok(AnchorPlan::Block { after })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edits::add_comment;
    fn add(s: &str, exact: &str) -> String {
        let a = s.find(exact).unwrap();
        add_comment(
            s,
            SourceRange {
                from: a,
                to: a + exact.len(),
            },
            "Please fix.",
        )
        .unwrap()
        .markdown()
        .to_owned()
    }
    #[test]
    fn code_and_cell_selections_are_quoted() {
        for (s, exact) in [
            ("```js\nif (ready) {\n  run();\n}\n```", "run()"),
            ("| A | B |\n| - | - |\n| total_cost | 42 |", "total_cost"),
            ("| A | B |\n| - | - |\n| foo\\| | \\|bar |", "\\|bar"),
            // Text that appears twice in the block is still quoted.
            ("| A | B |\n| - | - |\n| same | same |", "same"),
        ] {
            let next = add(s, exact);
            assert!(next.starts_with(s));
            assert!(next.ends_with(&format!("{{>>`{exact}`: Please fix.<<}}")));
        }
    }
    #[test]
    fn quotes_of_review_markers_and_backticks_stay_inert() {
        let s = "```\r\n😀 {++i;++} `a` `` b\r\nnext ``\r\n```";
        let exact = &s[s.find("😀").unwrap()..s.rfind("\r\n```").unwrap()];
        let next = add(s, exact);
        assert!(next.contains("{>>``` 😀 {++i;++}"));
        let s = "```\nx <<} y\n```";
        assert!(add(s, "<<}").ends_with("\n\n{>>Please fix.<<}"));
    }
    #[test]
    fn saved_quotes_locate_only_the_original_block_in_source_bytes() {
        for (s, exact) in [
            (
                "{>>intro<<}\n\n> | A | B |\n> | - | - |\n> | 名\\|字 | 42 |\n\n名\\|字",
                "名\\|字",
            ),
            ("```\r\n😀 {++i;++} `a`\r\nnext ``\r\n```", "`a`\r\nnext ``"),
        ] {
            let edited = add(s, exact);
            let doc = crate::review_document(&edited);
            let (r, body) = doc.quoted_selection(doc.items.len() - 1).unwrap();
            assert_eq!(body, "Please fix.");
            assert_eq!(r.from, s.find(exact).unwrap());
            assert_eq!(&edited[r.from..r.to], exact);
            assert!(doc.clean.marks.is_empty());
        }
    }
    #[test]
    fn ambiguous_stale_and_inline_quotes_do_not_claim_a_passage() {
        for (row, content) in [
            ("one | one", "`one`: ambiguous"),
            ("aaa | two", "`aa`: overlapping"),
            ("one | two", "`gone`: stale"),
            ("one | two", "`one` is code"),
            ("one | two", "`one | two`: across cells"),
            ("{==one==} | two", "`one`: marked"),
            ("one | two", "` `: blank"),
        ] {
            let s = format!("| A | B |\n| - | - |\n| {row} |\n\n{{>>{content}<<}}");
            let doc = crate::review_document(&s);
            assert_eq!(doc.quoted_selection(0), None, "{s}");
        }
    }
    #[test]
    fn block_html_in_a_footnote_takes_a_block_thread() {
        let s = "Text[^1]\n\n[^1]: Note.\n\n    <div>\n    block\n    </div>\n";
        let next = add(s, "block");
        assert!(!next.contains("{=="), "{next}");
        assert!(next.ends_with("</div>\n\n{>>Please fix.<<}\n"), "{next}");
    }
}

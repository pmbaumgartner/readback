//! The sections and blocks Review navigates.
use crate::{
    SourceRange,
    mdast::{Kind, Node, takes_block_thread, text},
    review::CleanText,
};
use std::collections::HashMap;
use std::sync::Arc;

/// A section's heading path: the title and occurrence of its heading and of each one
/// above it, empty for the preamble. A reparse keeps it while the headings stay.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SectionKey(Arc<[(String, u64)]>);

impl SectionKey {
    fn preamble() -> Self {
        Self(Arc::new([]))
    }
}

/// A heading and its content, or the preamble before the first heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSection {
    pub key: SectionKey,
    pub title: String,
    /// Heading depth, or 0 for the preamble.
    pub level: u8,
    /// The anchor a `#fragment` link names the heading by, as GitHub makes it; empty for
    /// the preamble.
    pub slug: String,
    /// Source offset of the heading.
    pub from: usize,
    /// The end of the section and its subsections.
    pub to: usize,
    /// The review items in the section and its subsections.
    pub items: usize,
}

/// What a `ReviewBlock` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading,
    ListItem,
    Blockquote,
    Alert,
    Code,
    Table,
    Image,
    Hr,
    Html,
}
impl BlockKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Heading => "heading",
            Self::ListItem => "list-item",
            Self::Blockquote => "blockquote",
            Self::Alert => "alert",
            Self::Code => "code",
            Self::Table => "table",
            Self::Image => "image",
            Self::Hr => "hr",
            Self::Html => "html",
        }
    }
    fn of(n: &Node) -> Self {
        match n.kind {
            Kind::Heading { .. } => Self::Heading,
            Kind::ListItem { .. } => Self::ListItem,
            Kind::Blockquote => Self::Blockquote,
            Kind::Alert { .. } => Self::Alert,
            Kind::Code { .. } => Self::Code,
            Kind::Table { .. } => Self::Table,
            Kind::Image { .. } => Self::Image,
            Kind::ThematicBreak => Self::Hr,
            Kind::Html { .. } => Self::Html,
            _ => Self::Paragraph,
        }
    }
}
/// The block kind's name, as feedback text and CLI JSON give it.
impl std::fmt::Display for BlockKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A navigation and layout unit in the clean text's tree: a top-level paragraph,
/// heading, individual list item or atomic block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewBlock {
    pub kind: BlockKind,
    /// The key of the section whose own content holds the block.
    pub section_key: SectionKey,
    /// Source range.
    pub from: usize,
    pub to: usize,
    /// The source range of its prose: a heading's, quote's or list item's content,
    /// without their syntax.
    pub prose: SourceRange,
    /// Whether review markers can go inside it. Code, tables, rules, raw HTML, images and
    /// paragraphs holding images take block threads instead.
    pub holds_markers: bool,
    /// The nearest block holding it.
    pub parent: Option<usize>,
    /// Child indexes from the tree root to the block's node.
    pub path: Vec<usize>,
}

/// A block kept whole: navigation and layout do not step inside it. Inline HTML stays
/// part of its enclosing block rather than becoming a standalone block.
fn atomic(n: &Node) -> bool {
    matches!(n.kind, Kind::Blockquote | Kind::Alert { .. }) || takes_block_thread(n)
}
/// The clean-text span of a block's prose: inside headings, quotes and lists, from its
/// first content to its last.
fn prose(n: &Node) -> (usize, usize) {
    let inner = matches!(
        n.kind,
        Kind::Heading { .. }
            | Kind::Blockquote
            | Kind::Alert { .. }
            | Kind::List { .. }
            | Kind::ListItem { .. }
    );
    match &n.children[..] {
        [child] if inner => prose(child),
        [first, .., last] if inner => (prose(first).0, prose(last).1),
        _ => n.span,
    }
}
#[derive(Default)]
struct Units<'a> {
    path: Vec<usize>,
    headings: Vec<(&'a Node, u8)>,
    tables: Vec<&'a Node>,
    /// Each block's node, path and parent block.
    blocks: Vec<(&'a Node, Vec<usize>, Option<usize>)>,
}
#[derive(Clone, Copy)]
struct WalkCtx {
    in_item: bool,
    index_blocks: bool,
    parent: Option<usize>,
}

impl<'a> Units<'a> {
    fn walk(&mut self, n: &'a Node, mut ctx: WalkCtx) {
        if matches!(n.kind, Kind::Table { .. }) {
            self.tables.push(n);
        }
        let item = matches!(n.kind, Kind::ListItem { .. });
        let is_atomic = atomic(n);
        let heading = if let Kind::Heading { depth } = n.kind
            && ctx.index_blocks
        {
            self.headings.push((n, depth));
            true
        } else {
            false
        };
        if ctx.index_blocks
            && (item || is_atomic || heading || (n.kind == Kind::Paragraph && !ctx.in_item))
        {
            self.blocks.push((n, self.path.clone(), ctx.parent));
            ctx.parent = Some(self.blocks.len() - 1);
        }
        let next = WalkCtx {
            in_item: item || ctx.in_item,
            index_blocks: ctx.index_blocks && !is_atomic,
            parent: ctx.parent,
        };
        for (i, c) in n.children.iter().enumerate() {
            self.path.push(i);
            self.walk(c, next);
            self.path.pop();
        }
    }
}

/// A heading's text as GitHub makes it an anchor: lowercased, without punctuation or
/// symbols, and each space a hyphen.
fn slugify(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// A slug no earlier heading took: a repeated one gets `-1`, `-2` and so on.
fn unique_slug(taken: &mut HashMap<String, usize>, base: String) -> String {
    let mut slug = base.clone();
    let mut n = taken.get(&base).copied().unwrap_or(0);
    while taken.contains_key(&slug) {
        n += 1;
        slug = format!("{base}-{n}");
    }
    if slug != base {
        taken.insert(base, n);
    }
    taken.insert(slug.clone(), 0);
    slug
}

/// The innermost block holding a source position, ends included, or else the block that
/// ends last before it (the innermost of those that end together).
pub(crate) fn block_at(blocks: &[ReviewBlock], position: usize) -> Option<usize> {
    // Blocks nest or follow one another, so the candidates are the last block to start
    // at or before the position and the blocks holding it.
    let last = blocks
        .partition_point(|b| b.from <= position)
        .checked_sub(1)?;
    let mut best = last;
    let mut at = Some(last);
    while let Some(i) = at {
        if position <= blocks[i].to {
            return Some(i);
        }
        if blocks[i].to > blocks[best].to {
            best = i;
        }
        at = blocks[i].parent;
    }
    Some(best)
}

/// The sections and blocks of a document's clean text, given the tree of its clean text
/// and where each review item starts in the source.
pub(crate) fn document_index(
    s: &CleanText,
    tree: &Node,
    item_starts: &[usize],
) -> (Vec<ReviewSection>, Vec<ReviewBlock>, Vec<SourceRange>) {
    // `to_source` ends with the source end.
    let end = s.to_source.last().copied().unwrap_or_default();
    let mut units = Units::default();
    for (i, n) in tree.children.iter().enumerate() {
        units.path.push(i);
        units.walk(
            n,
            WalkCtx {
                in_item: false,
                index_blocks: true,
                parent: None,
            },
        );
        units.path.pop();
    }
    let start = |n: &Node| {
        let (a, b) = n.span;
        s.source_range(crate::CleanRange { from: a, to: b }).from
    };

    let new_section = |key: SectionKey, title: String, level: u8, from: usize| ReviewSection {
        key,
        title,
        level,
        slug: String::new(),
        from,
        to: end,
        items: 0,
    };
    let first_heading = units.headings.first().map_or(usize::MAX, |(n, _)| start(n));
    let mut sections = vec![];
    if units.blocks.iter().any(|(n, ..)| start(n) < first_heading) {
        sections.push(new_section(SectionKey::preamble(), "Preamble".into(), 0, 0));
    }
    let mut ancestors: Vec<(String, u8, u64)> = vec![];
    let mut occurrences = HashMap::new();
    let mut slugs = HashMap::new();
    for &(n, level) in &units.headings {
        while ancestors.last().is_some_and(|a| a.1 >= level) {
            ancestors.pop();
        }
        let t = text(n);
        let path: Vec<_> = ancestors.iter().map(|a| (a.0.clone(), a.2)).collect();
        let count = occurrences.entry((path, t.clone())).or_insert(0u64);
        *count += 1;
        ancestors.push((t.clone(), level, *count));
        let key = SectionKey(ancestors.iter().map(|a| (a.0.clone(), a.2)).collect());
        let slug = unique_slug(&mut slugs, slugify(&t));
        sections.push(ReviewSection {
            slug,
            ..new_section(key, t, level, start(n))
        });
    }
    let mut starts = item_starts.to_vec();
    starts.sort_unstable();
    for i in 0..sections.len() {
        let level = sections[i].level;
        let to = sections[i + 1..]
            .iter()
            .find(|next| level == 0 || next.level <= level)
            .map_or(end, |next| next.from);
        let section = &mut sections[i];
        section.to = to;
        section.items =
            starts.partition_point(|&f| f < to) - starts.partition_point(|&f| f < section.from);
    }

    let mut current = 0;
    let blocks = units
        .blocks
        .into_iter()
        .map(|(n, path, parent)| {
            let (a, b) = n.span;
            let SourceRange { from, to } = s.source_range(crate::CleanRange { from: a, to: b });
            while sections
                .get(current + 1)
                .is_some_and(|next| next.from <= from)
            {
                current += 1;
            }
            let (a, b) = prose(n);
            ReviewBlock {
                kind: BlockKind::of(n),
                section_key: sections
                    .get(current)
                    .map_or_else(SectionKey::preamble, |s| s.key.clone()),
                from,
                to,
                prose: s.source_range(crate::CleanRange { from: a, to: b }),
                holds_markers: holds_markers(n),
                parent,
                path,
            }
        })
        .collect();
    let tables = units
        .tables
        .into_iter()
        .map(|n| {
            s.source_range(crate::CleanRange {
                from: n.span.0,
                to: n.span.1,
            })
        })
        .collect();
    (sections, blocks, tables)
}

/// A block can hold passage markers only when every descendant can too (matching
/// `plan_review_anchor`, where inline HTML is an atom rather than a block thread).
fn holds_markers(n: &Node) -> bool {
    !takes_block_thread(n) && n.children.iter().all(holds_markers)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn review_sections(source: &str) -> Vec<ReviewSection> {
        crate::review::review_document(source).sections
    }
    #[test]
    fn heading_paths_duplicates_and_extents() {
        let source = "Intro\n\n# **A**\n\nParent\n\n## B\n\nChild\n\n## B\n\nAgain\n\n# A";
        let a = review_sections(source);
        // The preamble, a heading, its child and each duplicate get keys of their own.
        for (i, s) in a.iter().enumerate() {
            assert!(a[i + 1..].iter().all(|t| t.key != s.key), "{}", s.title);
        }
        // The same heading paths keep their keys when the text around them changes.
        let b = review_sections(&source.replace("Parent", "Changed"));
        assert!(a.iter().zip(&b).all(|(a, b)| a.key == b.key));
        let at = |heading| source.find(heading).unwrap();
        assert_eq!((a[0].from, a[0].to), (0, at("# **A")));
        assert_eq!(a[1].to, source.rfind("# A").unwrap());
        assert_eq!(a[4].to, source.len());
    }
    #[test]
    fn heading_slugs_are_githubs() {
        let a = review_sections(
            "# Design Notes\n\n## What's next?\n\n## Design Notes\n\n## Design Notes!\n\n## Design Notes-1\n\n### `code` & Café_2",
        );
        assert_eq!(
            a.iter().map(|s| s.slug.as_str()).collect::<Vec<_>>(),
            [
                "design-notes",
                "whats-next",
                "design-notes-1",
                "design-notes-2",
                "design-notes-1-1",
                "code--café_2"
            ]
        );
    }
    #[test]
    fn references_titles_and_nested_heading_boundaries() {
        let a = review_sections("# [Visible](/one) and *emphasis*");
        let b = review_sections("# [Visible](/two) and *emphasis*");
        assert_eq!(
            (a[0].title.as_str(), &a[0].key),
            ("Visible and emphasis", &b[0].key)
        );
        let a = review_sections("- before\n\n  # Nested\n\n  text\n\n> # Not a section");
        assert_eq!(
            a.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
            vec!["Preamble", "Nested"]
        );
    }
    #[test]
    fn source_only_markup_is_not_a_block_or_preamble() {
        for prefix in [
            "\n\n",
            "{>>document thread<<}\n\n",
            "---\ntitle: source only\n---\n\n",
            "[ref]: /target\n\n",
        ] {
            let d = crate::review::review_document(&format!("{prefix}# Heading\n\nbody"));
            let starts: Vec<_> = d.blocks.iter().map(|b| b.from).collect();
            let heading = prefix.len();
            assert_eq!(starts, [heading, heading + "# Heading\n\n".len()]);
            assert_eq!(d.sections.len(), 1);
        }
        for source in [
            "",
            "\n  \n",
            "{>>thread<<}",
            "---\ntitle: only\n---",
            "[ref]: /target",
        ] {
            let d = crate::review::review_document(source);
            assert!(d.blocks.is_empty() && d.sections.is_empty());
        }
    }
    #[test]
    fn blocks_carry_positions_and_tree_paths() {
        let source = "😀 intro\n\n# A\n\n- [ ] first [link](/u)\n  - nested\n\n> quote\n>\n> text\n\n![i](/j) after\n";
        let d = crate::review::review_document(source);
        let at = |text| source.find(text).unwrap();
        let starts: Vec<_> = d.blocks.iter().map(|b| b.from).collect();
        assert_eq!(
            starts,
            [
                0,
                at("# A"),
                at("- [ ]"),
                at("- nested"),
                at("> quote"),
                // A paragraph that starts with an image is its own block.
                at("![i]"),
                at("![i]"),
            ]
        );
        assert_eq!(d.blocks[0].section_key, d.sections[0].key);
        assert_eq!(d.blocks[2].section_key, d.sections[1].key);
        for b in &d.blocks {
            let node = b.path.iter().fold(&d.mdast, |n, &i| &n.children[i]);
            assert_eq!(
                d.clean
                    .source_range(crate::CleanRange {
                        from: node.span.0,
                        to: node.span.1
                    })
                    .from,
                b.from
            );
        }
        let parents: Vec<_> = d.blocks.iter().map(|b| b.parent).collect();
        assert_eq!(parents, [None, None, None, Some(2), None, None, Some(5)]);
        // Prose leaves out heading, list and quote syntax.
        let prose: Vec<_> = d.blocks[1..5].iter().map(|b| b.prose.from).collect();
        assert_eq!(prose, [at("A\n"), at("first"), at("nested"), at("quote")]);
        assert_eq!(
            &source[d.blocks[4].prose.from..d.blocks[4].prose.to],
            "quote\n>\n> text"
        );
        let holds: Vec<_> = d.blocks.iter().map(|b| (b.kind, b.holds_markers)).collect();
        use BlockKind::*;
        assert_eq!(
            holds,
            [
                (Paragraph, true),
                (Heading, true),
                (ListItem, true),
                (ListItem, true),
                (Blockquote, true),
                (Paragraph, false),
                (Image, false)
            ]
        );
    }
    #[test]
    fn nested_images_and_tables_cannot_hold_markers() {
        for source in [
            "**![alt](image.png)**",
            "> | a | b |\n> | - | - |\n> | x | y |",
            "- **![alt](image.png)**",
            "<div>block html</div>",
        ] {
            let d = crate::review::review_document(source);
            assert!(!d.blocks.is_empty());
            assert!(
                d.blocks.iter().all(|block| !block.holds_markers),
                "{source}"
            );
        }
        // Inline HTML is an atom in `plan_review_anchor`, so its block still holds markers.
        let inline_html = crate::review::review_document("# Hello <em>world</em>");
        assert!(inline_html.blocks.iter().all(|block| block.holds_markers));
    }
    #[test]
    fn sections_count_the_items_they_hold() {
        let d = crate::review::review_document(
            "Intro {++a++}\n\n# A\n\n{==x==}{>>c<<}\n\n## B\n\n{>>d<<}\n\n# C\n",
        );
        let counts: Vec<_> = d.sections.iter().map(|s| s.items).collect();
        assert_eq!(counts, [1, 2, 1, 0]);
    }
}

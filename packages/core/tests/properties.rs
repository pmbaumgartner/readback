//! Properties of the review format on generated documents.
// Tests fail by panicking; clippy.toml allows it only inside #[test].
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use proptest::prelude::*;
use readback_core::{
    CleanRange, Markup, Projection, ReviewDocument, SourceRange, SuggestionDecision, add_comment,
    decide_suggestion, delete_comment, edit_comment, feedback_message, mdast, project_markdown,
    reply_to_thread, review_document, source_map::map_text,
};
use std::path::Path;

/// Review delimiters, the Markdown around them, and text beyond ASCII.
const TOKENS: &[&str] = &[
    "{>>", "<<}", "{==", "==}", "{++", "++}", "{--", "--}", "{~~", "~>", "~~}", "{", "}", "`",
    "```\n", "\n", "\r\n", "\r", "\n\n", "> ", "- ", "1. ", "# ", "|", "-|-", "---\n", "\\", "[",
    "](", "![", "<!--", "-->", "<div>", "*", "_", "@agent: ", "Q: ", "?", "é", "❓", "\t", " ",
    "word",
];

/// Text the review format treats specially, in any order.
fn markupish() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        4 => prop::sample::select(TOKENS).prop_map(str::to_owned),
        1 => "\\PC{1,3}",
    ];
    prop::collection::vec(piece, 0..40).prop_map(|p| p.concat())
}

/// Prose words, inline Markdown among them.
const WORDS: &[&str] = &[
    "alpha",
    "beta",
    "gamma.",
    "**bold**",
    "*slant*",
    "`code`",
    "snake_case",
    "[link](x)",
    "é",
    "😀",
];

fn words() -> impl Strategy<Value = String> + Clone {
    prop::collection::vec(prop::sample::select(WORDS), 1..6).prop_map(|w| w.join(" "))
}

/// A valid document of common blocks, with LF or CRLF lines.
fn document(line: impl Strategy<Value = String> + Clone) -> impl Strategy<Value = String> {
    let block = prop_oneof![
        line.clone(),
        line.clone().prop_map(|w| format!("# {w}")),
        line.clone().prop_map(|w| format!("- {w}\n- {w}")),
        line.clone().prop_map(|w| format!("> {w}")),
        words().prop_map(|w| format!("```\n{w}\n```")),
        (line.clone(), line).prop_map(|(a, b)| format!("| {a} |\n| - |\n| {b} |")),
    ];
    (prop::collection::vec(block, 1..5), any::<bool>()).prop_map(|(blocks, crlf)| {
        let s = blocks.join("\n\n") + "\n";
        if crlf { s.replace('\n', "\r\n") } else { s }
    })
}

/// A comment a reviewer could write.
fn comment() -> impl Strategy<Value = String> {
    "[a-zA-Zé?][a-zA-Zé?. \n]{0,16}"
}

/// A range of `s` on character boundaries, from two picks.
fn range(s: &str, a: prop::sample::Index, b: prop::sample::Index) -> SourceRange {
    let at = |i: prop::sample::Index| {
        let mut at = i.index(s.len() + 1);
        while !s.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let (from, to) = (at(a), at(b));
    SourceRange {
        from: from.min(to),
        to: from.max(to),
    }
}

/// Whether `content` ends with the comment `text` as written, lines aside.
fn says(content: &str, text: &str) -> bool {
    content.replace("\r\n", "\n").ends_with(text.trim())
}

/// Every range the document reports lies within `s`, on character boundaries.
fn assert_in_bounds(doc: &ReviewDocument, s: &str) {
    let range = |what: &str, from: usize, to: usize| {
        assert!(
            from <= to && to <= s.len() && s.is_char_boundary(from) && s.is_char_boundary(to),
            "{what} {from}..{to} is outside the {} bytes of {s:?}",
            s.len()
        );
    };
    for item in &doc.items {
        range("an item's marker", item.offset, item.marker_end_offset);
        range("an item's thread", item.marker_end_offset, item.end_offset);
        for c in &item.thread {
            range("a comment", c.offset, c.end_offset);
            assert!(item.offset <= c.offset && c.end_offset <= item.end_offset);
        }
    }
    for block in &doc.blocks {
        range("a block", block.from, block.to);
        range("a block's prose", block.prose.from, block.prose.to);
    }
    for section in &doc.sections {
        range("a section", section.from, section.to);
    }
    for literal in &doc.literals {
        range("a literal", literal.from, literal.to);
    }
    for (part, _) in &doc.markup_parts {
        range("a markup part", part.start, part.end);
    }
    // Review lays out one span per drawn char of a literal node.
    let mut nodes = vec![&doc.mdast];
    while let Some(n) = nodes.pop() {
        nodes.extend(&n.children);
        let Some(value) = mdast::value(n) else {
            continue;
        };
        let map = map_text(n, &doc.clean);
        assert_eq!(
            map.spans.len(),
            value.chars().count(),
            "the spans of {value:?}"
        );
        assert_eq!(map.clean.len(), map.spans.len());
        for (span, at) in map.spans.iter().zip(&map.clean) {
            if let Some(span) = span.range() {
                range("a drawn char's source", span.from, span.to);
                let at = at.expect("source-backed character");
                assert!(doc.clean.text.is_char_boundary(at));
                assert_eq!(doc.clean.to_source[at], span.from);
            } else {
                assert_eq!(*at, None);
            }
        }
    }
    let all = doc.clean.source_range(CleanRange {
        from: 0,
        to: doc.clean.text.len(),
    });
    range("the clean text's source", all.from, all.to);
}

proptest! {
    /// The app and the CLI slice the source by these ranges, so one off a boundary panics.
    #[test]
    fn any_text_parses_within_its_bounds(s in markupish()) {
        let doc = review_document(&s);
        assert_in_bounds(&doc, &s);
        project_markdown(&s, Projection::Original);
        project_markdown(&s, Projection::Proposed);
        feedback_message(&doc, Path::new("doc.md"));
    }

    /// Review operations are lossless: undoing each one gives back the source byte for byte.
    #[test]
    fn a_thread_undoes_exactly(
        s in document(words()),
        (a, b) in any::<(prop::sample::Index, prop::sample::Index)>(),
        root in comment(),
        reply in comment(),
        edited in comment(),
    ) {
        let r = range(&s, a, b);
        // Not every range takes a comment (a blank one, one in frontmatter, ...).
        let Ok(added) = add_comment(&s, r, &root) else { return Ok(()) };
        let with_root = added.markdown();
        let doc = review_document(with_root);
        assert_in_bounds(&doc, with_root);
        let thread = doc.items.iter().find(|i| i.thread.len() == 1 && says(&i.thread[0].content, &root))
            .expect("the new thread");

        let replied = reply_to_thread(with_root, thread.id(), &reply).unwrap();
        let doc = review_document(replied.markdown());
        let reply_id = doc.items.iter().find(|i| i.id() == replied.ids()[&thread.id()])
            .and_then(|i| i.comment_ids().nth(1)).expect("the reply");
        let changed = edit_comment(replied.markdown(), reply_id, &edited).unwrap();
        let doc = review_document(changed.markdown());
        prop_assert!(doc.items.iter().flat_map(|i| &i.thread).any(|c| says(&c.content, &edited)));

        prop_assert_eq!(delete_comment(changed.markdown(), reply_id).unwrap().markdown().to_owned(), with_root);
        prop_assert_eq!(delete_comment(with_root, thread.id()).unwrap().markdown().to_owned(), s);
    }

    /// Accepting every suggestion one by one reads as the Proposed projection, and
    /// rejecting every one as the Original.
    #[test]
    fn deciding_every_suggestion_gives_its_projection(s in document(prop::collection::vec(prop_oneof![
        3 => words(),
        1 => Just("{++new++}".to_owned()),
        1 => Just("{--old--}{>>Why?<<}".to_owned()),
        1 => Just("{~~old~>new~~}{>>@agent: Clearer.<<}".to_owned()),
        1 => Just("{==marked==}{>>Note.<<}".to_owned()),
    ], 1..5).prop_map(|p| p.join(" ")))) {
        for (decision, projection) in [
            (SuggestionDecision::Accept, Projection::Proposed),
            (SuggestionDecision::Reject, Projection::Original),
        ] {
            let mut decided = s.clone();
            while let Some(id) = review_document(&decided).items.iter()
                .find(|i| matches!(i.markup, Markup::Suggestion { .. })).map(|i| i.id())
            {
                decided = decide_suggestion(&decided, id, decision).unwrap().markdown().to_owned();
            }
            prop_assert_eq!(project_markdown(&decided, projection), project_markdown(&s, projection));
        }
    }
}

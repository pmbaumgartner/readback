//! A display-only comparison. Decisions always use the complete suggestion payloads.
use crate::{
    Projection, SuggestionKind,
    mdast::{self, Kind, Node},
};
use similar::{Algorithm, DiffTag, capture_diff_slices_deadline};
use std::{
    ops::Range,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComparisonKind {
    Phrases,
    Lines,
    /// A complete rewrite, an ambiguous alignment, or a comparison over budget.
    Rewrite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub kind: ComparisonKind,
    pub edits: Vec<ComparisonEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparisonEdit {
    /// Highlight ranges in the two Markdown payloads (UTF-8 bytes, no context).
    pub original: Range<usize>,
    pub proposed: Range<usize>,
    /// Excerpts for discussion, including context when there are multiple edits.
    pub removed: String,
    pub added: String,
}

impl SuggestionKind {
    pub fn comparison(&self) -> Comparison {
        let old = self.text_for(Projection::Original);
        let new = self.text_for(Projection::Proposed);
        let whole = |kind| Comparison {
            kind,
            edits: vec![ComparisonEdit {
                original: 0..old.len(),
                proposed: 0..new.len(),
                removed: old.into(),
                added: new.into(),
            }],
        };
        if old.is_empty() || new.is_empty() {
            let side = if old.is_empty() { new } else { old };
            if side.contains(['\r', '\n']) || side.starts_with([' ', '\t']) {
                return whole(ComparisonKind::Lines);
            }
            return whole(ComparisonKind::Phrases);
        }
        compare(old, new).unwrap_or_else(|| whole(ComparisonKind::Rewrite))
    }
}

// Treat code, links (including destinations) and formatting as whole Markdown
// units. Structural changes need their indentation, delimiters and line breaks.
fn words<'a>(text: &'a str, root: &Node) -> Option<Vec<&'a str>> {
    let [paragraph] = root.children.as_slice() else {
        return None;
    };
    if !matches!(paragraph.kind, Kind::Paragraph) || text.contains(['\r', '\n']) {
        return None;
    }
    let mut tokens = Vec::new();
    let mut start = 0;
    for node in &paragraph.children {
        if matches!(node.kind, Kind::Text { .. }) {
            continue;
        }
        let (from, to) = node.span;
        tokens.extend(text.get(start..from)?.split_word_bounds());
        tokens.push(text.get(from..to)?);
        start = to;
    }
    tokens.extend(text.get(start..)?.split_word_bounds());
    Some(tokens)
}

fn compare(old: &str, new: &str) -> Option<Comparison> {
    // Bound both the parser input and the work on adversarial repeated tokens.
    if old.len() + new.len() > 32 * 1024 {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(20);
    let original = words(old, &mdast::parse(old)?);
    let proposed = words(new, &mdast::parse(new)?);
    let (kind, a, b) = match (original, proposed) {
        (Some(a), Some(b)) if indentation(old) == indentation(new) => {
            (ComparisonKind::Phrases, a, b)
        }
        _ => (
            ComparisonKind::Lines,
            old.split_inclusive('\n').collect(),
            new.split_inclusive('\n').collect(),
        ),
    };
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &a, &b, Some(deadline));
    if Instant::now() >= deadline {
        return None;
    }

    let offsets = |tokens: &[&str]| {
        let mut bytes = vec![0];
        for token in tokens {
            bytes.push(bytes[bytes.len() - 1] + token.len());
        }
        bytes
    };
    let (left, right) = (offsets(&a), offsets(&b));
    let mut ranges: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut matched = 0;
    let meaningful = |tokens: &[&str]| tokens.iter().filter(|s| !s.trim().is_empty()).count();
    for op in ops {
        let (x, y) = (op.old_range(), op.new_range());
        if op.tag() == DiffTag::Equal {
            matched += meaningful(&a[x]);
            continue;
        }
        // A shared space inside "next week" -> "this month" is not an anchor.
        if kind == ComparisonKind::Phrases
            && let Some((last, other)) = ranges.last_mut()
            && old[last.end..left[x.start]].trim().is_empty()
        {
            last.end = left[x.end];
            other.end = right[y.end];
        } else {
            ranges.push((left[x.start]..left[x.end], right[y.start]..right[y.end]));
        }
    }
    if ranges.is_empty() {
        return None;
    }
    let prose = kind == ComparisonKind::Phrases;
    let total = meaningful(&a) + meaningful(&b);
    if prose && (ranges.len() > 6 || (total >= 16 && 5 * matched < total)) {
        return None;
    }
    let multiple = ranges.len() > 1;
    let mut edits = Vec::new();
    for (mut original, mut proposed) in ranges {
        if prose {
            trim_padding(old, &mut original);
            trim_padding(new, &mut proposed);
            // Ambiguous copies can align differently. Show both sides in full
            // instead of claiming to know which occurrence moved.
            if repeated(old, &original) || repeated(new, &proposed) {
                return None;
            }
        }
        let display = |text: &str, range: &Range<usize>| {
            if prose {
                excerpt(text, range, multiple)
            } else {
                text[range.clone()].to_owned()
            }
        };
        edits.push(ComparisonEdit {
            removed: display(old, &original),
            added: display(new, &proposed),
            original,
            proposed,
        });
    }
    Some(Comparison { kind, edits })
}

fn indentation(text: &str) -> &str {
    &text[..text.len() - text.trim_start_matches([' ', '\t']).len()]
}

fn trim_padding(text: &str, range: &mut Range<usize>) {
    let part = &text[range.clone()];
    if !part.trim().is_empty() {
        range.start += part.len() - part.trim_start().len();
        range.end = range.start + part.trim().len();
    }
}

fn repeated(text: &str, range: &Range<usize>) -> bool {
    let part = &text[range.clone()];
    let mut words = part.unicode_words();
    let phrase = words.next().is_some()
        && (words.next().is_some() || part.ends_with(['.', '!', '?', '。', '！', '？']));
    phrase && text.match_indices(part).nth(1).is_some()
}

fn excerpt(text: &str, range: &Range<usize>, context: bool) -> String {
    let part = &text[range.clone()];
    if part.is_empty() {
        return String::new();
    }
    if part.trim().is_empty() {
        return part.replace(' ', "·").replace('\t', "⇥").replace('\n', "↵");
    }
    if !context {
        return part.to_owned();
    }
    let start = text[..range.start]
        .unicode_word_indices()
        .next_back()
        .map_or(0, |(i, _)| i);
    let end = text[range.end..]
        .unicode_word_indices()
        .next()
        .map_or(text.len(), |(i, w)| range.end + i + w.len());
    text[start..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(old: &str, new: &str) -> Comparison {
        let change = SuggestionKind::Substitution {
            original_text: old.into(),
            replacement_text: new.into(),
        };
        change.comparison()
    }

    #[test]
    fn deadline_and_meaningful_small_edits_keep_their_exact_offsets() {
        for (old, new, before, after) in [
            (
                "Support will reply quickly.",
                "Support will reply within one business day.",
                "quickly",
                "within one business day",
            ),
            ("It is ready", "It is not ready", "", "not"),
            ("À 14 h.", "À 16 h.", "14", "16"),
            ("Ready?", "Ready!", "?", "!"),
            (
                "Run `--no-setup`.",
                "Run `--setup`.",
                "`--no-setup`",
                "`--setup`",
            ),
            ("Go [here](a).", "Go [here](b).", "[here](a)", "[here](b)"),
            ("Call **now**.", "Call *now*.", "**now**", "*now*"),
        ] {
            let result = diff(old, new);
            assert_eq!(result.kind, ComparisonKind::Phrases, "{old}");
            assert_eq!(result.edits.len(), 1, "{old}");
            let edit = &result.edits[0];
            assert_eq!(&old[edit.original.clone()], before);
            assert_eq!(&new[edit.proposed.clone()], after);
            assert_eq!(edit.removed, before);
            assert_eq!(edit.added, after);
        }
    }

    #[test]
    fn independent_edits_have_context_in_reading_order() {
        let result = diff("Arrive Friday by train.", "Arrive Monday by bus.");
        assert_eq!(result.edits.len(), 2);
        assert_eq!(result.edits[0].removed, "Arrive Friday by");
        assert_eq!(result.edits[1].added, "by bus.");
    }

    #[test]
    fn preserve_code_indents_and_hard_breaks() {
        for (old, new, removed, added) in [
            (
                "```\n    hello\n```",
                "```\n  hello\n```",
                "    hello\n",
                "  hello\n",
            ),
            ("first  \nsecond", "first\nsecond", "first  \n", "first\n"),
            ("  one", " two", "  one", " two"),
            ("first\n  \nlast", "first\nlast", "  \n", ""),
            ("", "    run()\n", "", "    run()\n"),
            ("- one", "1. one", "- one", "1. one"),
        ] {
            let result = diff(old, new);
            assert_eq!(result.kind, ComparisonKind::Lines);
            assert_eq!(result.edits[0].removed, removed);
            assert_eq!(result.edits[0].added, added);
        }
    }

    #[test]
    fn avoid_incidental_matches_repeated_sentences_and_costly_inputs() {
        for (old, new) in [
            (
                "It takes many steps for a reader to tell what the author is proposing.",
                "The reader can review it in place and choose how to respond.",
            ),
            ("We met. We met.", "We met."),
            ("Go! Go!", "Go!"),
            (&"a".repeat(40_000), "b"),
        ] {
            let result = diff(old, new);
            assert_eq!(result.kind, ComparisonKind::Rewrite);
            assert_eq!(result.edits[0].removed, old);
            assert_eq!(result.edits[0].added, new);
        }
    }
}

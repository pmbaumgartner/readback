//! Projections: the Markdown with every suggestion resolved to one side, comments and
//! highlights removed. `readback show` prints one; the app draws one as a read-only preview.
use crate::{CleanText, Lines, MarkKind, SuggestionKind, grammar::scan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    /// Every suggestion rejected.
    Original,
    /// Every suggestion accepted.
    Proposed,
}

impl SuggestionKind {
    /// The Markdown that replaces the suggestion when the reviewer accepts or rejects it.
    pub fn text_for(&self, projection: Projection) -> &str {
        use Projection::*;
        match (self, projection) {
            (Self::Addition { text }, Proposed) | (Self::Deletion { text }, Original) => text,
            (Self::Addition { .. }, Original) | (Self::Deletion { .. }, Proposed) => "",
            (Self::Substitution { original_text, .. }, Original) => original_text,
            (
                Self::Substitution {
                    replacement_text, ..
                },
                Proposed,
            ) => replacement_text,
        }
    }
}

impl Projection {
    /// The source scanner and an existing review parse retain the same payloads.
    fn keeps(self, kind: MarkKind) -> bool {
        match kind {
            MarkKind::Highlight => true,
            MarkKind::Addition | MarkKind::SubstitutionReplacement => self == Self::Proposed,
            MarkKind::Deletion | MarkKind::SubstitutionOriginal => self == Self::Original,
        }
    }
}

/// The projection of a parsed document, with one mapping per omitted payload.
/// Reuse the clean text's byte map for the rest of the document.
pub struct Projected<'a> {
    pub text: String,
    clean: &'a CleanText,
    /// Pairs of projected and clean offsets immediately after each omission.
    spans: Vec<(usize, usize)>,
}

impl Projected<'_> {
    /// The source byte for a projected byte, including the end of the document.
    pub fn source_at(&self, at: usize) -> Option<usize> {
        let n = self.spans.partition_point(|&(start, _)| start <= at);
        let (start, clean) = self.spans[..n].last().copied().unwrap_or_default();
        self.clean
            .to_source
            .get(clean.checked_add(at - start)?)
            .copied()
    }
}

impl CleanText {
    /// Resolve suggestions without rescanning the source or reparsing the Markdown.
    pub fn project(&self, side: Projection) -> Projected<'_> {
        let mut text = String::with_capacity(self.text.len());
        let mut spans = Vec::new();
        let mut cursor = 0;
        for mark in &self.marks {
            if !side.keeps(mark.kind) {
                text.push_str(&self.text[cursor..mark.range.from]);
                cursor = mark.range.to;
                spans.push((text.len(), cursor));
            }
        }
        text.push_str(&self.text[cursor..]);
        Projected {
            text,
            clean: self,
            spans,
        }
    }
}

/// Project the Markdown without changing source outside live review spans.
pub fn project_markdown(markdown: &str, projection: Projection) -> String {
    let mut output = String::new();
    let mut cursor = 0;
    for item in scan(&Lines::new(markdown)).markup {
        output.push_str(&markdown[cursor..item.offset]);
        item.for_each_body(|kind, range| {
            if projection.keeps(kind) {
                output.push_str(&markdown[range.from..range.to]);
            }
        });
        cursor = item.end_offset;
    }
    output.push_str(&markdown[cursor..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use Projection::*;

    /// Jumps must still land on source bytes after adjacent omissions and UTF-8.
    #[test]
    fn parsed_projections_match_the_source_and_map_back_to_it() {
        let source = "Æ {~~two~>many~~}{>>@ai:test<<}{>>@ai:test: Why?<<}\n\n{++new++}one {--more--} {==word==}{>>note<<}";
        let doc = crate::review_document(source);
        for side in [Original, Proposed] {
            let view = doc.clean.project(side);
            assert_eq!(view.text, project_markdown(source, side));
            for (at, byte) in view.text.bytes().enumerate() {
                assert_eq!(source.as_bytes()[view.source_at(at).unwrap()], byte);
            }
            assert_eq!(view.source_at(view.text.len()), Some(source.len()));
            assert_eq!(view.source_at(usize::MAX), None);
        }
    }
    #[test]
    fn projects_unicode_and_threads() {
        let source = "😀 {~~old~>new~~}{>>@ai:codex<<}{>>Why?<<} {==claim==}{>>Check<<}";
        assert_eq!(project_markdown(source, Original), "😀 old claim");
        assert_eq!(project_markdown(source, Proposed), "😀 new claim");
    }
    #[test]
    fn adjacent_multiline_suggestions_and_comments() {
        let source = "Before {++added++}{>>@ai:codex<<}{>>Why?<<}{--removed--}{>>@dave<<}{~~old\nwords~>new\nwords~~}{>>@ai:claude<<}{>>@ai:claude: Rationale.<<} after.\n{==Anchored **text**==}{>>Question.<<}{>>@ai:codex: Answer.<<}\nBare {==highlight==}; {>>Standalone.<<}{>>@dave: Reply.<<}";
        assert_eq!(
            project_markdown(source, Original),
            "Before removedold\nwords after.\nAnchored **text**\nBare highlight; "
        );
        assert_eq!(
            project_markdown(source, Proposed),
            "Before addednew\nwords after.\nAnchored **text**\nBare highlight; "
        );
    }
    #[test]
    fn preserves_structure_frontmatter_and_literal_regions() {
        let source = ["---", "title: \"{++frontmatter++}\"", "---", "", "- Outer", "  - {~~old~>new~~} and `{++literal++}`", "", "| Column |", "| --- |", "| {--remove--} |", "", "[{==label==}{>>Check.<<}](https://example.test/{++path++}) ![alt](image{--name--}.png)", "", "```md", "{++example++}{>>untouched<<}", "```", "", "    {--indented--}", ""].join("\r\n");
        for (projection, substitution, deletion) in
            [(Original, "old", "remove"), (Proposed, "new", "")]
        {
            assert_eq!(
                project_markdown(&source, projection),
                source
                    .replace("{~~old~>new~~}", substitution)
                    .replace("{--remove--}", deletion)
                    .replace("{==label==}{>>Check.<<}", "label")
            );
        }
    }
    #[test]
    fn unclosed_markers_cannot_cross_code_blocks() {
        let source = "{++prose\n\n```js\nend++}\n```\n\nThen {++live++}.\n";
        assert_eq!(
            project_markdown(source, Original),
            source.replace("{++live++}", "")
        );
        assert_eq!(
            project_markdown(source, Proposed),
            source.replace("{++live++}", "live")
        );
    }
}

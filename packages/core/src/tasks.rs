//! A task is identified by its parser marker, not its label or list position.
use crate::{Markup, Projected, ReviewDocument};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskMarker {
    /// Interior byte of the brackets in the source revision that was parsed.
    Editable {
        at: usize,
        checked: bool,
    },
    /// Index in ReviewDocument::items of the suggestion changing this marker.
    Suggestion(usize),
    Unavailable,
}

impl ReviewDocument {
    /// Resolve the opening bracket of a ListItem in the clean Markdown tree.
    pub fn task_marker(&self, marker: usize) -> TaskMarker {
        self.resolve_task(&self.clean.text, marker, |i| {
            self.clean.to_source.get(i).copied()
        })
    }

    /// Resolve a ListItem parsed in a projection, where adjacent source bytes
    /// can be separated by review markup or a whole omitted suggestion.
    pub fn projected_task_marker(&self, view: &Projected<'_>, marker: usize) -> TaskMarker {
        self.resolve_task(&view.text, marker, |i| view.source_at(i))
    }

    fn resolve_task(
        &self,
        text: &str,
        marker: usize,
        source_at: impl Fn(usize) -> Option<usize>,
    ) -> TaskMarker {
        let checked = match text.as_bytes().get(marker..).and_then(|s| s.get(..3)) {
            Some(b"[ ]") => false,
            Some(b"[x]" | b"[X]") => true,
            _ => return TaskMarker::Unavailable,
        };
        let (Some(start), Some(end)) = (source_at(marker), source_at(marker + 2)) else {
            return TaskMarker::Unavailable;
        };
        let first = self.items.partition_point(|i| i.end_offset <= start);
        for (i, item) in self.items.iter().enumerate().skip(first) {
            if item.offset > end {
                break;
            }
            if matches!(item.markup, Markup::Suggestion { .. }) {
                return TaskMarker::Suggestion(i);
            }
        }
        if end != start + 2 {
            return TaskMarker::Unavailable;
        }
        TaskMarker::Editable {
            at: start + 1,
            checked,
        }
    }
}

impl TaskMarker {
    /// Change just the interior byte in this same revision. Callers must still
    /// condition the write on the revision's file version.
    pub fn toggle(self, source: &str) -> Option<String> {
        let Self::Editable { at, checked } = self else {
            return None;
        };
        let before = source.get(at.checked_sub(1)?..at.checked_add(2)?)?;
        let replacement = match (before, checked) {
            ("[ ]", false) => "x",
            ("[x]" | "[X]", true) => " ",
            _ => return None,
        };
        let mut result = source.to_owned();
        result.replace_range(at..at + 1, replacement);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Projection,
        mdast::{self, Kind, Node},
        review_document,
    };

    fn markers(node: &Node) -> Vec<usize> {
        let mut out = Vec::new();
        if let Kind::ListItem {
            marker: Some(at), ..
        } = node.kind
        {
            out.push(at);
        }
        for child in &node.children {
            out.extend(markers(child));
        }
        out
    }

    #[test]
    fn parser_markers_preserve_source_even_with_duplicates_comments_and_code() {
        let source = "Æ{>>comment<<}\r\n\r\n1. [X] same\r\n   - [ ] same{>>child<<}\r\n2. [ ] same\r\n\r\n```\r\n- [ ] same\r\n```\r\n";
        let doc = review_document(source);
        let offsets = markers(&doc.mdast);
        assert_eq!(offsets.len(), 3);
        for (i, marker) in offsets.into_iter().enumerate() {
            let task = doc.task_marker(marker);
            let at = source.match_indices('[').nth(i).unwrap().0 + 1;
            let mut expected = source.to_owned();
            expected.replace_range(at..at + 1, if i == 0 { " " } else { "x" });
            assert_eq!(task.toggle(source), Some(expected.clone()));
            assert_eq!(task.toggle(&expected), None);
        }
    }

    #[test]
    fn a_projected_marker_touched_by_a_suggestion_is_read_only() {
        let source = "{~~a~>longer~~}\n\n- {~~[ ]~>[x]~~} one\n- [{~~x~> ~~}] two\n- [ ] three";
        let doc = review_document(source);
        for side in [Projection::Original, Projection::Proposed] {
            let view = doc.clean.project(side);
            let offsets = markers(&mdast::parse(&view.text).unwrap());
            assert_eq!(offsets.len(), 3);
            for (i, at) in offsets[..2].iter().enumerate() {
                let marker = doc.projected_task_marker(&view, *at);
                assert_eq!(marker, TaskMarker::Suggestion(i + 1));
                assert_eq!(marker.toggle(source), None);
            }
            let marker = doc.projected_task_marker(&view, offsets[2]);
            assert_eq!(
                marker.toggle(source),
                Some(source.replace("[ ] three", "[x] three"))
            );
        }
    }
}

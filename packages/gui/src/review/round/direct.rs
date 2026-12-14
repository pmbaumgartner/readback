//! Direct edits compare original wording, so a suggestion alone never appears
//! as a rewrite. A local edit moves or supersedes these changes.
use super::{Entry, Kind, excerpt};
use crate::{change::Change, review::navigation::Command};
use readback_core::Projected;
use std::{borrow::Cow, collections::HashMap};

pub(super) struct DirectEdits {
    /// The Original projection from the preceding revision, including local decisions.
    previous: String,
    changes: Vec<Direct>,
}

struct Direct {
    /// Offset in the Original projection, independent of changes to review markup.
    at: usize,
    removed: String,
    inserted_len: usize,
    detail: String,
}

impl DirectEdits {
    pub(super) fn new(previous: String) -> Self {
        Self {
            previous,
            changes: Vec::new(),
        }
    }

    /// Keep every change in the coordinate space of the latest projection.
    pub(super) fn update(
        &mut self,
        current: Projected<'_>,
        external: bool,
        entries: &mut Vec<Entry>,
    ) {
        if self.previous != current.text {
            if external {
                self.changes = direct_edits(&self.baseline(), &current.text);
            } else if !self.changes.is_empty()
                && let Some(change) = Change::diff(&self.previous, &current.text)
            {
                self.changes.retain_mut(|edit| edit.follow(&change));
            }
        }
        // A markup-only revision can still move a jump target in the source.
        for edit in &self.changes {
            if let Some(at) = current.source_at(edit.at) {
                entries.push(Entry {
                    at,
                    kind: Kind::Direct,
                    detail: edit.detail.clone(),
                    target: Command::Position(at),
                });
            }
        }
        self.previous = current.text;
    }

    /// Reconstruct the handoff in one pass, retaining local edits to other passages.
    fn baseline(&self) -> Cow<'_, str> {
        if self.changes.is_empty() {
            return (&self.previous).into();
        }
        let mut base = String::with_capacity(self.previous.len());
        let mut cursor = 0;
        for d in &self.changes {
            base.push_str(&self.previous[cursor..d.at]);
            base.push_str(&d.removed);
            cursor = d.at + d.inserted_len;
        }
        base.push_str(&self.previous[cursor..]);
        base.into()
    }
}

impl Direct {
    /// Keep a change outside the locally edited range. Move it if necessary.
    fn follow(&mut self, change: &Change) -> bool {
        if change.at + change.removed.len() <= self.at {
            self.at = change.map(self.at);
            true
        } else {
            self.at + self.inserted_len <= change.at
        }
    }
}

/// A byte diff may retain half a word on either side. Show "Monday" becoming
/// "Tuesday" even though the last three letters didn't change.
fn wording(old: &str, new: &str, edit: &Change) -> (String, String) {
    let (head, tail) = (&old[..edit.at], &old[edit.at + edit.removed.len()..]);
    let starts_word = edit.removed.starts_with(char::is_alphanumeric)
        || edit.inserted.starts_with(char::is_alphanumeric);
    let ends_word = edit.removed.ends_with(char::is_alphanumeric)
        || edit.inserted.ends_with(char::is_alphanumeric);
    let left = if starts_word {
        head.trim_end_matches(char::is_alphanumeric).len()
    } else {
        head.len()
    };
    let right = if ends_word {
        tail.len() - tail.trim_start_matches(char::is_alphanumeric).len()
    } else {
        0
    };
    (
        excerpt(&old[left..edit.at + edit.removed.len() + right]),
        excerpt(&new[left..edit.at + edit.inserted.len() + right]),
    )
}

/// Split a disk change at unchanged, unambiguous lines (including headings).
/// Repeated lines may group edits together. No quadratic diff on large files.
fn direct_edits(old: &str, new: &str) -> Vec<Direct> {
    let mut offsets = HashMap::new();
    let mut offset = 0;
    for line in old.split_inclusive('\n') {
        if !line.trim().is_empty() {
            offsets
                .entry(line)
                .and_modify(|at| *at = None)
                .or_insert(Some(offset));
        }
        offset += line.len();
    }
    let mut edits = vec![];
    let (mut left, mut right) = (0, 0);
    let mut at = 0;
    for line in new.split_inclusive('\n').chain([""]) {
        let next = if line.is_empty() {
            Some(old.len())
        } else {
            offsets.get(line).copied().flatten()
        };
        if let Some(start) = next.filter(|&s| s >= left) {
            let (from, to) = (&old[left..start], &new[right..at]);
            if let Some(edit) = Change::diff(from, to) {
                let (before, after) = wording(from, to, &edit);
                let detail = match (before.is_empty(), after.is_empty()) {
                    (true, true) => "Whitespace changed".to_owned(),
                    (false, true) => format!("Removed “{before}”"),
                    (true, false) => format!("Added “{after}”"),
                    _ => format!("“{before}” → “{after}”"),
                };
                edits.push(Direct {
                    at: right + edit.at,
                    removed: edit.removed,
                    inserted_len: edit.inserted.len(),
                    detail,
                });
            }
            left = start + line.len();
            right = at + line.len();
        }
        at += line.len();
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;
    use readback_core::{Projection, review_document};

    #[test]
    fn successive_writes_replace_or_clear_the_same_direct_edit() {
        let mut edits = DirectEdits::new("On Monday.".into());
        let mut entries = vec![];
        for (text, disk) in [
            ("On Tuesday.", true),
            ("Résumé\nOn Tuesday.", false),
            ("Résumé\nOn Wednesday.", true),
            ("Résumé\n{++First++}On Wednesday.", true),
        ] {
            entries.clear();
            let doc = review_document(text);
            edits.update(doc.clean.project(Projection::Original), disk, &mut entries);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].at, text.find("On ").unwrap() + 3);
        }
        assert_eq!(entries[0].detail, "“Monday” → “Wednesday”");
        let doc = review_document("Résumé\nOn Monday.");
        entries.clear();
        edits.update(doc.clean.project(Projection::Original), true, &mut entries);
        assert!(entries.is_empty());
    }

    #[test]
    fn independent_direct_edits_include_deletions() {
        let weekday = direct_edits("On Monday.", "On Tuesday.");
        assert!(weekday[0].detail.contains("Monday") && weekday[0].detail.contains("Tuesday"));
        let edits = direct_edits("old\n\n# Next\n\nlast\n", "new\n\n# Next\n\n");
        assert_eq!(edits.len(), 2);
        assert!(edits[0].detail.contains("new"));
        assert!(edits[1].detail.contains("last"));
    }
}

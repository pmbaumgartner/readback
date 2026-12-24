//! One replaced range of a text: what Edit's undo, find and replace, and Review's undo
//! record and step through.

/// Which way a history step goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryStep {
    Undo,
    Redo,
}

/// One edit: at byte at, removed was replaced by inserted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Change {
    /// The single replaced range between two texts.
    pub fn diff(old: &str, new: &str) -> Option<Self> {
        if old == new {
            return None;
        }
        let (a, b) = (old.as_bytes(), new.as_bytes());
        let mut start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
            start -= 1;
        }
        let max_suffix = (a.len() - start).min(b.len() - start);
        let mut suffix = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take(max_suffix)
            .take_while(|(x, y)| x == y)
            .count();
        while !old.is_char_boundary(a.len() - suffix) || !new.is_char_boundary(b.len() - suffix) {
            suffix -= 1;
        }
        Some(Self {
            at: start,
            removed: old[start..a.len() - suffix].to_owned(),
            inserted: new[start..b.len() - suffix].to_owned(),
        })
    }
    /// Where an offset lands after this change; one inside the replaced range moves to its end.
    pub fn map(&self, offset: usize) -> usize {
        let end = self.at + self.removed.len();
        if offset >= end {
            offset + self.inserted.len() - self.removed.len()
        } else if offset > self.at {
            self.at + self.inserted.len()
        } else {
            offset
        }
    }
    /// The change that undoes this one.
    pub fn inverse(&self) -> Self {
        Self {
            at: self.at,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
        }
    }
    /// The text with this change made, if it holds the removed text where expected.
    pub fn apply(&self, text: &str) -> Option<String> {
        let end = self.at + self.removed.len();
        if text.get(self.at..end)? != self.removed {
            return None;
        }
        Some([&text[..self.at], &self.inserted, &text[end..]].concat())
    }
}

/// Undo and redo stacks of changes.
pub(crate) struct Changes<T = Change> {
    pub(crate) undo: Vec<T>,
    pub(crate) redo: Vec<T>,
}

impl<T> Default for Changes<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> Changes<T> {
    /// Record a change just made; what was undone can no longer be redone.
    pub(crate) fn record(&mut self, change: T) {
        self.redo.clear();
        self.undo.push(change);
    }
    pub(crate) fn peek(&self, step: HistoryStep) -> Option<&T> {
        match step {
            HistoryStep::Undo => self.undo.last(),
            HistoryStep::Redo => self.redo.last(),
        }
    }
    /// Transfer only once the caller accepts the step.
    pub(crate) fn advance(&mut self, step: HistoryStep) {
        let (from, to) = match step {
            HistoryStep::Undo => (&mut self.undo, &mut self.redo),
            HistoryStep::Redo => (&mut self.redo, &mut self.undo),
        };
        if let Some(entry) = from.pop() {
            to.push(entry);
        }
    }
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

impl Changes {
    /// The change that takes the step, for the caller to apply.
    pub(crate) fn step(&mut self, step: HistoryStep) -> Option<Change> {
        let entry = self.peek(step)?;
        let change = match step {
            HistoryStep::Undo => entry.inverse(),
            HistoryStep::Redo => entry.clone(),
        };
        self.advance(step);
        Some(change)
    }
}

/// Generated text and edits for the properties of the modules that patch offsets.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::{prelude::*, sample::Index};

    /// Line breaks and chars of several bytes, some sharing a first or last byte (é É, é ©).
    const PIECES: &[&str] = &[
        "a", "b", "A", " ", "word", "é", "É", "©", "😀", "😁", "\n", "\r\n", "\r",
    ];

    /// Up to `max` pieces of `pieces`, the empty text included.
    pub(crate) fn text_of(
        pieces: &'static [&'static str],
        max: usize,
    ) -> impl Strategy<Value = String> + Clone {
        prop::collection::vec(prop::sample::select(pieces), 0..=max).prop_map(|p| p.concat())
    }

    pub(crate) fn text(max: usize) -> impl Strategy<Value = String> + Clone {
        text_of(PIECES, max)
    }

    /// Two picks for a replaced range and the text put there.
    pub(crate) type Edit = (Index, Index, String);

    pub(crate) fn edit() -> impl Strategy<Value = Edit> {
        (any::<Index>(), any::<Index>(), text(3))
    }

    pub(crate) fn edits(max: usize) -> impl Strategy<Value = Vec<Edit>> {
        prop::collection::vec(edit(), 1..=max)
    }

    /// The change an edit makes to `text`, its range on char boundaries.
    pub(crate) fn change(text: &str, (a, b, inserted): &Edit) -> Change {
        let at = |i: &Index| {
            let mut at = i.index(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let (from, to) = (at(a).min(at(b)), at(a).max(at(b)));
        Change {
            at: from,
            removed: text[from..to].to_owned(),
            inserted: inserted.clone(),
        }
    }

    proptest! {
        /// A diff that splits a char, or misses part of the edit, cannot be applied or undone.
        #[test]
        fn a_diff_applies_and_its_inverse_undoes_it(old in text(16), edits in edits(3)) {
            let mut new = old.clone();
            for edit in &edits {
                let edit = change(&new, edit);
                new = edit.apply(&new).unwrap();
            }
            match Change::diff(&old, &new) {
                None => prop_assert_eq!(&old, &new),
                Some(diff) => {
                    prop_assert_eq!(diff.apply(&old), Some(new.clone()));
                    prop_assert_eq!(diff.inverse().apply(&new), Some(old));
                }
            }
        }
    }
}

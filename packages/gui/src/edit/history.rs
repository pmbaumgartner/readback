//! Undo that merges typing into one step and leaves another program's change to the file
//! out of its history: an outside change is not an entry, and entries before it are
//! rebased over it.
use crate::{
    change::{Change, Changes},
    document::HistoryStep,
};

#[derive(Default)]
pub(super) struct History {
    changes: Changes,
    /// Whether the next typed change may merge into the last entry.
    open: bool,
}

/// Merge a change typed or deleted right after the last one into it.
fn merge(last: &mut Change, change: &Change) -> bool {
    let typed = last.removed.is_empty()
        && change.removed.is_empty()
        && change.at == last.at + last.inserted.len()
        && !change.inserted.contains('\n')
        && last.inserted.len() < 200;
    let deleted = last.inserted.is_empty()
        && change.inserted.is_empty()
        && change.at + change.removed.len() == last.at
        && !change.removed.contains('\n')
        && last.removed.len() < 200;
    if typed {
        last.inserted.push_str(&change.inserted);
    } else if deleted {
        last.at = change.at;
        last.removed.insert_str(0, &change.removed);
    }
    typed || deleted
}

impl History {
    /// Record a change the user made. Typing joins the typing just before it, unless
    /// something ended the group in between.
    pub(super) fn record(&mut self, change: Change, typing: bool) {
        if typing
            && self.open
            && let Some(last) = self.changes.undo.last_mut()
            && merge(last, &change)
        {
            self.changes.redo.clear();
        } else {
            self.changes.record(change);
        }
        self.open = typing;
    }
    /// End the current typing group (a caret move or another action).
    pub(super) fn close_group(&mut self) {
        self.open = false;
    }
    /// The change that undoes or redoes an entry, for the caller to apply.
    pub(super) fn step(&mut self, step: HistoryStep) -> Option<Change> {
        self.open = false;
        self.changes.step(step)
    }
    /// Take in an outside change (already applied to the text) without recording it:
    /// rebase earlier entries over it, dropping those it overlaps and all before them.
    pub(super) fn outside(&mut self, outside: &Change) {
        self.changes.redo.clear();
        self.open = false;
        let undo = &mut self.changes.undo;
        let (mut at, del, ins) = (outside.at, outside.removed.len(), outside.inserted.len());
        let mut keep_from = 0;
        for i in (0..undo.len()).rev() {
            let op = &mut undo[i];
            let (start, end) = (op.at, op.at + op.inserted.len());
            if at + del <= start {
                // Entirely before this entry.
                op.at = op.at + ins - del;
            } else if at >= end {
                // Entirely after: express the outside change in the text before this entry.
                at = at - op.inserted.len() + op.removed.len();
            } else {
                keep_from = i + 1;
                break;
            }
        }
        undo.drain(..keep_from);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::tests::{Edit, change, edit, text};
    use proptest::prelude::*;

    #[test]
    fn an_outside_change_over_typed_text_ends_history_there() {
        let mut history = History::default();
        history.record(Change::diff("one two", "one big two").unwrap(), true);
        history.outside(&Change::diff("one big two", "one BIG two").unwrap());
        assert!(history.step(HistoryStep::Undo).is_none());
    }

    #[derive(Clone, Debug)]
    enum Op {
        Record(Edit, bool),
        /// Typed or deleted at the caret, as typing is.
        Type(String),
        Backspace,
        Outside(Edit),
        Step(HistoryStep),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            1 => (edit(), any::<bool>()).prop_map(|(e, typing)| Op::Record(e, typing)),
            2 => text(1).prop_map(Op::Type),
            1 => Just(Op::Backspace),
            1 => edit().prop_map(Op::Outside),
            2 => Just(Op::Step(HistoryStep::Undo)),
            1 => Just(Op::Step(HistoryStep::Redo)),
        ]
    }

    /// The text with a step's change made; the editor makes it without checking.
    fn stepped(change: &Change, text: &str) -> Result<String, TestCaseError> {
        change
            .apply(text)
            .ok_or_else(|| TestCaseError::fail(format!("{change:?} does not apply to {text:?}")))
    }

    /// Every step there is one way, each made on the text as it is.
    fn step_all(
        history: &mut History,
        mut text: String,
        step: HistoryStep,
    ) -> Result<String, TestCaseError> {
        while let Some(change) = history.step(step) {
            text = stepped(&change, &text)?;
        }
        Ok(text)
    }

    proptest! {
        /// The editor applies each step without checking its removed text, so a step
        /// rebased wrong over an outside change panics or corrupts the text.
        #[test]
        fn every_step_applies_to_the_text_as_it_is(
            start in text(12),
            ops in prop::collection::vec(op(), 1..24),
        ) {
            let (mut history, mut text, mut caret) = (History::default(), start, 0);
            for op in ops {
                let (change, typing) = match op {
                    Op::Record(edit, typing) => (change(&text, &edit), typing),
                    Op::Type(inserted) => {
                        (Change { at: caret, removed: String::new(), inserted }, true)
                    }
                    Op::Backspace => {
                        let Some(c) = text[..caret].chars().next_back() else { continue };
                        let at = caret - c.len_utf8();
                        let removed = text[at..caret].to_owned();
                        (Change { at, removed, inserted: String::new() }, true)
                    }
                    Op::Outside(edit) => {
                        let outside = change(&text, &edit);
                        text = outside.apply(&text).unwrap();
                        caret = outside.map(caret);
                        history.outside(&outside);
                        continue;
                    }
                    Op::Step(step) => {
                        if let Some(change) = history.step(step) {
                            text = stepped(&change, &text)?;
                            caret = change.at + change.inserted.len();
                        }
                        continue;
                    }
                };
                text = change.apply(&text).unwrap();
                caret = change.at + change.inserted.len();
                history.record(change, typing);
            }
            let done = step_all(&mut history, text, HistoryStep::Redo)?;
            let undone = step_all(&mut history, done.clone(), HistoryStep::Undo)?;
            prop_assert_eq!(step_all(&mut history, undone, HistoryStep::Redo)?, done);
        }
    }
}

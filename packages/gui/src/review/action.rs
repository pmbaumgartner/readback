//! What the reviewer asks of Review, from a card, a menu, a key or the header, and the
//! one place it runs: the open draft is settled first unless the action leaves it be,
//! and the action is carried into the source that saving it made.
use super::{
    Active, DocumentSession, Effect, FeedbackSave, Review, draft::Settled, draft::Target,
    navigation::Reveal, return_to_document,
};
use egui::{Context, Id, Rect};
use readback_core::{
    Markup, Projection, ReviewId, ReviewSourceEdit, SuggestionDecision, decide_suggestion,
    delete_comment,
};
use std::collections::{BTreeMap, VecDeque};

/// A request naming threads and comments by their review ids.
pub(super) enum Action {
    Task(super::task::Target),
    /// Select a card's row; a thread's first row also shows its anchor.
    Select {
        item: ReviewId,
        row: usize,
    },
    /// Select a thread and show its anchor in the document.
    Locate {
        item: ReviewId,
    },
    Reply {
        item: ReviewId,
    },
    Edit {
        comment: ReviewId,
    },
    /// Delete a comment; a thread's first comment takes the thread with it. `trigger`
    /// gets focus back when a confirmation is cancelled.
    Delete {
        comment: ReviewId,
        trigger: Id,
    },
    /// Go ahead with the removal the confirmation asked about.
    ConfirmDelete,
    ShowChange {
        item: ReviewId,
        full: bool,
    },
    Decide {
        item: ReviewId,
        decision: SuggestionDecision,
    },
    AcceptWithEdits {
        item: ReviewId,
    },
    /// Open a draft about the whole document, or return to the one open.
    DocumentComment,
    SaveDraft,
    CancelDraft,
    /// Settle the open draft, as a press outside the rail and any popup does.
    Settle,
    /// Comment on what the open quick labels aim at, or else the selection or the
    /// current block.
    Comment,
    /// Open the quick labels for the selection or the current block.
    Labels,
    /// Save a quick label, by number, where `Comment` would comment.
    Label(usize),
    /// Bring the passage at this document rect back into view.
    Return(Rect),
}

impl Action {
    /// The action with its ids carried through an edit; None when its target is gone.
    /// What aims at the selection or the layout points into the old source.
    fn remap(self, ids: &BTreeMap<ReviewId, ReviewId>) -> Option<Self> {
        let map = |id: ReviewId| ids.get(&id).copied();
        Some(match self {
            Self::Select { item, row } => Self::Select {
                item: map(item)?,
                row,
            },
            Self::Locate { item } => Self::Locate { item: map(item)? },
            Self::Reply { item } => Self::Reply { item: map(item)? },
            Self::AcceptWithEdits { item } => Self::AcceptWithEdits { item: map(item)? },
            Self::ShowChange { item, full } => Self::ShowChange {
                item: map(item)?,
                full,
            },
            Self::Edit { comment } => Self::Edit {
                comment: map(comment)?,
            },
            Self::Delete { comment, trigger } => Self::Delete {
                comment: map(comment)?,
                trigger,
            },
            Self::Decide { item, decision } => Self::Decide {
                item: map(item)?,
                decision,
            },
            Self::Task(_) | Self::Comment | Self::Labels | Self::Label(_) | Self::Return(_) => {
                return None;
            }
            other @ (Self::ConfirmDelete
            | Self::DocumentComment
            | Self::SaveDraft
            | Self::CancelDraft
            | Self::Settle) => other,
        })
    }

    /// Whether the action leaves an open draft alone; otherwise the draft is settled
    /// before it runs.
    fn keeps_draft(&self, session: &DocumentSession) -> bool {
        let draft = session.draft.as_ref().map(|d| &d.target);
        match self {
            // Unless the draft is a reply or an edit in this thread.
            Self::Select { item, .. } | Self::Locate { item } => session
                .item_index(*item)
                .is_some_and(|i| draft.and_then(|t| t.thread(session)) == Some(i)),
            Self::DocumentComment => draft == Some(&Target::Document),
            Self::Reply { .. }
            | Self::AcceptWithEdits { .. }
            | Self::Edit { .. }
            | Self::Comment
            | Self::Labels
            | Self::Label(_)
            | Self::Settle => false,
            // The draft carries through the edit.
            Self::Decide { item, .. } => draft != Some(&Target::Wording(*item)),
            Self::Task(_)
            | Self::ShowChange { .. }
            | Self::Delete { .. }
            | Self::ConfirmDelete
            | Self::SaveDraft
            | Self::CancelDraft
            | Self::Return(_) => true,
        }
    }
}

impl Review {
    /// Open a draft about the whole document on the rail's next pass, as the header's
    /// button does.
    pub fn start_document_comment(&mut self) {
        self.pending.push(Action::DocumentComment);
    }

    /// Run a frame's actions in order, collecting what they ask of the app. An action that
    /// leaves the open draft behind waits while the draft is settled. Each edit carries the
    /// actions still waiting into its new source; those aimed at the old selection or
    /// layout, or at what the edit removed, go, and a refused draft takes its action with it.
    pub(super) fn dispatch(
        &mut self,
        ctx: &Context,
        actions: Vec<Action>,
        effects: &mut Vec<Effect>,
        mut save: Option<&mut FeedbackSave<'_>>,
    ) {
        let mut queue = VecDeque::from(actions);
        while let Some(action) = queue.pop_front() {
            let edit = if action.keeps_draft(&self.session) {
                self.act(ctx, action, effects, save.as_deref_mut())
            } else {
                match self.settle_draft(ctx, effects, save.as_deref_mut()) {
                    Settled::Empty => self.act(ctx, action, effects, save.as_deref_mut()),
                    Settled::Saved(edit) => {
                        queue.push_front(action);
                        Some(edit)
                    }
                    Settled::Refused => None,
                }
            };
            if let Some(edit) = edit {
                queue = queue
                    .into_iter()
                    .filter_map(|a| a.remap(edit.ids()))
                    .collect();
            }
        }
    }

    /// Run an action, once any draft it leaves behind is settled. Returns the edit it made.
    fn act(
        &mut self,
        ctx: &Context,
        action: Action,
        effects: &mut Vec<Effect>,
        save: Option<&mut FeedbackSave<'_>>,
    ) -> Option<ReviewSourceEdit> {
        match action {
            Action::Task(target) => self.activate_task(ctx, target, effects),
            Action::Select { item, row } => {
                let i = self.session.item_index(item)?;
                if row == 0 {
                    self.locate(ctx, i);
                } else {
                    self.session.active = Some(Active { item: i, row });
                    // Pair the reading bracket with the reply's passage without
                    // scrolling away from the thread or selecting its text.
                    if let Some(block) = self.session.parsed.items[i].block {
                        self.session.current = Some(block);
                    }
                }
            }
            Action::Locate { item } => {
                if let Some(i) = self.session.item_index(item) {
                    self.locate(ctx, i);
                }
            }
            Action::Reply { item } => {
                if self.session.item_index(item).is_some() {
                    self.open_draft(Target::Reply(item), String::new());
                }
            }
            Action::Edit { comment } => {
                let (i, k) = self.session.comment_index(comment)?;
                let text = self.session.parsed.items[i].thread[k].content.clone();
                self.open_draft(Target::Edit(comment), text);
            }
            Action::Delete { comment, trigger } => {
                return self.request_delete(ctx, comment, trigger, effects);
            }
            Action::ConfirmDelete => return self.confirm_delete(ctx, effects),
            Action::ShowChange { item, full } => {
                let i = self.session.item_index(item)?;
                self.show_change(ctx, i, full);
            }
            Action::AcceptWithEdits { item } => {
                let i = self.session.item_index(item)?;
                if let Markup::Suggestion { change, .. } = &self.session.parsed.items[i].markup {
                    let text = change.text_for(Projection::Proposed).to_owned();
                    self.open_draft(Target::Wording(item), text);
                }
            }
            Action::Decide { item, decision } => {
                let confirmation = match decision {
                    SuggestionDecision::Accept => "Suggestion accepted. File saved.",
                    SuggestionDecision::Reject => "Suggestion rejected. File saved.",
                };
                let edit = decide_suggestion(&self.session.source, item, decision);
                return self
                    .apply(ctx, edit, confirmation, effects)
                    .inspect(|_| return_to_document(ctx));
            }
            Action::DocumentComment => {
                match &mut self.session.draft {
                    Some(d) if d.target == Target::Document => d.focus = true,
                    _ => self.open_draft(Target::Document, String::new()),
                }
                // Its card leads the rail.
                self.jump(ctx, 0.0);
            }
            Action::SaveDraft => {
                return self.save_draft(ctx, effects, save, self.save_confirmation());
            }
            Action::CancelDraft => {
                self.clear_draft();
                return_to_document(ctx);
            }
            // Settling the draft before it ran was all it asked.
            Action::Settle => {}
            Action::Comment => self.comment(effects),
            Action::Labels => self.open_labels(ctx, effects),
            Action::Label(n) => return self.choose_label(ctx, n, effects, save),
            Action::Return(anchor) => {
                self.nav.reveal = Some(Reveal::Page);
                self.jump(ctx, self.centered_y(anchor));
                return_to_document(ctx);
            }
        }
        None
    }

    /// Delete a comment; a thread's first comment goes with its whole thread.
    pub(super) fn delete(
        &mut self,
        ctx: &Context,
        comment: ReviewId,
        resolve: bool,
        effects: &mut Vec<Effect>,
    ) -> Option<ReviewSourceEdit> {
        let edit = delete_comment(&self.session.source, comment);
        let confirmation = if resolve {
            "Thread resolved. File saved."
        } else {
            "Comment deleted. File saved."
        };
        self.apply(ctx, edit, confirmation, effects)
    }
}

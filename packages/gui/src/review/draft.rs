//! The reviewer's one open draft and how review edits reach the source. Settling a
//! comment saves it. A suggestion's replacement needs explicit acceptance.
use super::{
    Active, DocumentSession, Effect, FeedbackSave, Review, navigation::Reveal, return_to_document,
};
use egui::Context;
use readback_core::{EditError, ReviewId, ReviewSourceEdit, SourceRange};
use std::collections::HashSet;

/// Where a draft saves: a passage by its source range, threads and comments by review id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A new thread on this source range.
    Passage(SourceRange),
    /// A new thread about the whole document.
    Document,
    /// A reply to the thread of the item with this id.
    Reply(ReviewId),
    /// An edit of the comment with this id.
    Edit(ReviewId),
    /// The reviewer's replacement Markdown for a suggestion.
    Wording(ReviewId),
}

impl Target {
    fn whole_block(self, session: &DocumentSession) -> Option<usize> {
        match self {
            Self::Passage(range) => session.parsed.comment_block(&session.source, range),
            _ => None,
        }
    }

    /// Whether the draft starts a thread, in a card of its own; a reply or an edit sits in
    /// its thread's card.
    pub(super) fn new_thread(&self) -> bool {
        matches!(self, Self::Passage(_) | Self::Document)
    }

    /// The item whose thread a reply or an edit belongs to.
    pub(super) fn thread(&self, session: &DocumentSession) -> Option<usize> {
        match self {
            Self::Reply(item) | Self::Wording(item) => session.item_index(*item),
            Self::Edit(comment) => session.comment_index(*comment).map(|(i, _)| i),
            Self::Passage(_) | Self::Document => None,
        }
    }

    /// The id of that thread, to keep it active through the save.
    pub(super) fn thread_id(&self, session: &DocumentSession) -> Option<ReviewId> {
        self.thread(session).map(|i| session.parsed.items[i].id())
    }

    /// The edit of `source` that saves `text` here.
    pub(super) fn edit(&self, source: &str, text: &str) -> Result<ReviewSourceEdit, EditError> {
        match self {
            Self::Passage(range) => readback_core::add_comment(source, *range, text),
            Self::Document => readback_core::add_document_comment(source, text),
            Self::Reply(item) => readback_core::reply_to_thread(source, *item, text),
            Self::Edit(comment) => readback_core::edit_comment(source, *comment, text),
            Self::Wording(item) => readback_core::accept_with_edits(source, *item, text),
        }
    }

    /// The target carried through an edit of the source; None when it is gone.
    pub(super) fn remap(&self, edit: &ReviewSourceEdit) -> Option<Self> {
        let id = |id: &ReviewId| edit.ids().get(id).copied();
        let offset = |o| edit.map_offset(o);
        Some(match self {
            Self::Passage(range) => Self::Passage(SourceRange {
                from: offset(range.from),
                to: offset(range.to),
            }),
            Self::Document => Self::Document,
            Self::Reply(item) => Self::Reply(id(item)?),
            Self::Edit(comment) => Self::Edit(id(comment)?),
            Self::Wording(item) => Self::Wording(id(item)?),
        })
    }
}

pub(super) enum DraftFeedback {
    Error(String),
    /// The save shortcut brought an offscreen field back for review.
    Revealed,
}

/// The part of the composer the disk notice can preserve or return focus to.
pub(crate) struct UnsavedDraft<'a> {
    pub kind: &'static str,
    pub text: &'a str,
    pub field: Option<egui::Id>,
    pub copied: &'a mut Option<crate::ui::Copied>,
}

pub(super) struct Draft {
    pub target: Target,
    /// Cached while the source is unchanged, so painting never plans edits.
    pub whole_block: Option<usize>,
    pub text: String,
    pub feedback: Option<DraftFeedback>,
    pub copied: Option<crate::ui::Copied>,
    /// The field and viewport on the last draw. A new draft has no editor history.
    pub editor: Option<(egui::Id, egui::Rect)>,
    /// The window's Save shortcut waits for the field's current geometry.
    pub save_requested: bool,
    /// Take keyboard focus on the next frame.
    pub focus: bool,
}

impl Draft {
    /// Whether the draft holds nothing to save.
    pub(super) fn is_blank(&self) -> bool {
        if matches!(self.target, Target::Wording(_)) {
            // An empty replacement deletes the original text.
            return false;
        }
        let text = self.text.trim();
        text.is_empty()
            || (text.ends_with(':')
                && readback_core::is_question(text)
                && readback_core::mark_question(text, false).trim().is_empty())
    }
}

/// What settling the draft during a frame came to.
pub(super) enum Settled {
    /// There was no draft, or a blank one, which is gone.
    Empty,
    /// The edit that saved the draft, which is gone.
    Saved(ReviewSourceEdit),
    /// Core refused the draft, which stays for correction; the reviewer was told.
    Refused,
}

const FINISH_WORDING: &str = "Choose Accept edits or Cancel on the suggestion first.";

/// What the reviewer is told when core refuses a review action.
fn refused(error: &EditError) -> String {
    match error {
        EditError::CommentDelimiter => "Remove `<<}` from your comment, then save again.".into(),
        EditError::AuthorSyntax => {
            "Move the author handle away from the start of your comment, then save again.".into()
        }
        EditError::Diagnostic(d) => format!("Check the review markup on line {}. {error}", d.line),
        _ => format!("Could not save this change. {error}"),
    }
}

impl Review {
    /// A keyboard save of feedback must see the same field as the Save button.
    /// Leave blank drafts and explicit suggestion decisions to the window.
    pub(crate) fn request_feedback_save(&mut self) -> bool {
        if let Some(draft) = &mut self.session.draft
            && !matches!(draft.target, Target::Wording(_))
            && !draft.is_blank()
        {
            draft.save_requested = true;
            return true;
        }
        false
    }

    /// What a reload would displace, for the warning and the recoverable copy.
    pub(crate) fn unsaved_draft(&mut self) -> Option<UnsavedDraft<'_>> {
        let draft = self.session.draft.as_mut().filter(|d| !d.is_blank())?;
        let kind = match draft.target {
            Target::Reply(_) => "reply",
            Target::Edit(_) => "comment edits",
            Target::Wording(_) => "suggested wording",
            Target::Document | Target::Passage(_) => "comment",
        };
        Some(UnsavedDraft {
            kind,
            text: &draft.text,
            field: draft.editor.map(|(id, _)| id),
            copied: &mut draft.copied,
        })
    }

    pub(crate) fn clear_draft(&mut self) {
        self.session.draft = None;
        self.nav.reveal = Some(Reveal::Page);
    }

    /// A comment or reply can be settled by opening Send feedback. Editing a
    /// suggestion always requires an explicit decision in its composer.
    pub(crate) fn drafting_feedback(&self) -> bool {
        self.drafting() && !self.editing_suggestion()
    }

    pub(crate) fn editing_suggestion(&self) -> bool {
        self.session
            .draft
            .as_ref()
            .is_some_and(|d| matches!(d.target, Target::Wording(_)))
    }

    /// Open a draft in place of the last one, which callers settle first. It ends the
    /// gesture that opened it: the selection and the feedback menus go, and a reply or an
    /// edit activates its thread.
    pub(super) fn open_draft(&mut self, target: Target, text: String) {
        self.nav.reveal = Some(Reveal::Rail);
        if let Some(i) = target.thread(&self.session)
            && self.session.active_item() != Some(i)
        {
            self.session.active = Some(Active::thread(i));
        }
        self.session.draft = Some(Draft {
            target,
            whole_block: target.whole_block(&self.session),
            text,
            feedback: None,
            copied: None,
            editor: None,
            save_requested: false,
            focus: true,
        });
        self.session.text_selection.select(None);
        self.feedback.reset();
    }

    /// Take our own edit as the source now. The draft's target carries through it (the
    /// frame's waiting actions do in dispatch, by the edit's ids), and the thread the edit added a comment to becomes
    /// active, or else `keep`'s.
    fn record(&mut self, edit: &ReviewSourceEdit, keep: Option<ReviewId>) {
        let ids = edit.ids();
        let draft = self.session.draft.take();
        self.replace_source(edit.markdown().to_owned());
        let draft = draft.and_then(|d| {
            let target = d.target.remap(edit)?;
            Some(Draft {
                target,
                whole_block: target.whole_block(&self.session),
                ..d
            })
        });
        let kept: HashSet<&ReviewId> = ids.values().collect();
        let added = self
            .session
            .parsed
            .items
            .iter()
            .position(|i| i.comment_ids().any(|c| !kept.contains(&c)));
        self.session.active = added
            .or_else(|| self.session.item_index(*ids.get(&keep?)?))
            .map(Active::thread);
        self.session.draft = draft;
        if self.session.draft.is_none() {
            self.nav.reveal = Some(Reveal::Page);
        }
    }

    /// Validate and write before dismissing the editor. A failed write leaves the
    /// original target, text and undo history intact for the next attempt.
    fn commit_draft(
        &mut self,
        write: impl FnOnce(&str, &str) -> anyhow::Result<()>,
    ) -> anyhow::Result<Option<ReviewSourceEdit>> {
        let Some(draft) = self.session.draft.as_ref().filter(|d| !d.is_blank()) else {
            self.session.draft = None;
            return Ok(None);
        };
        let edit = draft
            .target
            .edit(&self.session.source, &draft.text)
            .map_err(|e| anyhow::anyhow!(refused(&e)))?;
        write(&self.session.source, edit.markdown())?;
        let keep = draft.target.thread_id(&self.session);
        self.session.draft = None;
        self.record(&edit, keep);
        Ok(Some(edit))
    }

    /// A rejected draft keeps its error beside the text until corrected or
    /// discarded. Only errors without a composer need a window notice.
    pub(crate) fn report_error(&mut self, message: String) -> Option<String> {
        if let Some(draft) = &mut self.session.draft {
            draft.feedback = Some(DraftFeedback::Error(message));
            draft.focus = true;
            None
        } else {
            Some(message)
        }
    }

    /// Finish an edit made during a frame: lay the new source out for the rest of the
    /// frame and hand it to the app to save, or tell the reviewer what core refused.
    fn publish(
        &mut self,
        ctx: &Context,
        edit: Result<ReviewSourceEdit, EditError>,
        confirmation: &'static str,
        effects: &mut Vec<Effect>,
    ) -> Option<ReviewSourceEdit> {
        match edit {
            Ok(edit) => {
                self.extend_to_view(ctx);
                effects.push(Effect::Edit {
                    markdown: edit.markdown().to_owned(),
                    confirmation,
                });
                Some(edit)
            }
            Err(e) => {
                if let Some(message) = self.report_error(refused(&e)) {
                    effects.push(Effect::Notice(message));
                }
                None
            }
        }
    }

    /// Apply core's edit of the source during a frame, keeping the active thread active.
    pub(super) fn apply(
        &mut self,
        ctx: &Context,
        edit: Result<ReviewSourceEdit, EditError>,
        confirmation: &'static str,
        effects: &mut Vec<Effect>,
    ) -> Option<ReviewSourceEdit> {
        let keep = self
            .session
            .active_item()
            .map(|i| self.session.parsed.items[i].id());
        let edit = edit.inspect(|edit| self.record(edit, keep));
        self.publish(ctx, edit, confirmation, effects)
    }

    /// Saving a comment writes the file. Delivery is a separate action.
    pub(crate) fn save_confirmation(&self) -> &'static str {
        let Some(draft) = self.session.draft.as_ref().filter(|d| !d.is_blank()) else {
            return "File saved.";
        };
        match draft.target {
            Target::Reply(_) => "Reply saved to file. Use Send feedback to share.",
            Target::Edit(_) => "Comment updated in file.",
            Target::Wording(_) => "Suggestion accepted with edits. File saved.",
            Target::Document | Target::Passage(_) => {
                "Comment saved to file. Use Send feedback to share."
            }
        }
    }

    /// Settle the open draft during a frame, before another gesture: drop a blank one or
    /// save it.
    pub(super) fn settle_draft(
        &mut self,
        ctx: &Context,
        effects: &mut Vec<Effect>,
        save: Option<&mut FeedbackSave<'_>>,
    ) -> Settled {
        if self.editing_suggestion() {
            self.report_error(FINISH_WORDING.into());
            return Settled::Refused;
        }
        self.publish_draft(ctx, effects, save, self.save_confirmation())
    }

    fn publish_draft(
        &mut self,
        ctx: &Context,
        effects: &mut Vec<Effect>,
        mut save: Option<&mut FeedbackSave<'_>>,
        confirmation: &'static str,
    ) -> Settled {
        let result = self.commit_draft(|source, markdown| match &mut save {
            Some(save) => (save.write)(source, markdown),
            None => Ok(()),
        });
        let edit = match result {
            Ok(Some(edit)) => edit,
            Ok(None) => return Settled::Empty,
            Err(error) => {
                self.report_error(format!("{error:#}"));
                return Settled::Refused;
            }
        };
        self.extend_to_view(ctx);
        if let Some(save) = save {
            save.confirmation = Some(confirmation);
        } else {
            effects.push(Effect::Edit {
                markdown: edit.markdown().to_owned(),
                confirmation,
            });
        }
        Settled::Saved(edit)
    }

    /// Save the open draft and return to the document. Blank text saves nothing and
    /// leaves the draft open; a refused draft stays for correction. Returns the edit.
    pub(super) fn save_draft(
        &mut self,
        ctx: &Context,
        effects: &mut Vec<Effect>,
        save: Option<&mut FeedbackSave<'_>>,
        confirmation: &'static str,
    ) -> Option<ReviewSourceEdit> {
        if self.session.draft.as_ref().is_none_or(Draft::is_blank) {
            return None;
        }
        // Accept edits is a suggestion decision, with the same reconciliation
        // path as Accept and Reject.
        let save = save.filter(|_| !self.editing_suggestion());
        let Settled::Saved(edit) = self.publish_draft(ctx, effects, save, confirmation) else {
            return None;
        };
        return_to_document(ctx);
        Some(edit)
    }

    pub(crate) fn settle_with(
        &mut self,
        write: impl FnOnce(&str, &str) -> anyhow::Result<()>,
    ) -> anyhow::Result<Option<ReviewSourceEdit>> {
        if self.editing_suggestion() {
            anyhow::bail!(FINISH_WORDING);
        }
        self.commit_draft(write)
    }
}

//! A tab's saved feedback preview and delivery to the clipboard or a waiting review.
use super::Tab;
use crate::document::{SaveState, Write};
use anyhow::{Context, ensure};
use readback_backend::{
    files,
    reviews::{ReviewBroker, ReviewOutcome},
};
use readback_core::{ApprovalBlocker, WaitsOn, feedback_message};

/// A document's feedback at one version.
#[derive(Debug)]
pub(crate) struct Feedback {
    pub(crate) message: String,
    pub(crate) pending: usize,
    pub(crate) approval_blocker: Option<ApprovalBlocker>,
    pub(crate) unanswered_questions: usize,
}

pub(crate) enum Action {
    Copy,
    Send,
    Approve,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    /// The message is on the clipboard.
    Copied,
    /// The waiting session received the feedback.
    Sent,
    /// The waiting session received the approval.
    Approved,
    CopyFailed,
    SendFailed,
    /// The session stopped waiting before the send.
    NoSession,
}

/// What the document looked like when the message preview was taken; any change makes it stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    revision: u64,
    state: SaveState,
}

impl Seen {
    fn of(tab: &Tab) -> Self {
        Self {
            revision: tab.doc.revision(),
            state: tab.doc.state(),
        }
    }
}

/// The message preview, and the document as it was when the preview was taken.
#[derive(Debug, Default)]
enum Load {
    #[default]
    Empty,
    Ready {
        feedback: Feedback,
        /// The version on disk the message is for.
        version: String,
        seen: Seen,
    },
    Error {
        error: anyhow::Error,
        seen: Seen,
    },
}

impl Load {
    /// Save the draft, then take the message for the version it saved as.
    fn of(tab: &mut Tab) -> Self {
        if !tab.doc.can_save() {
            return Self::Empty;
        }
        let ready = tab
            .save(Write::IfUnchanged)
            .context("Could not save the document before preparing feedback")
            .and_then(|()| {
                let snapshot = files::read_document(tab.doc.path())?;
                ensure!(
                    snapshot.version == tab.doc.version(),
                    "Markdown file changed on disk."
                );
                // Edit can be ahead of Review. Share the saved revision's parse
                // with question navigation and the next handoff comparison.
                let revision = tab.doc.revision();
                tab.parse.poll(revision);
                let document = match tab.parse.parsed(revision) {
                    Some(parsed) => parsed,
                    None => tab.parse.parse_inline(revision, &snapshot.content),
                };
                let feedback = Feedback {
                    message: feedback_message(document, &snapshot.path),
                    pending: document.waiting_on(WaitsOn::Agent).count(),
                    approval_blocker: document.approval_blocker(),
                    unanswered_questions: document.unanswered_questions(),
                };
                if feedback.approval_blocker.is_none() && feedback.unanswered_questions > 0 {
                    tab.sync_review();
                }
                Ok((feedback, snapshot.version))
            });
        let seen = Seen::of(tab);
        match ready {
            Ok((feedback, version)) => Self::Ready {
                feedback,
                version,
                seen,
            },
            Err(error) => Self::Error { error, seen },
        }
    }

    fn seen(&self) -> Option<Seen> {
        match self {
            Self::Empty => None,
            Self::Ready { seen, .. } | Self::Error { seen, .. } => Some(*seen),
        }
    }
}

/// The popover's state for one document.
#[derive(Debug, Default)]
pub(crate) struct SendFeedback {
    load: Load,
    phase: Phase,
}

impl SendFeedback {
    pub(crate) fn prepare(tab: &mut Tab) -> Self {
        Self {
            load: Load::of(tab),
            phase: Phase::Idle,
        }
    }

    pub(crate) fn is_stale(&self, tab: &Tab) -> bool {
        self.load.seen().is_some_and(|s| s != Seen::of(tab))
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn preview(&self) -> Option<&Feedback> {
        match &self.load {
            Load::Ready { feedback, .. } => Some(feedback),
            _ => None,
        }
    }

    pub(crate) fn error(&self) -> Option<&anyhow::Error> {
        match &self.load {
            Load::Error { error, .. } => Some(error),
            _ => None,
        }
    }

    /// Reuse the preview only if saving left the tab unchanged and the file still
    /// holds the previewed version. A disk change can precede its notification.
    fn current(&mut self, tab: &mut Tab) -> Option<&Feedback> {
        let Load::Ready { version, seen, .. } = &self.load else {
            return None;
        };
        let current = tab.save(Write::IfUnchanged).is_ok()
            && Seen::of(tab) == *seen
            && files::read_document(tab.doc.path())
                .is_ok_and(|snapshot| snapshot.version == *version);
        if !current {
            self.load = Load::Empty;
        }
        self.preview()
    }

    /// Every delivery revalidates the same saved preview. Only a successful
    /// handoff replaces the comparison. A failed delivery leaves it intact.
    pub(crate) fn deliver(
        &mut self,
        ctx: &egui::Context,
        tab: &mut Tab,
        reviews: &ReviewBroker,
        action: Action,
    ) {
        let Some(feedback) = self.current(tab) else {
            self.phase = match action {
                Action::Copy => Phase::CopyFailed,
                Action::Send | Action::Approve => Phase::SendFailed,
            };
            return;
        };
        let resolve = |outcome, success| {
            if reviews.resolve(tab.doc.path(), outcome) {
                success
            } else {
                Phase::NoSession
            }
        };
        self.phase = match action {
            Action::Copy => {
                ctx.copy_text(feedback.message.clone());
                Phase::Copied
            }
            Action::Send if feedback.pending > 0 => resolve(ReviewOutcome::Sent, Phase::Sent),
            Action::Approve if feedback.approval_blocker.is_none() => resolve(
                ReviewOutcome::Approved {
                    unanswered_questions: feedback.unanswered_questions,
                },
                Phase::Approved,
            ),
            Action::Send | Action::Approve => Phase::SendFailed,
        };
        match self.phase {
            Phase::Copied | Phase::Sent => tab.start_round(),
            Phase::Approved => tab.round = None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{change::Change, document::Document};

    #[test]
    fn feedback_uses_the_saved_text_when_the_editor_is_ahead_of_review() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.md");
        std::fs::write(&path, "Date {>>Old note.<<}").unwrap();
        let mut tab = Tab::new(Document::open(&path).unwrap());
        tab.sync_review();
        let edited = "Date {>>New note.<<}\n\nTime {>>Another note.<<}";
        let change = Change::diff(tab.doc.text(), edited).unwrap();
        assert!(tab.doc.apply(&change));
        let feedback = SendFeedback::prepare(&mut tab);
        let preview = feedback.preview().unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(saved, edited);
        assert_eq!(preview.pending, 2);
        assert_eq!(
            preview.message,
            feedback_message(&readback_core::review_document(&saved), tab.doc.path())
        );

        std::fs::write(&path, "Changed before the watcher notified the tab.").unwrap();
        let stale = SendFeedback::prepare(&mut tab);
        assert!(stale.preview().is_none());
        assert!(stale.error().is_some());
    }

    #[test]
    fn copying_rechecks_disk_before_a_change_notification_arrives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.md");
        std::fs::write(&path, "Date {>>Check this date.<<}").unwrap();
        let mut tab = Tab::new(Document::open(&path).unwrap());
        let mut feedback = SendFeedback::prepare(&mut tab);
        assert!(feedback.preview().is_some());

        std::fs::write(&path, "Date {>>Check this time.<<}").unwrap();
        assert!(!feedback.is_stale(&tab));
        feedback.deliver(
            &egui::Context::default(),
            &mut tab,
            &ReviewBroker::default(),
            Action::Copy,
        );
        assert_eq!(feedback.phase(), Phase::CopyFailed);
        assert!(feedback.preview().is_none());
        assert!(tab.changes_since_handoff().is_none());
    }

    #[test]
    fn sending_without_a_waiter_keeps_the_preview_for_copying() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.md");
        std::fs::write(&path, "Date {>>Check this date.<<}").unwrap();
        let mut tab = Tab::new(Document::open(&path).unwrap());
        let mut feedback = SendFeedback::prepare(&mut tab);
        let reviews = ReviewBroker::default();
        let ctx = egui::Context::default();

        feedback.deliver(&ctx, &mut tab, &reviews, Action::Send);
        assert_eq!(feedback.phase(), Phase::NoSession);
        assert!(tab.changes_since_handoff().is_none());
        assert!(
            feedback
                .preview()
                .unwrap()
                .message
                .contains("Check this date.")
        );

        feedback.deliver(&ctx, &mut tab, &reviews, Action::Copy);
        assert_eq!(feedback.phase(), Phase::Copied);
        assert!(tab.changes_since_handoff().is_some());
    }
}

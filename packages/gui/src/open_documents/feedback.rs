//! A tab's saved feedback preview and delivery to the clipboard or a waiting review.
use super::Tab;
use crate::document::{SaveState, Write};
use anyhow::Context;
use readback_backend::{
    files::{self, Feedback},
    reviews::{ReviewBroker, ReviewOutcome},
};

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
                let version = tab.doc.version().to_owned();
                let feedback = feedback(tab, &version)?;
                // Edit can be ahead of Review's parse. Use the saved revision
                // for both the questions and their navigation targets.
                if feedback.approval_blocker.is_none() && feedback.unanswered_questions > 0 {
                    tab.sync_review();
                }
                Ok((feedback, version))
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

/// The feedback for the document as it is at `version`.
fn feedback(tab: &Tab, version: &str) -> anyhow::Result<Feedback> {
    files::review_feedback(tab.doc.path(), version)?
        .ok_or_else(|| anyhow::anyhow!("Markdown file changed on disk."))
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

    /// Save Review's comment draft, then the feedback, if that left the document as the
    /// message preview showed it and the file still holds its version; otherwise the
    /// message preview is dropped until it is refreshed.
    fn current(&mut self, tab: &mut Tab) -> Option<Feedback> {
        let Load::Ready { version, seen, .. } = &self.load else {
            return None;
        };
        let current = tab
            .save(Write::IfUnchanged)
            .ok()
            .filter(|()| Seen::of(tab) == *seen)
            .and_then(|()| feedback(tab, version).ok());
        if current.is_none() {
            // Phase::CopyFailed / Phase::SendFailed already instructs the reviewer to refresh.
            self.load = Load::Empty;
        }
        current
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
                ctx.copy_text(feedback.message);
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
    use crate::document::Document;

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

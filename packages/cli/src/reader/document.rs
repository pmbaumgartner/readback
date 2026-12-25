//! Versioned operations on the open Markdown document. Keep the previous
//! content until a save succeeds or a different revision is loaded.
use super::{Decision, DiskState, Notice, Reader, buffer::Input, images};
use anyhow::{Result, bail};
use readback_backend::files::{self, DocumentSnapshot, SaveIntent, SaveResult};
use readback_core::{
    CommentOn, CommentTarget, FeedbackPreview, ReviewDocument, ReviewSourceEdit,
    SuggestionDecision, TaskMarker, add_comment, decide_suggestion, delete_comment,
    feedback_preview, mark_question, reply_to_thread, review_document,
};
use std::{cell::OnceCell, collections::HashSet};

/// Proposed content of the file and its parse. The fields are private so the two
/// can't disagree between validating an edit and writing it.
pub(super) struct ParsedText {
    text: String,
    doc: ReviewDocument,
}

impl ParsedText {
    pub(super) fn new(text: String) -> Self {
        let doc = review_document(&text);
        Self { text, doc }
    }

    pub(super) fn doc(&self) -> &ReviewDocument {
        &self.doc
    }
}

/// Only this module classifies a write. Task undo and paragraph conflicts
/// depend on the operation that produced the Markdown.
enum Change {
    Paragraph(Box<ParsedText>),
    Review(ReviewSourceEdit),
    Task(String),
    Undo,
}

/// The open revision of the file. The fields are private so that sibling modules
/// can't change the version a save checks against, or let the parse and undo
/// drift from the content.
pub(super) struct Revision {
    snapshot: DocumentSnapshot,
    doc: ReviewDocument,
    undo: Option<Undo>,
    feedback: OnceCell<FeedbackPreview>,
}

impl Revision {
    pub(super) fn new(snapshot: DocumentSnapshot) -> Self {
        let doc = review_document(&snapshot.content);
        Self {
            snapshot,
            doc,
            undo: None,
            feedback: OnceCell::new(),
        }
    }

    /// Keep the logical lines across resizes. Copy uses the same lines without wrapping.
    pub(super) fn feedback(&self) -> &FeedbackPreview {
        self.feedback
            .get_or_init(|| feedback_preview(&self.doc, &self.snapshot.path))
    }

    pub(super) fn snapshot(&self) -> &DocumentSnapshot {
        &self.snapshot
    }

    pub(super) fn doc(&self) -> &ReviewDocument {
        &self.doc
    }
}

struct Undo {
    content: String,
    task: bool,
}

pub(super) struct ReviewDraft {
    pub input: Input,
    pub question: bool,
    pub passage: String,
    pub anchor: DraftAnchor,
}

/// The exact Markdown of the block or the original thread. A duplicate in
/// either revision needs confirmation, even if only one copy remains.
pub(super) enum DraftAnchor {
    Passage(Option<String>),
    Reply(Option<String>),
}

fn unique(mut matches: impl Iterator<Item = usize>) -> Option<usize> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

impl Reader {
    pub(super) fn block_markdown(&self, id: usize) -> &str {
        let block = &self.revision.doc.blocks[id];
        &self.revision.snapshot.content[block.from..block.to]
    }

    fn unique_block(&self, source: &str) -> Option<usize> {
        unique((0..self.revision.doc.blocks.len()).filter(|&id| self.block_markdown(id) == source))
    }

    pub(super) fn same_passage(&self, source: &str) -> bool {
        self.page.blocks[self.place.point.block]
            .origin
            .target()
            .is_some_and(|id| self.unique_block(source) == Some(id))
            && matches!(self.block_target(), Ok(CommentTarget::Passage(_)))
    }

    // Item numbers change on reload. Allow new messages after the original thread.
    pub(super) fn matching_reply(&self, passage: &str, thread: &str) -> Option<usize> {
        unique(
            self.revision
                .doc
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    (self.revision.snapshot.content[item.offset..item.end_offset]
                        .starts_with(thread)
                        && self.page.blocks[self.page.notes[i]].text == passage)
                        .then_some(i)
                }),
        )
    }

    // 'c' on an entire highlighted paragraph can also be a reply.
    pub(super) fn block_reply(&self) -> Result<Option<usize>> {
        match self.block_target()? {
            CommentTarget::Reply(id) => Ok(self
                .revision
                .doc
                .items
                .iter()
                .position(|item| item.id() == id)),
            CommentTarget::Passage(_) => Ok(None),
        }
    }

    pub(super) fn keep_draft(&mut self, reply: Option<usize>, question: bool) {
        if self.input.text.trim().is_empty() {
            return;
        }
        let reply = reply.or_else(|| self.block_reply().ok().flatten());
        let block = reply.map_or(self.place.point.block, |i| self.page.notes[i]);
        let passage = self.page.blocks[block].text.clone();
        let anchor = if let Some(i) = reply {
            let item = &self.revision.doc.items[i];
            let thread = &self.revision.snapshot.content[item.offset..item.end_offset];
            DraftAnchor::Reply(
                (self.matching_reply(&passage, thread) == Some(i)).then(|| thread.to_owned()),
            )
        } else {
            DraftAnchor::Passage(self.page.blocks[block].origin.target().and_then(|id| {
                let source = self.block_markdown(id);
                (self.unique_block(source) == Some(id)).then(|| source.to_owned())
            }))
        };
        self.draft = Some(ReviewDraft {
            input: std::mem::take(&mut self.input),
            question,
            passage,
            anchor,
        });
    }

    fn replace_document(&mut self, doc: ReviewDocument) {
        // With no suggestions left, neither the menu nor 'p' offers a way
        // out of the read-only preview. Restore task controls immediately.
        if self.side == readback_core::Projection::Proposed && doc.summary().suggestions == 0 {
            self.side = readback_core::Projection::Original;
        }
        self.revision.feedback.take();
        self.revision.doc = doc;
        self.layout(self.page.width);
    }

    pub(super) fn reload(&mut self) -> Result<()> {
        // Consume the notification even on error. A failed read must not
        // trigger another attempt on every turn of the event loop.
        self.disk = DiskState::Current;
        let latest = files::read_document(&self.revision.snapshot.path)?;
        self.images = images::Assets::new(&self.revision.snapshot.path);
        if latest.version == self.revision.snapshot.version {
            self.layout(self.page.width);
            return Ok(());
        }
        let doc = review_document(&latest.content);
        let previous: HashSet<_> = self
            .revision
            .doc
            .items
            .iter()
            .map(|i| &self.revision.snapshot.content[i.offset..i.end_offset])
            .collect();
        self.first_change = doc
            .items
            .iter()
            .position(|i| !previous.contains(&latest.content[i.offset..i.end_offset]));
        self.notice = if self.draft.is_some() {
            // Let the persistent draft hint adapt to the pane width.
            Notice::None
        } else if self.first_change.is_some() {
            Notice::Info("Updated · . review")
        } else {
            Notice::Info("Reloaded")
        };
        self.revision.undo = None;
        self.canceled = None;
        self.reviewed = None;
        self.revision.snapshot = latest;
        self.replace_document(doc);
        Ok(())
    }

    pub(super) fn save_task(&mut self, marker: TaskMarker) -> Result<()> {
        let Some(text) = marker.toggle(&self.revision.snapshot.content) else {
            bail!("Task changed · R reload");
        };
        self.commit(Change::Task(text))
    }

    pub(super) fn save_paragraph(&mut self, next: ParsedText) -> Result<()> {
        self.commit(Change::Paragraph(Box::new(next)))
    }

    pub(super) fn undo(&mut self) -> Result<()> {
        self.commit(Change::Undo)
    }

    fn commit(&mut self, change: Change) -> Result<()> {
        let text = match &change {
            Change::Paragraph(next) => &next.text,
            Change::Review(edit) => edit.markdown(),
            Change::Task(text) => text,
            Change::Undo => {
                let Some(undo) = &self.revision.undo else {
                    self.notice = Notice::Info("Nothing to undo");
                    return Ok(());
                };
                if undo.task && self.side == readback_core::Projection::Proposed {
                    self.notice = Notice::ShowOriginal;
                    return Ok(());
                }
                &undo.content
            }
        };
        let save = files::write_document(
            &self.revision.snapshot.path,
            text,
            SaveIntent::IfVersion(&self.revision.snapshot.version),
        )?;
        let SaveResult::Saved { snapshot } = save else {
            self.disk = DiskState::Conflict;
            if matches!(change, Change::Paragraph(_)) {
                bail!(Notice::EDIT_CONFLICT)
            }
            bail!("File changed · Esc to reload")
        };
        let undo = matches!(change, Change::Undo);
        let task = matches!(change, Change::Task(_));
        let doc = match change {
            Change::Paragraph(next) => next.doc,
            _ => review_document(&snapshot.content),
        };
        let previous = std::mem::replace(&mut self.revision.snapshot, snapshot);
        self.revision.undo = (!undo).then_some(Undo {
            content: previous.content,
            task,
        });
        self.disk = DiskState::Current;
        self.close();
        self.first_change = None;
        self.reviewed = None;
        self.replace_document(doc);
        self.notice = if undo { Notice::Undone } else { Notice::Saved };
        Ok(())
    }

    pub(super) fn feedback_for_copy(&mut self) -> Result<String> {
        let snapshot = &self.revision.snapshot;
        if files::read_document(&snapshot.path)?.version != snapshot.version {
            self.disk = DiskState::Conflict;
            bail!("File changed · Esc to reload")
        }
        if self.page.summary.waiting_on_agent == 0 {
            bail!("No pending feedback")
        }
        Ok(self.revision.feedback().lines.join("\n"))
    }

    pub(super) fn block_target(&self) -> Result<CommentTarget> {
        let Some(id) = self.page.blocks[self.place.point.block].origin.target() else {
            bail!("No passage selected")
        };
        Ok(self
            .revision
            .doc
            .comment_target(&self.revision.snapshot.content, CommentOn::Block(id))?)
    }

    pub(super) fn comment(&mut self, item: Option<usize>, question: bool) -> Result<()> {
        let text = self.input.text.trim();
        if text.is_empty() {
            bail!("Type a comment or press Esc")
        }
        let marked;
        let text = if question {
            marked = mark_question(text, true);
            &marked
        } else {
            text
        };
        let source = &self.revision.snapshot.content;
        let target = if let Some(i) = item {
            CommentTarget::Reply(self.revision.doc.items[i].id())
        } else {
            self.block_target()?
        };
        let (edit, reply) = match target {
            CommentTarget::Passage(range) => (add_comment(source, range, text)?, None),
            CommentTarget::Reply(id) => (
                reply_to_thread(source, id, text)?,
                item.or_else(|| {
                    self.revision
                        .doc
                        .items
                        .iter()
                        .position(|item| item.id() == id)
                }),
            ),
        };
        self.commit(Change::Review(edit))?;
        self.reviewed = reply.map(|i| i..i + 1);
        self.notice = Notice::FeedbackSaved;
        Ok(())
    }

    pub(super) fn decide(&mut self, i: usize, decision: Decision) -> Result<()> {
        let source = &self.revision.snapshot.content;
        let id = self.revision.doc.items[i].id();
        let edit = match decision {
            Decision::Accept => decide_suggestion(source, id, SuggestionDecision::Accept),
            Decision::Reject => decide_suggestion(source, id, SuggestionDecision::Reject),
            // A comment item's id names its root. Removing it also removes
            // the replies and unwraps the highlighted passage.
            Decision::Resolve => delete_comment(source, id),
        }?;
        self.commit(Change::Review(edit))?;
        self.reviewed = Some(i..i);
        if decision == Decision::Resolve {
            self.notice = Notice::ThreadResolved;
        }
        Ok(())
    }
}

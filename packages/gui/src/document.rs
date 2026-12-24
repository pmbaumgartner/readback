//! One open file: its draft, the snapshot on disk it was based on, and the rules for
//! saving it. Autosave waits for a pause in typing, writes only if the file is still
//! the version the draft came from, and stops when the disk changes underneath it.
pub use crate::change::HistoryStep;
use crate::change::{Change, Changes};
use anyhow::{Context, Result, anyhow, bail};
use readback_backend::{
    events::FileEvent,
    files::{self, DocumentSnapshot, SaveIntent, SaveResult},
    paths::DocumentPath,
};
use readback_core::TaskMarker;
use std::{path::Path, time::Duration};

/// Unsaved changes are written once edits pause this long, by the app's clock.
pub const AUTOSAVE_AFTER: Duration = Duration::from_millis(500);

/// A pending autosave is due at a time on the app's clock, in seconds.
#[derive(Clone, Debug, PartialEq)]
enum SyncState {
    Ready { due: Option<f64> },
    Failed(String),
    Changed,
    Conflict,
    Paused,
}

/// Where the draft stands against the file on disk. A disk change outranks a failed
/// save, which outranks a save about to happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    /// Waiting for a pause before writing.
    Saving,
    /// The last write failed.
    Failed,
    /// The file changed on disk, or was removed, while the draft differed.
    Changed,
    /// A save found the file changed since the draft's version.
    Conflict,
    /// The reviewer chose to keep editing without autosave.
    Paused,
}

impl SaveState {
    /// Whether the disk changed under the draft: nothing saves until the reviewer decides.
    pub fn disk_changed(self) -> bool {
        matches!(self, Self::Changed | Self::Conflict | Self::Paused)
    }

    /// Whether the reviewer must act before the draft saves again.
    pub(crate) fn needs_attention(self) -> bool {
        matches!(self, Self::Failed | Self::Changed | Self::Conflict)
    }
}

/// How a save treats the file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// Only while the disk still holds the version the draft is based on.
    IfUnchanged,
    /// Over whatever the disk holds.
    Overwrite,
}

/// Who changed the draft through [`Document::edit`], which decides what happens to
/// Review's undo history. Source edits come through [`Document::apply`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Review,
    History,
}

/// Like the gesture that created it, a task history step only takes effect
/// after its write succeeds. A failed tap can never become an autosave.
enum ReviewChange {
    Task(Change),
    Feedback(Change),
}

pub struct Document {
    path: DocumentPath,
    /// The snapshot on disk the draft is based on.
    base: DocumentSnapshot,
    /// The open file's current Markdown text in memory, once any settled composer drafts
    /// or source edits have been applied.
    draft: String,
    dirty: bool,
    /// Increases with every change to the draft.
    revision: u64,
    /// Last revision taken from another writer, excluding our saves and undo.
    disk_revision: u64,
    sync: SyncState,
    /// The app's clock at the last tick, which an edit's autosave counts from.
    now: f64,
    /// The changes of successful Review actions, independent of Edit's history.
    history: Changes<ReviewChange>,
    history_reason: &'static str,
}

const NO_HISTORY: &str = "No Review action to undo or redo.";
const CLEARED_BY_EDIT: &str = "Review history was cleared by Markdown source edits.";
const CLEARED_BY_DISK: &str = "Review history was cleared by an external disk change.";

impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        let path = DocumentPath::resolve(path)
            .with_context(|| format!("Could not open {}", path.display()))?;
        let snapshot = files::read_document(&path)?;
        Ok(Self {
            path,
            draft: snapshot.content.clone(),
            base: snapshot,
            dirty: false,
            revision: 0,
            disk_revision: 0,
            sync: SyncState::Ready { due: None },
            now: 0.0,
            history: Changes::default(),
            history_reason: NO_HISTORY,
        })
    }

    /// The canonical path the document saves to.
    pub fn path(&self) -> &DocumentPath {
        &self.path
    }
    pub fn text(&self) -> &str {
        &self.draft
    }
    /// The version on disk the draft is based on.
    pub fn version(&self) -> &str {
        &self.base.version
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// A parse can skip revisions, including one that took new text from disk.
    pub(crate) fn adopted_from_disk_since(&self, revision: u64) -> bool {
        self.disk_revision > revision
    }
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    pub fn state(&self) -> SaveState {
        match &self.sync {
            SyncState::Changed => SaveState::Changed,
            SyncState::Conflict => SaveState::Conflict,
            SyncState::Paused => SaveState::Paused,
            SyncState::Failed(_) => SaveState::Failed,
            SyncState::Ready { .. } if self.dirty => SaveState::Saving,
            SyncState::Ready { .. } => SaveState::Saved,
        }
    }

    /// Why the last save failed, while it stands.
    pub fn failure(&self) -> Option<&str> {
        match &self.sync {
            SyncState::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// Whether the draft can save: the last save did not fail and the disk agrees.
    pub fn can_save(&self) -> bool {
        matches!(self.state(), SaveState::Saved | SaveState::Saving)
    }

    /// When the pending autosave is due, for scheduling a repaint.
    pub fn due(&self) -> Option<f64> {
        match self.sync {
            SyncState::Ready { due } => due,
            _ => None,
        }
    }

    fn invalidate_history(&mut self, reason: &'static str) {
        self.history.clear();
        self.history_reason = reason;
    }

    fn changed(&mut self) {
        self.revision += 1;
        self.dirty = self.draft != self.base.content;
    }

    /// Replace the draft with a Review action's result, which joins Review's history, or
    /// with a step through that history.
    pub fn edit(&mut self, content: String, origin: Origin) {
        if content == self.draft {
            return;
        }
        if origin == Origin::Review
            && let Some(change) = Change::diff(&self.draft, &content)
        {
            self.history.record(ReviewChange::Feedback(change));
            self.history_reason = NO_HISTORY;
        }
        self.draft = content;
        self.edited();
    }

    /// Make a source edit, which clears Review's history. False, changing nothing, when the
    /// draft does not hold the removed text where the change expects it.
    pub(crate) fn apply(&mut self, change: &Change) -> bool {
        let range = change.at..change.at + change.removed.len();
        if self.draft.get(range.clone()) != Some(change.removed.as_str()) {
            return false;
        }
        if change.removed != change.inserted {
            self.invalidate_history(CLEARED_BY_EDIT);
            self.draft.replace_range(range, &change.inserted);
            self.edited();
        }
        true
    }

    /// After a change to the draft: a new revision, and an autosave once edits pause.
    fn edited(&mut self) {
        self.changed();
        if self.follows_disk() {
            self.sync = SyncState::Ready {
                due: self.dirty.then(|| self.now + AUTOSAVE_AFTER.as_secs_f64()),
            };
        }
    }

    /// Take the time `now` on the app's clock, and write the draft if an autosave is due.
    pub fn tick(&mut self, now: f64) {
        self.now = now;
        if self.due().is_some_and(|d| now >= d) {
            let _ = self.flush();
        }
    }

    /// Write the draft now, or report why it could not be saved.
    pub fn save(&mut self, write: Write) -> Result<()> {
        match write {
            Write::IfUnchanged => self.flush(),
            // Overwrite never conflicts, so any error is the write's.
            Write::Overwrite => self.write(SaveIntent::Overwrite).map_err(|e| {
                self.fail(e.context(
                    "Could not overwrite the disk file, but your draft is still available",
                ))
            }),
        }
    }

    /// Only publish a comment to the document and its undo history once the file
    /// contains it. On failure the composer still owns the text, including on retry.
    pub(crate) fn save_feedback(
        &mut self,
        source: &str,
        markdown: &str,
        write: Write,
    ) -> Result<()> {
        if source != self.text() {
            bail!("The document changed. Copy your draft before reloading.");
        }
        // Stage only for the synchronous save. A failed composer write must
        // never turn into a pending autosave of the proposed thread.
        let previous = std::mem::replace(&mut self.draft, markdown.to_owned());
        let dirty = std::mem::replace(&mut self.dirty, true);
        let sync = self.sync.clone();
        let result = self.save(write);
        let proposed = std::mem::replace(&mut self.draft, previous);
        if let Err(error) = result {
            self.dirty = dirty;
            if write == Write::IfUnchanged && self.state().disk_changed() {
                bail!("Draft not saved. Check the file change above.");
            }
            self.sync = sync;
            if write != Write::IfUnchanged {
                return Err(error);
            }
            return Err(error.context("Draft not saved. Copy your text or try saving again"));
        }
        self.edit(proposed, Origin::Review);
        Ok(())
    }

    /// A task tap is a single conditional write. It must never leave a
    /// pending draft to be retried after a conflict or an I/O failure.
    pub(crate) fn toggle_task(&mut self, marker: TaskMarker) -> Result<()> {
        let next = marker
            .toggle(&self.draft)
            .context("The task has changed. Reload the file.")?;
        let change = Change::diff(&self.draft, &next).context("The task did not change.")?;
        self.save_task(next)?;
        self.history.record(ReviewChange::Task(change));
        self.history_reason = NO_HISTORY;
        Ok(())
    }

    fn save_task(&mut self, next: String) -> Result<()> {
        if self.state() != SaveState::Saved {
            bail!("Save your draft or reload the file before changing tasks.");
        }
        match files::write_document(&self.path, &next, SaveIntent::IfVersion(self.version()))? {
            SaveResult::Saved { snapshot } => {
                self.base = snapshot;
                self.draft = next;
                self.changed();
                Ok(())
            }
            SaveResult::Conflict { .. } => {
                self.set_disk(SyncState::Changed);
                bail!("The file changed on disk. Reload it to review the latest tasks.");
            }
        }
    }

    /// Write the draft if the disk still holds the version it was based on.
    fn flush(&mut self) -> Result<()> {
        if !self.follows_disk() {
            bail!("The file changed on disk");
        }
        if !self.dirty {
            self.sync = SyncState::Ready { due: None };
            return Ok(());
        }
        let version = self.base.version.clone();
        self.write(SaveIntent::IfVersion(&version)).map_err(|e| {
            if self.sync == SyncState::Conflict {
                e
            } else {
                self.fail(e)
            }
        })
    }

    fn write(&mut self, intent: SaveIntent) -> Result<()> {
        if let SyncState::Ready { due } = &mut self.sync {
            *due = None;
        }
        match files::write_document(&self.path, &self.draft, intent) {
            Ok(SaveResult::Saved { snapshot }) => {
                self.base = snapshot;
                self.dirty = self.draft != self.base.content;
                self.set_disk(SyncState::Ready { due: None });
                Ok(())
            }
            Ok(SaveResult::Conflict { .. }) => {
                self.set_disk(SyncState::Conflict);
                Err(anyhow!(
                    "The file changed on disk before your changes were saved."
                ))
            }
            Err(e) => Err(e),
        }
    }

    /// Whether the document follows the disk: no disk change waits on the reviewer.
    fn follows_disk(&self) -> bool {
        matches!(self.sync, SyncState::Ready { .. } | SyncState::Failed(_))
    }

    /// Record why an action failed, for the reviewer.
    fn fail(&mut self, error: anyhow::Error) -> anyhow::Error {
        if self.follows_disk() {
            self.sync = SyncState::Failed(format!("{error:#}"));
        }
        error
    }

    fn set_disk(&mut self, state: SyncState) {
        if !matches!(state, SyncState::Ready { .. }) {
            self.invalidate_history(CLEARED_BY_DISK);
        }
        self.sync = state;
    }

    /// Keep editing after a disk change, with autosave paused.
    pub fn pause(&mut self) {
        self.set_disk(SyncState::Paused);
    }

    fn adopt(&mut self, snapshot: DocumentSnapshot) {
        self.sync = SyncState::Ready { due: None };
        self.draft.clone_from(&snapshot.content);
        self.base = snapshot;
        self.changed();
        self.disk_revision = self.revision;
    }

    /// Bring the document up to date with a change on disk: take it when there is no
    /// unsaved draft, here or `held` elsewhere (a comment draft written against this
    /// text), otherwise mark the disk changed and let the reviewer decide. Returns whether
    /// the text changed.
    pub fn on_disk(&mut self, event: &FileEvent, held: bool) -> bool {
        if self.sync == SyncState::Paused {
            return false;
        }
        if event.version.as_deref() == Some(self.base.version.as_str()) {
            return false;
        }
        if event.version.is_none() {
            self.set_disk(SyncState::Changed);
            return false;
        }
        let Ok(current) = files::read_document(&self.path) else {
            self.set_disk(SyncState::Changed);
            return false;
        };
        if current.version == self.base.version {
            return false;
        }
        if self.dirty || held {
            self.set_disk(SyncState::Changed);
            return false;
        }
        if !self.follows_disk() {
            return false;
        }
        self.invalidate_history(CLEARED_BY_DISK);
        self.adopt(current);
        true
    }

    /// Take the file on disk, discarding the draft.
    pub fn reload(&mut self) -> Result<()> {
        let snapshot = files::read_document(&self.path).map_err(|e| {
            self.fail(e.context("Could not reload from disk, but your draft is still available"))
        })?;
        self.invalidate_history("Review history was cleared by reloading the document.");
        self.adopt(snapshot);
        Ok(())
    }

    /// Undo or redo the last Review action, saving the result.
    pub fn step_history(&mut self, step: HistoryStep) -> Result<()> {
        const UNAVAILABLE: &str = "Review history is unavailable until the document is saved and disk changes are reconciled.";
        let Some(entry) = self.history.peek(step) else {
            bail!(self.history_reason);
        };
        let task = matches!(entry, ReviewChange::Task(_));
        let change = match entry {
            ReviewChange::Task(c) | ReviewChange::Feedback(c) => c,
        };
        let next = match step {
            HistoryStep::Undo => change.inverse().apply(&self.draft),
            HistoryStep::Redo => change.apply(&self.draft),
        };
        if !task && self.flush().is_err() {
            bail!(UNAVAILABLE);
        }
        let Some(next) = next else {
            self.invalidate_history(NO_HISTORY);
            bail!(self.history_reason);
        };
        if task {
            self.save_task(next)?;
            self.history.advance(step);
            return Ok(());
        }
        self.history.advance(step);
        let before = self.draft.clone();
        self.edit(next, Origin::History);
        if self.flush().is_err() {
            self.invalidate_history(
                "Review history was cleared because its save failed or the disk changed.",
            );
            self.draft = before;
            self.changed();
            // The draft is the saved version again, so it follows the disk as an unedited
            // draft does, rather than wait on a decision about changes it no longer has.
            self.sync = SyncState::Ready { due: None };
            if let Ok(current) = files::read_document(&self.path)
                && current.version != self.base.version
            {
                self.adopt(current);
            }
            bail!(self.history_reason);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_checks_the_disk_version_even_before_the_watcher_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.md");
        let source = "Original.\n";
        let feedback = "{==Original.==}{>>Check<<}\n";
        std::fs::write(&path, source).unwrap();
        let mut doc = Document::open(&path).unwrap();
        std::fs::write(&path, "New version.\n").unwrap();
        doc.save_feedback(source, feedback, Write::IfUnchanged)
            .unwrap_err();
        assert_eq!(doc.state(), SaveState::Conflict);
        assert_eq!(doc.text(), source);
        assert!(!doc.dirty());
        doc.tick(30.0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "New version.\n");
        doc.save_feedback(source, feedback, Write::Overwrite)
            .unwrap();
        assert_eq!(doc.state(), SaveState::Saved);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), feedback);
        doc.step_history(HistoryStep::Undo).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    }

    #[test]
    fn a_task_and_its_undo_refuse_a_new_disk_version_without_staging_a_retry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks.md");
        let task = TaskMarker::Editable {
            at: 3,
            checked: true,
        };
        for undo in [false, true] {
            std::fs::write(&path, "- [X] Old\r\n").unwrap();
            let mut doc = Document::open(&path).unwrap();
            if undo {
                doc.toggle_task(task).unwrap();
            }
            let shown = doc.text().to_owned();
            std::fs::write(&path, "- [X] New\r\n").unwrap();
            let result = if undo {
                doc.step_history(HistoryStep::Undo)
            } else {
                doc.toggle_task(task)
            };
            assert!(result.is_err());
            assert_eq!(doc.state(), SaveState::Changed);
            assert_eq!(doc.text(), shown);
            assert!(!doc.dirty());
            doc.reload().unwrap();
            doc.tick(30.0);
            assert_eq!(doc.text(), "- [X] New\r\n");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), doc.text());
        }
    }

    #[test]
    fn failed_task_writes_and_undo_leave_state_and_history_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks.md");
        let source = "- [X] Old\r\n";
        let task = TaskMarker::Editable {
            at: 3,
            checked: true,
        };
        std::fs::write(&path, source).unwrap();
        let mut doc = Document::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(doc.toggle_task(task).is_err());
        assert_eq!(doc.text(), source);
        assert!(!doc.dirty());
        std::fs::write(&path, source).unwrap();
        doc.toggle_task(task).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(doc.step_history(HistoryStep::Undo).is_err());
        assert_eq!(doc.text(), "- [ ] Old\r\n");
        assert!(!doc.dirty());
        std::fs::write(&path, doc.text()).unwrap();
        doc.step_history(HistoryStep::Undo).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        assert!(doc.step_history(HistoryStep::Undo).is_err());
    }

    #[test]
    fn a_history_step_the_disk_blocks_leaves_the_document_following_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        std::fs::write(&path, "One.\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.edit("One. Two.\n".into(), Origin::Review);
        doc.save(Write::IfUnchanged).unwrap();
        std::fs::write(&path, "Theirs.\n").unwrap();

        assert!(doc.step_history(HistoryStep::Undo).is_err());
        assert_eq!(doc.state(), SaveState::Saved);
        assert_eq!(doc.text(), "Theirs.\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Theirs.\n");
    }
}

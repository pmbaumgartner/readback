//! Reviews waiting on the app: at most one per document, answered once when the reviewer
//! sends it, approves the document or closes it.
use crate::{events::Id, paths::DocumentPath};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Weak, mpsc},
    time::{Duration, Instant, SystemTime},
};
/// How a review ended: the reviewer sent it, approved the document, or closed the
/// document without either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ReviewOutcome {
    Sent,
    Approved {
        #[serde(rename = "unansweredQuestions")]
        unanswered_questions: usize,
    },
    Closed,
}
/// How long the app waits, as it quits, for its answered reviews' replies to be written.
const REPLY_WRITE: Duration = Duration::from_secs(1);
/// Held until a review's reply is written or its client is gone; dropping it is the
/// only signal. A review the app never waits on, such as a replaced one, has none.
type Written = Option<mpsc::Sender<()>>;
struct Waiter {
    id: Id,
    since: SystemTime,
    outcome: mpsc::Sender<(ReviewOutcome, Written)>,
}
#[derive(Default)]
struct Shared {
    /// Each document's waiting review.
    waiters: Mutex<HashMap<PathBuf, Waiter>>,
    /// Answered reviews whose replies may not be written yet.
    unwritten: Mutex<Vec<mpsc::Receiver<()>>>,
}
/// The reviews waiting on the app. Dropping it disconnects every waiting review.
#[derive(Default)]
pub struct ReviewBroker(Arc<Shared>);
impl ReviewBroker {
    /// Wait, from now, for the document's review. The returned handle receives the
    /// outcome when the app resolves it. A review already waiting on the document ends
    /// as closed. Dropping the handle withdraws the wait unanswered.
    pub(crate) fn wait(&self, target: &DocumentPath) -> ReviewWait {
        let path = target.as_path().to_owned();
        let id = Id::next();
        let (sender, outcome) = mpsc::channel();
        let waiter = Waiter {
            id,
            since: SystemTime::now(),
            outcome: sender,
        };
        let replaced = self.0.waiters.lock().insert(path.clone(), waiter);
        if let Some(earlier) = replaced {
            let _ = earlier.outcome.send((ReviewOutcome::Closed, None));
        }
        ReviewWait {
            broker: Arc::downgrade(&self.0),
            path,
            id,
            outcome,
            written: Cell::new(None),
        }
    }
    /// When the review waiting on the document began, if one waits.
    pub fn waiting_since(&self, target: &DocumentPath) -> Option<SystemTime> {
        let waiters = self.0.waiters.lock();
        waiters.get(target.as_path()).map(|w| w.since)
    }
    /// Answer the review waiting on the document; whether one was waiting. The reply is
    /// written on the review's own thread: [`ReviewBroker::finish_replies`] waits for it.
    pub fn resolve(&self, target: &DocumentPath, outcome: ReviewOutcome) -> bool {
        let Some(waiter) = self.0.waiters.lock().remove(target.as_path()) else {
            return false;
        };
        let (written, done) = mpsc::channel();
        if waiter.outcome.send((outcome, Some(written))).is_err() {
            return false;
        }
        let mut unwritten = self.0.unwritten.lock();
        unwritten.retain(|r| matches!(r.try_recv(), Err(mpsc::TryRecvError::Empty)));
        unwritten.push(done);
        true
    }
    /// Wait, for at most a second, until every answered review's reply is written or its
    /// client is gone, so that quitting right after an answer does not lose it.
    pub fn finish_replies(&self) {
        let deadline = Instant::now() + REPLY_WRITE;
        for done in std::mem::take(&mut *self.0.unwritten.lock()) {
            let _ = done.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
    }
}
/// A review's wait; dropping it withdraws the wait if it is still unanswered, and once
/// answered tells the app its reply is written.
pub struct ReviewWait {
    broker: Weak<Shared>,
    path: PathBuf,
    id: Id,
    outcome: mpsc::Receiver<(ReviewOutcome, Written)>,
    written: Cell<Written>,
}
impl ReviewWait {
    /// The outcome, if the app resolves the review within `timeout`. Disconnected once
    /// the broker is gone. The app may wait to quit until this wait is dropped.
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> std::result::Result<ReviewOutcome, mpsc::RecvTimeoutError> {
        let (outcome, written) = self.outcome.recv_timeout(timeout)?;
        self.written.set(written);
        Ok(outcome)
    }
}
impl Drop for ReviewWait {
    fn drop(&mut self) {
        if let Some(shared) = self.broker.upgrade() {
            let mut waiters = shared.waiters.lock();
            if waiters.get(&self.path).is_some_and(|w| w.id == self.id) {
                waiters.remove(&self.path);
            }
        }
    }
}

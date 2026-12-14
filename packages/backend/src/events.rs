//! The open registry and file subscriptions.
use crate::{
    files,
    paths::{self, DocumentPath},
    reviews::{ReviewBroker, ReviewWait},
};
use anyhow::{Context, Result};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::SystemTime,
};
/// Names a subscription or a waiting review. They never leave the process, so a counter
/// keeps them unique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id(u64);
impl Id {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
#[derive(Clone, Debug)]
pub enum Event {
    File(FileEvent),
    /// Open the document.
    Open(DocumentPath),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEvent {
    pub path: PathBuf,
    /// None while the file is missing or unreadable.
    pub version: Option<String>,
}
/// The one window that receives file and open events.
struct Subscriber {
    id: Id,
    paths: BTreeSet<PathBuf>,
    sender: mpsc::Sender<Event>,
    wake: Box<dyn Fn() + Send>,
}
impl Subscriber {
    fn send(&self, event: Event) -> bool {
        let sent = self.sender.send(event).is_ok();
        if sent {
            (self.wake)();
        }
        sent
    }
}
/// What wakes the watcher thread.
enum Change {
    Paths(Vec<PathBuf>),
    /// Any watched file may have changed.
    Rescan,
    /// A new subscriber needs every file's state.
    Subscribed(Id),
}
type Fingerprint = (SystemTime, u64, u64);
struct Inner {
    subscriber: Option<Subscriber>,
    /// Opens no window received, for the next one to subscribe.
    pending: VecDeque<DocumentPath>,
    /// The directories the watcher watches.
    directories: BTreeSet<PathBuf>,
    /// Each subscribed file's version and fingerprint as last published.
    last_seen: HashMap<PathBuf, (Option<String>, Option<Fingerprint>)>,
    watcher: RecommendedWatcher,
}
impl Inner {
    /// Watch the directory of every subscribed path, and nothing else. A directory that
    /// cannot be watched, such as one that is gone, is logged and tried again on the next
    /// subscription; its documents get no live updates until then.
    fn sync_watches(&mut self) {
        let paths = self
            .subscriber
            .as_ref()
            .map(|subscriber| subscriber.paths.clone())
            .unwrap_or_default();
        let needed: BTreeSet<PathBuf> = paths
            .iter()
            .filter_map(|path| path.parent().map(Path::to_owned))
            .collect();
        self.last_seen.retain(|path, _| paths.contains(path));
        for directory in self.directories.difference(&needed) {
            let _ = self.watcher.unwatch(directory);
        }
        self.directories
            .retain(|directory| needed.contains(directory));
        for directory in needed {
            if self.directories.contains(&directory) {
                continue;
            }
            match self.watcher.watch(&directory, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    self.directories.insert(directory);
                }
                Err(e) => log::warn!("Could not watch {}: {e}", directory.display()),
            }
        }
    }
    /// Send the open to the subscriber, if there is one to receive it.
    fn deliver(&self, path: &DocumentPath) -> bool {
        self.subscriber
            .as_ref()
            .is_some_and(|subscriber| subscriber.send(Event::Open(path.clone())))
    }
}
struct Shared {
    inner: Mutex<Inner>,
    /// Wakes the watcher thread, the only one that reads files and publishes them.
    changes: mpsc::Sender<Change>,
    /// Its own locks: holding a review never touches opens or file events.
    reviews: ReviewBroker,
}
impl Shared {
    /// Read the files a burst of changes may have changed, off the lock, and publish those
    /// whose version changed, or all of them to a new subscriber.
    fn publish(&self, rescan: bool, changed: &HashSet<PathBuf>, subscribed: Option<Id>) {
        let (id, initial, paths) = {
            let inner = self.inner.lock();
            let Some(subscriber) = &inner.subscriber else {
                return;
            };
            let initial = subscribed == Some(subscriber.id);
            let paths: Vec<_> = subscriber
                .paths
                .iter()
                .filter(|path| initial || rescan || changed.contains(*path))
                .map(|path| (path.clone(), inner.last_seen.get(path).and_then(|v| v.1)))
                .collect();
            (subscriber.id, initial, paths)
        };
        let updates: Vec<_> = paths
            .into_iter()
            .filter_map(|(path, old)| {
                let stamp = fingerprint(&path);
                // A rescan skips files whose metadata says they are as last read.
                if !initial && !changed.contains(&path) && stamp.is_some() && old == stamp {
                    return None;
                }
                Some((file_state(&path), stamp))
            })
            .collect();
        let mut inner = self.inner.lock();
        let Inner {
            subscriber,
            last_seen,
            ..
        } = &mut *inner;
        let Some(subscriber) = subscriber else {
            return;
        };
        for (file, stamp) in updates {
            if !subscriber.paths.contains(&file.path) {
                continue;
            }
            let new = last_seen
                .get(&file.path)
                .is_none_or(|(version, _)| *version != file.version);
            last_seen.insert(file.path.clone(), (file.version.clone(), stamp));
            if new || (initial && subscriber.id == id) {
                subscriber.send(Event::File(file));
            }
        }
    }
}
#[derive(Clone)]
pub struct Registry(Arc<Shared>);
/// The window's subscription to file and open events; dropping it stops them and
/// unwatches the documents, unless another subscription has replaced it.
pub struct Subscription {
    registry: Weak<Shared>,
    id: Id,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            let mut inner = registry.inner.lock();
            if inner.subscriber.as_ref().is_some_and(|s| s.id == self.id) {
                inner.subscriber = None;
                inner.sync_watches();
            }
        }
    }
}
fn fingerprint(path: &Path) -> Option<Fingerprint> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len(), metadata.ino()))
}
fn file_state(path: &Path) -> FileEvent {
    FileEvent {
        path: path.to_owned(),
        version: DocumentPath::resolve(path)
            .ok()
            .and_then(|path| files::file_version(&path).ok()),
    }
}
impl Registry {
    pub fn new() -> Result<Self> {
        // Native watch/unwatch can wait for the callback thread to stop. Never
        // take inner in that callback: watch changes already hold it.
        let (changes, changed) = mpsc::channel();
        let notify = changes.clone();
        let watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
                Ok(e) if e.need_rescan() => {
                    let _ = notify.send(Change::Rescan);
                }
                Ok(e) if changes_files(&e.kind) => {
                    let _ = notify.send(Change::Paths(e.paths));
                }
                Err(_) => {
                    let _ = notify.send(Change::Rescan);
                }
                _ => {}
            })
            .context("Could not start watching files")?;
        let registry = Self(Arc::new(Shared {
            inner: Mutex::new(Inner {
                subscriber: None,
                pending: VecDeque::new(),
                directories: BTreeSet::new(),
                last_seen: HashMap::new(),
                watcher,
            }),
            changes,
            reviews: ReviewBroker::default(),
        }));
        let weak = Arc::downgrade(&registry.0);
        std::thread::spawn(move || {
            while let Ok(first) = changed.recv() {
                // Coalesce a burst of changes into one pass.
                let (mut rescan, mut paths, mut subscribed) = (false, HashSet::new(), None);
                for change in std::iter::once(first).chain(changed.try_iter()) {
                    match change {
                        Change::Paths(changed) => paths.extend(changed),
                        Change::Rescan => rescan = true,
                        Change::Subscribed(id) => subscribed = Some(id),
                    }
                }
                let Some(registry) = weak.upgrade() else {
                    break;
                };
                registry.publish(rescan, &paths, subscribed);
            }
        });
        Ok(registry)
    }
    /// Subscribe to the documents' file events and to open requests, replacing any
    /// earlier subscription. The events arrive on `sender`, each followed by `wake`, until
    /// the subscription is dropped or replaced; each document's state arrives first. A
    /// document that cannot be watched, such as one whose folder is gone, arrives as missing
    /// and gets no live updates; the others, and opens, are unaffected.
    pub fn subscribe(
        &self,
        requested: &[PathBuf],
        sender: mpsc::Sender<Event>,
        wake: impl Fn() + Send + 'static,
    ) -> Subscription {
        let paths: BTreeSet<_> = requested
            .iter()
            .map(|path| paths::watch_path(path).unwrap_or_else(|_| path.clone()))
            .collect();
        let id = Id::next();
        let mut inner = self.0.inner.lock();
        inner.subscriber = Some(Subscriber {
            id,
            paths,
            sender,
            wake: Box::new(wake),
        });
        inner.sync_watches();
        // Watching starts before the watcher thread reads the first states, so that no
        // change falls between them.
        let _ = self.0.changes.send(Change::Subscribed(id));
        // The subscriber takes every pending open.
        let pending = std::mem::take(&mut inner.pending);
        inner.pending = pending
            .into_iter()
            .filter(|path| !inner.deliver(path))
            .collect();
        Subscription {
            registry: Arc::downgrade(&self.0),
            id,
        }
    }
    /// Ask the window to open the document; whether it received it, or the next
    /// subscription opens it.
    pub fn open(&self, target: &DocumentPath) -> bool {
        let mut inner = self.0.inner.lock();
        if inner.deliver(target) {
            return true;
        }
        inner.pending.push_back(target.clone());
        if inner.pending.len() > 100 {
            inner.pending.pop_front();
        }
        false
    }
    /// Wait, from now, for the document's review, as [`ReviewBroker::wait`] does, and ask
    /// the window to open it.
    pub fn review(&self, target: &DocumentPath) -> ReviewWait {
        let review = self.0.reviews.wait(target);
        self.open(target);
        review
    }
    /// The reviews waiting on the app.
    pub fn reviews(&self) -> &ReviewBroker {
        &self.0.reviews
    }
}
/// Whether an event can change a file. inotify also reports reads, the watcher's own
/// last_seen included, which would otherwise wake it again forever; a close after
/// writing still counts.
fn changes_files(kind: &notify::EventKind) -> bool {
    use notify::event::{AccessKind, AccessMode, EventKind};
    match kind {
        EventKind::Access(access) => *access == AccessKind::Close(AccessMode::Write),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use notify::event::{
        AccessKind, AccessMode, CreateKind, DataChange, EventKind, ModifyKind, RemoveKind,
    };

    #[test]
    fn reads_do_not_wake_the_watcher_but_writes_do() {
        for read in [
            AccessKind::Open(AccessMode::Any),
            AccessKind::Read,
            AccessKind::Close(AccessMode::Read),
            AccessKind::Any,
        ] {
            assert!(!super::changes_files(&EventKind::Access(read)), "{read:?}");
        }
        for write in [
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            EventKind::Create(CreateKind::File),
            EventKind::Remove(RemoveKind::File),
            EventKind::Any,
        ] {
            assert!(super::changes_files(&write), "{write:?}");
        }
    }
}

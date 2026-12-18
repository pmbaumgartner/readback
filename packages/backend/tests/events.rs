// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
use readback_backend::{
    events::{Event, FileEvent, Registry, Subscription},
    paths::DocumentPath,
};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use tempfile::tempdir;
fn subscribe(registry: &Registry, paths: &[PathBuf]) -> (Subscription, mpsc::Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    (registry.subscribe(paths, sender, || {}), events)
}
fn next_open(events: &std::sync::mpsc::Receiver<Event>) -> DocumentPath {
    loop {
        if let Event::Open(open) = events.recv_timeout(Duration::from_secs(10)).unwrap() {
            return open;
        }
    }
}
fn next_file(events: &std::sync::mpsc::Receiver<Event>, deadline: Instant) -> FileEvent {
    loop {
        let event = events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Event::File(file) = event {
            return file;
        }
    }
}
#[test]
fn opens_go_to_the_subscriber_or_pend_for_the_next_up_to_one_hundred() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("a.md");
    let b = temp.path().join("b.md");
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let a = a.canonicalize().unwrap();
    let b = b.canonicalize().unwrap();
    let registry = Registry::new().unwrap();
    let (subscription, events) = subscribe(&registry, std::slice::from_ref(&a));
    // Whether or not the subscriber has the document open.
    assert!(registry.open(&DocumentPath::resolve(&b).unwrap()));
    assert_eq!(next_open(&events).as_path(), b);
    drop(subscription);
    for _ in 0..102 {
        assert!(!registry.open(&DocumentPath::resolve(&a).unwrap()));
    }
    let (_subscriber, subscriber_events) = subscribe(&registry, &[]);
    let opens: Vec<_> = subscriber_events
        .try_iter()
        .filter_map(|e| match e {
            Event::Open(open) => Some(open),
            Event::File(_) => None,
        })
        .collect();
    assert_eq!(opens.len(), 100);
    assert!(opens.iter().all(|open| open.as_path() == a));
}
#[test]
fn notify_reports_deleted_and_recreated_documents_and_deleted_paths_reconnect() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("review.md");
    fs::write(&path, "first").unwrap();
    let path = path.canonicalize().unwrap();
    let registry = Registry::new().unwrap();
    let (subscription, subscription_events) = subscribe(&registry, std::slice::from_ref(&path));
    let deadline = Instant::now() + Duration::from_secs(10);
    assert!(next_file(&subscription_events, deadline).version.is_some());
    fs::remove_file(&path).unwrap();
    while next_file(&subscription_events, deadline).version.is_some() {}
    drop(subscription);
    let alias_directory = temp.path().join("alias-directory");
    std::os::unix::fs::symlink(path.parent().unwrap(), &alias_directory).unwrap();
    let deleted_alias = alias_directory.join("review.md");
    let (_reconnect, reconnect_events) = subscribe(&registry, &[deleted_alias]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let initial = next_file(&reconnect_events, deadline);
    assert!(initial.version.is_none());
    assert_eq!(initial.path, path);
    fs::write(&path, "recreated").unwrap();
    while next_file(&reconnect_events, deadline).version.is_none() {}
}

/// A document whose folder is gone, as when a tab outlives its folder, cannot be watched;
/// it arrives as missing, and the other documents and opens still arrive.
#[test]
fn a_document_that_cannot_be_watched_leaves_the_rest_of_the_subscription_working() {
    let temp = tempdir().unwrap();
    let folder = temp.path().join("gone");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("gone.md"), "gone").unwrap();
    let gone = folder.canonicalize().unwrap().join("gone.md");
    fs::remove_dir_all(&folder).unwrap();
    let kept = temp.path().join("kept.md");
    fs::write(&kept, "kept").unwrap();
    let kept = kept.canonicalize().unwrap();
    let registry = Registry::new().unwrap();
    let (_subscription, events) = subscribe(&registry, &[gone.clone(), kept.clone()]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut first = HashMap::new();
    while first.len() < 2 {
        let file = next_file(&events, deadline);
        first.insert(file.path, file.version);
    }
    assert_eq!(first[&gone], None);
    assert!(first[&kept].is_some());
    fs::write(&kept, "changed").unwrap();
    while next_file(&events, deadline).version == first[&kept] {}
    assert!(registry.open(&DocumentPath::resolve(&kept).unwrap()));
    assert_eq!(next_open(&events).as_path(), kept);
}

#[test]
fn a_replaced_subscription_stops_without_affecting_its_replacement() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("review.md");
    fs::write(&path, "human").unwrap();
    let path = path.canonicalize().unwrap();
    let registry = Registry::new().unwrap();
    let (old, old_events) = subscribe(&registry, std::slice::from_ref(&path));
    let (_replacement, replacement_events) = subscribe(&registry, std::slice::from_ref(&path));
    drop(old);
    assert!(registry.open(&DocumentPath::resolve(&path).unwrap()));
    assert_eq!(next_open(&replacement_events).as_path(), path);
    assert!(!old_events.iter().any(|e| matches!(e, Event::Open(_))));

    // Registry destruction also releases the subscription's sender, once the first
    // scan, which arrives on its own, is through.
    drop(registry);
    let end = std::iter::repeat_with(|| replacement_events.recv_timeout(Duration::from_secs(2)))
        .find(Result::is_err);
    assert!(matches!(
        end,
        Some(Err(std::sync::mpsc::RecvTimeoutError::Disconnected))
    ));
}

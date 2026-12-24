//! The app socket served from a registry: what it opens, how a review waits, and what it
//! refuses.
// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
use readback_backend::{
    events::{Event, Registry},
    paths::DocumentPath,
    reviews::ReviewOutcome,
    socket::{self, FILE, Opened, RequestError},
};
use std::{
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(2);

const REPLY_WAIT: Duration = Duration::from_secs(10);

/// Send one request line; the connection, and a reader for the reply line.
fn send(socket: &Path, line: &str) -> (UnixStream, impl FnOnce() -> Vec<u8> + use<>) {
    let mut stream = UnixStream::connect(socket).unwrap();
    // Before writing: Darwin refuses to change it once the app has replied and closed.
    stream.set_read_timeout(Some(REPLY_WAIT)).unwrap();
    writeln!(stream, "{line}").unwrap();
    let reader = stream.try_clone().unwrap();
    (stream, move || {
        socket::read_line(&reader, socket::MAX_REPLY).unwrap()
    })
}

fn until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_review_waits_until_resolved_replaced_or_abandoned() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("note.md");
    std::fs::write(&path, "hello").unwrap();
    let address = temp.path().join("data").join(FILE);
    let registry = Registry::new().unwrap();
    let (sender, events) = std::sync::mpsc::channel();
    let _sub = registry.subscribe(&[], sender, || {});
    let _server = socket::listen(&address, registry.clone(), "0.2.0").unwrap();
    let review = serde_json::json!({"operation": "review", "path": path}).to_string();
    let path = DocumentPath::resolve(&path).unwrap();
    let outcome = |reply: Vec<u8>| socket::decode::<ReviewOutcome>(&reply).unwrap();

    // It opens the document and holds the reply until the app resolves the review.
    let (stream, reply) = send(&address, &review);
    // The review registers its wait before it opens, so the open shows it waiting.
    assert!(matches!(
        events.recv_timeout(REPLY_WAIT).unwrap(),
        Event::Open(_)
    ));
    assert!(registry.reviews().waiting_since(&path).is_some());
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    assert!(
        (&stream).read(&mut [0; 1]).is_err(),
        "replied before resolved"
    );
    // Once the app has waited for its replies, as it does to quit, this one is written.
    stream.set_nonblocking(true).unwrap();
    let approved = ReviewOutcome::Approved {
        unanswered_questions: 3,
    };
    assert!(registry.reviews().resolve(&path, approved));
    registry.reviews().finish_replies();
    assert_eq!(outcome(reply()), approved);
    assert!(registry.reviews().waiting_since(&path).is_none());

    // A second review replaces the first, which ends as closed.
    let (_first, first) = send(&address, &review);
    until(|| registry.reviews().waiting_since(&path).is_some());
    let since = registry.reviews().waiting_since(&path);
    let (_second, second) = send(&address, &review);
    assert_eq!(outcome(first()), ReviewOutcome::Closed);
    until(|| registry.reviews().waiting_since(&path) != since);
    assert!(registry.reviews().resolve(&path, ReviewOutcome::Closed));
    assert_eq!(outcome(second()), ReviewOutcome::Closed);

    // A client that goes away stops waiting, unanswered.
    let (abandoned, _) = send(&address, &review);
    until(|| registry.reviews().waiting_since(&path).is_some());
    drop(abandoned);
    until(|| registry.reviews().waiting_since(&path).is_none());
    assert!(!registry.reviews().resolve(&path, ReviewOutcome::Sent));

    // A path the app cannot open is refused at once.
    let missing =
        serde_json::json!({"operation": "review", "path": temp.path().join("missing.md")});
    let (_, reply) = send(&address, &missing.to_string());
    assert_eq!(
        socket::decode::<ReviewOutcome>(&reply()).unwrap_err(),
        RequestError::Rejected
    );
}

#[test]
fn delivers_opens_reports_rejections_and_exposes_nothing_else() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("note.md");
    std::fs::write(&path, "hello").unwrap();
    let address = temp.path().join("data").join(FILE);
    let registry = Registry::new().unwrap();
    let (sender, events) = std::sync::mpsc::channel();
    let _sub = registry.subscribe(&[], sender, || {});
    let _server = socket::listen(&address, registry, "0.2.0").unwrap();
    assert!(socket::listen(&address, Registry::new().unwrap(), "0.2.0").is_err());
    let mode = std::fs::metadata(&address).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    assert!(socket::status(&address, WAIT).is_ok());
    assert_eq!(
        socket::open(&address, &path, WAIT),
        Ok(Opened { delivered: true })
    );
    assert!(matches!(
        events.recv_timeout(Duration::from_secs(1)).unwrap(),
        Event::Open(_)
    ));
    // A second launch whose path the app cannot open must not pass for delivered.
    let missing = temp.path().join("missing.md");
    assert_eq!(
        socket::open(&address, &missing, WAIT),
        Err(RequestError::Rejected)
    );
    let line = serde_json::json!({"operation": "save_document", "path": path, "content": "bad"});
    let (_, reply) = send(&address, &line.to_string());
    assert_eq!(
        socket::decode::<Opened>(&reply()).unwrap_err(),
        RequestError::Rejected
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    assert!(socket::status(&temp.path().join("elsewhere").join(FILE), WAIT).is_err());

    // Something that answers status with an error is not a running app.
    let other = temp.path().join(FILE);
    let listener = UnixListener::bind(&other).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        socket::read_line(&stream, socket::MAX_REQUEST).unwrap();
        writeln!(
            &stream,
            "{}",
            socket::encode::<()>(Err(anyhow::anyhow!("no")))
        )
        .unwrap();
    });
    assert!(socket::status(&other, WAIT).is_err());
    server.join().unwrap();
}

#[test]
fn dropping_server_stops_promptly_unlinks_and_allows_restart() {
    let temp = tempfile::tempdir().unwrap();
    let address = temp.path().join(FILE);
    let server = socket::listen(&address, Registry::new().unwrap(), "0.2.0").unwrap();
    assert!(socket::status(&address, WAIT).is_ok());
    // The idle server blocks in accept; dropping it must still end its thread.
    let (dropped, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(server);
        dropped.send(()).unwrap();
    });
    done.recv_timeout(REPLY_WAIT).expect("the server stops");
    assert!(!address.exists());
    let _server = socket::listen(&address, Registry::new().unwrap(), "0.2.0").unwrap();
    assert!(socket::status(&address, WAIT).is_ok());
}

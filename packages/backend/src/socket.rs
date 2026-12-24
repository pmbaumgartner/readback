//! The app socket: one JSON request line, one JSON reply line, `{"result": ...}` or
//! `{"error": message}`, and nothing but status, open and review. The app serves
//! it; a second launch of the app and the CLI are its clients. A review's reply comes
//! when the app resolves it, however long that takes.
use crate::{
    events::Registry,
    paths::DocumentPath,
    reviews::{ReviewOutcome, ReviewWait},
};
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned, de::IgnoredAny};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::RecvTimeoutError,
    },
    time::Duration,
};

/// The socket's file name in the profile's data directory.
pub const FILE: &str = "readback.sock";
/// The largest request line, newline included.
pub const MAX_REQUEST: u64 = 65536;
/// The largest reply line, newline included.
pub const MAX_REPLY: u64 = 1024 * 1024;
/// What a running Readback app's status names itself.
const APP: &str = "readback";
/// The wire contract is independent of both product versions.
pub const PROTOCOL: u32 = 1;
/// How often a waiting review checks that its client is still connected.
const WAIT_POLL: Duration = Duration::from_millis(250);
/// How long a client waits to write its request.
const WRITE_WAIT: Duration = Duration::from_millis(750);

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    Status,
    Open {
        path: PathBuf,
    },
    /// Open the document and wait until its review is sent or closed.
    Review {
        path: PathBuf,
    },
}

/// The reply to `status`: which app answers, and its process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub app: String,
    pub pid: u32,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub protocol: Option<u32>,
}

impl Status {
    pub fn compatible(&self) -> bool {
        self.protocol == Some(PROTOCOL)
    }
}

/// The reply to `open`: whether a window received it, or it waits for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub delivered: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply<T, E> {
    Result(T),
    Error(E),
}

/// The reply line, without its newline, for a request's outcome.
pub fn encode<T: Serialize>(outcome: Result<T>) -> String {
    let reply = match outcome {
        Ok(value) => Reply::Result(value),
        Err(error) => Reply::Error(format!("{error:#}")),
    };
    serde_json::to_string(&reply)
        .unwrap_or_else(|e| serde_json::json!({ "error": e.to_string() }).to_string())
}

/// Why a request to the app got no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// Nothing listens on the socket.
    #[error("App unavailable.")]
    Unavailable,
    /// No reply came in time.
    #[error("App request timed out.")]
    TimedOut,
    /// The exchange failed, or the app closed it before a whole reply.
    #[error("App closed without a response.")]
    Failed,
    /// The reply is too large, or not a reply of the expected type.
    #[error("Invalid app response.")]
    Invalid,
    /// The app answered with an error. Its text is never kept: clients do not reflect it.
    #[error("App rejected request.")]
    Rejected,
}

/// The result a reply line carries.
pub fn decode<T: DeserializeOwned>(line: &[u8]) -> std::result::Result<T, RequestError> {
    match serde_json::from_slice::<Reply<T, IgnoredAny>>(line) {
        Ok(Reply::Result(value)) => Ok(value),
        Ok(Reply::Error(_)) => Err(RequestError::Rejected),
        Err(_) => Err(RequestError::Invalid),
    }
}

/// One line of at most `max` bytes, its newline included; anything longer, or a stream
/// that ends before the newline, is an error.
pub fn read_line(stream: &UnixStream, max: u64) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(stream.take(max + 1)).read_until(b'\n', &mut line)?;
    if line.len() as u64 > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Line too long"));
    }
    if line.last() != Some(&b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

/// Send a request and decode its reply, waiting at most `wait` for each read (`None`
/// waits without a time limit).
fn call<T: DeserializeOwned>(
    socket: &Path,
    request: &Request,
    wait: Option<Duration>,
) -> std::result::Result<T, RequestError> {
    let mut stream = UnixStream::connect(socket).map_err(|_| RequestError::Unavailable)?;
    // Set once, before writing: Darwin may refuse to change it after the app closes.
    stream
        .set_read_timeout(wait)
        .and_then(|()| stream.set_write_timeout(Some(WRITE_WAIT)))
        .map_err(|_| RequestError::Failed)?;
    let request = serde_json::to_string(request).map_err(|_| RequestError::Failed)?;
    writeln!(stream, "{request}").map_err(|_| RequestError::Failed)?;
    let line = read_line(&stream, MAX_REPLY).map_err(|e| match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => RequestError::TimedOut,
        io::ErrorKind::InvalidData => RequestError::Invalid,
        _ => RequestError::Failed,
    })?;
    decode(&line)
}

pub fn status(socket: &Path, wait: Duration) -> std::result::Result<Status, RequestError> {
    let status = call::<Status>(socket, &Request::Status, Some(wait))?;
    if status.app != APP || status.pid == 0 {
        return Err(RequestError::Invalid);
    }
    Ok(status)
}

/// Ask a running app to open a document.
pub fn open(
    socket: &Path,
    path: &Path,
    wait: Duration,
) -> std::result::Result<Opened, RequestError> {
    let path = path.to_owned();
    call(socket, &Request::Open { path }, Some(wait))
}

/// Ask a running app to open a document and wait until its review is sent or closed.
pub fn review(socket: &Path, path: &Path) -> std::result::Result<ReviewOutcome, RequestError> {
    let path = path.to_owned();
    call(socket, &Request::Review { path }, None)
}

/// Listen on `socket`, which only this user may reach, and answer its requests from
/// `registry`. Fails if another app already listens there or the path is something other
/// than a stale socket.
pub struct Server {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    socket: PathBuf,
    _lock: fs::File,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake the blocked accept. Should nothing reach it, the thread ends with the
        // process instead.
        if UnixStream::connect(&self.socket).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

pub fn listen(socket: &Path, registry: Registry, version: &'static str) -> Result<Server> {
    let directory = socket
        .parent()
        .ok_or_else(|| anyhow!("The socket needs a directory."))?;
    let preparing = || format!("Could not prepare {}", directory.display());
    fs::create_dir_all(directory).with_context(preparing)?;
    // Application-private storage, including with the test override.
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).with_context(preparing)?;
    // Keep the sibling inode in place: unlinking a lock lets contenders lock
    // different files and both believe they own the socket.
    let lock_path = socket.with_extension("lock");
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("Could not open {}", lock_path.display()))?;
    lock.try_lock()
        .with_context(|| format!("Could not lock {}", lock_path.display()))?;
    let binding = || format!("Could not listen on {}", socket.display());
    if let Ok(metadata) = fs::symlink_metadata(socket) {
        if !metadata.file_type().is_socket() {
            bail!("Refusing to replace non-socket readback.sock");
        }
        if UnixStream::connect(socket).is_ok() {
            bail!("Readback socket already active");
        }
        fs::remove_file(socket).with_context(binding)?;
    }
    let listener = UnixListener::bind(socket).with_context(binding)?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600)).with_context(binding)?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let thread =
        std::thread::spawn(move || accept_connections(listener, registry, &stopped, version));
    Ok(Server {
        stop,
        thread: Some(thread),
        socket: socket.to_owned(),
        _lock: lock,
    })
}

/// Serve each connection on its own thread until the server stops; the connection that
/// wakes it to stop is not served.
fn accept_connections(
    listener: UnixListener,
    registry: Registry,
    stopped: &AtomicBool,
    version: &'static str,
) {
    for stream in listener.incoming() {
        if stopped.load(Ordering::Acquire) {
            break;
        }
        let Ok(stream) = stream else {
            break;
        };
        let registry = registry.clone();
        std::thread::spawn(move || serve(&registry, stream, version));
    }
}

fn serve(registry: &Registry, stream: UnixStream, version: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    match read_line(&stream, MAX_REQUEST) {
        Ok(line) => answer(registry, &line, &stream, version),
        Err(_) => write_line(
            &stream,
            &encode::<()>(Err(anyhow!("Invalid request framing"))),
        ),
    }
}

fn write_line(mut stream: &UnixStream, line: &str) {
    let _ = writeln!(stream, "{line}");
}

/// Answer one request. A review answers once the app resolves it, and not at all when
/// its client goes away or the app stops first.
fn answer(registry: &Registry, line: &[u8], stream: &UnixStream, version: &str) {
    let reply = match serde_json::from_slice(line) {
        Err(e) => encode::<()>(Err(e.into())),
        Ok(Request::Status) => encode(Ok(Status {
            app: APP.into(),
            pid: std::process::id(),
            version: Some(version.into()),
            protocol: Some(PROTOCOL),
        })),
        Ok(Request::Open { path }) => encode(
            DocumentPath::resolve(&path)
                .map(|target| Opened {
                    delivered: registry.open(&target),
                })
                .map_err(anyhow::Error::from),
        ),
        Ok(Request::Review { path }) => match DocumentPath::resolve(&path) {
            Ok(target) => {
                let review = registry.review(&target);
                if let Some(outcome) = wait(&review, stream) {
                    // Written before `review` drops: the app may wait for this to quit.
                    write_line(stream, &encode(Ok(outcome)));
                }
                return;
            }
            Err(e) => encode::<()>(Err(e.into())),
        },
    };
    write_line(stream, &reply);
}

/// The review's outcome once the app resolves it, or None when its client goes away or
/// the app stops first; dropping the review then withdraws it unanswered.
fn wait(review: &ReviewWait, stream: &UnixStream) -> Option<ReviewOutcome> {
    loop {
        match review.recv_timeout(WAIT_POLL) {
            Ok(outcome) => return Some(outcome),
            Err(RecvTimeoutError::Timeout) if connected(stream) => {}
            Err(_) => return None,
        }
    }
}

/// Whether the client still holds its end of the connection open.
fn connected(mut stream: &UnixStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return false;
    }
    let open = match stream.read(&mut [0; 1]) {
        Ok(read) => read > 0,
        Err(e) => matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
        ),
    };
    stream.set_nonblocking(false).is_ok() && open
}

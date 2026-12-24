//! Let a verified reader decide whether it can move. Never send input to
//! the terminal. The reader polls only on its UI thread and never queues a jump.
use crate::{
    failure::{Failure, Kind},
    target,
};
use anyhow::{Context, Result, ensure};
use readback_backend::socket::{MAX_REQUEST, read_line};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fmt::{self, Display},
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Serialize, Deserialize)]
struct Request {
    block: String,
    path: PathBuf,
    slug: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Reply {
    Landed,
    Busy,
    Missing,
}

/// `reader` is a process ID, or a `Name` where the terminal doesn't report one.
fn endpoint(directory: &Path, reader: &impl Display) -> PathBuf {
    directory.join(format!("{reader}.sock"))
}

/// A handoff names a new reader's socket when it can't learn the process ID.
/// A name never repeats, so it also tells apart sessions that reuse pane IDs.
/// Keep it short: macOS limits a socket path to 103 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Name(String);

impl Name {
    pub(crate) const VARIABLE: &str = "READBACK_READER";

    pub(crate) fn random() -> io::Result<Self> {
        let mut bytes = [0; 6];
        fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(Self(bytes.iter().map(|b| format!("{b:02x}")).collect()))
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        (text.len() == 12 && text.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(text.to_owned()))
    }
}

impl Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub(crate) struct Listener {
    socket: UnixListener,
    path: PathBuf,
    block: String,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Listener {
    pub(crate) fn for_pane(directory: &Path) -> Option<Self> {
        if let Some(name) = env::var(Name::VARIABLE).ok().and_then(|n| Name::parse(&n)) {
            return Self::bind(directory, &name, name.to_string()).ok();
        }
        let block = match env::var("READBACK_TERMINAL").as_deref() {
            Ok("tmux") => super::tmux::own_id()?,
            Ok("cmux") => {
                let id = env::var("CMUX_SURFACE_ID")
                    .ok()?
                    .parse::<uuid::Uuid>()
                    .ok()?;
                format!("cmux:{id}")
            }
            _ => env::var("REX_BLOCK").ok().filter(|id| !id.is_empty())?,
        };
        Self::bind(directory, &std::process::id(), block).ok()
    }

    fn bind(directory: &Path, name: &impl Display, block: String) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
        let path = endpoint(directory, name);
        // A killed process may have left its socket behind when this PID was
        // last used. Never unlink another kind of file.
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
            fs::remove_file(&path)?;
        }
        let socket = UnixListener::bind(&path)?;
        let listener = Self {
            socket,
            path,
            block,
        };
        listener.socket.set_nonblocking(true)?;
        Ok(listener)
    }

    pub(crate) fn receive(&self, path: &Path) -> Option<Incoming> {
        let (mut stream, _) = self.socket.accept().ok()?;
        stream.set_nonblocking(false).ok()?;
        let wait = Some(Duration::from_millis(100));
        stream.set_read_timeout(wait).ok()?;
        stream.set_write_timeout(wait).ok()?;
        // A client that timed out before this poll cannot leave a request
        // behind for the reader to execute later.
        stream.write_all(b"ready\n").ok()?;
        let request: Request =
            serde_json::from_slice(&read_line(&stream, MAX_REQUEST).ok()?).ok()?;
        if request.path != path || request.block != self.block {
            return None;
        }
        let incoming = Incoming {
            stream,
            slug: request.slug,
        };
        // An empty slug is a liveness check. It never moves the reader or
        // interrupts the current edit, even when a menu or draft is open.
        if incoming.slug.is_empty() {
            incoming.reply(Reply::Landed);
            return None;
        }
        Some(incoming)
    }
}

pub(crate) struct Incoming {
    stream: UnixStream,
    pub slug: String,
}

impl Incoming {
    pub(crate) fn reply(mut self, result: Reply) {
        // A caller exiting early must not end this reader.
        let _ = writeln!(self.stream, "{}", serde_json::json!(result));
    }
}

pub(crate) fn listening(directory: &Path, reader: &impl Display) -> bool {
    fs::symlink_metadata(endpoint(directory, reader)).is_ok_and(|m| m.file_type().is_socket())
}

pub(crate) fn send(
    directory: &Path,
    reader: &impl Display,
    block: &str,
    path: &Path,
    slug: &str,
) -> Result<()> {
    let request = Request {
        block: block.into(),
        path: path.to_owned(),
        slug: slug.into(),
    };
    let reply = exchange(&endpoint(directory, reader), &request).context(Failure::new(
        Kind::App,
        "The open reader did not confirm the jump. Check the pane before retrying.",
    ))?;
    match reply {
        Reply::Landed => Ok(()),
        Reply::Busy => {
            Err(Failure::new(Kind::App, "Reader busy. Return to reading and try again.").into())
        }
        Reply::Missing => Err(target::missing(slug).into()),
    }
}

fn exchange(socket: &Path, request: &Request) -> Result<Reply> {
    let mut stream = UnixStream::connect(socket)?;
    let wait = Some(Duration::from_secs(2));
    stream.set_read_timeout(wait)?;
    stream.set_write_timeout(wait)?;
    ensure!(
        read_line(&stream, 16)? == b"ready\n",
        "Invalid reader greeting"
    );
    let message = serde_json::to_string(request)?;
    ensure!(
        (message.len() as u64) < MAX_REQUEST,
        "Heading request too long"
    );
    writeln!(stream, "{message}")?;
    Ok(serde_json::from_slice(&read_line(&stream, 32)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn only_the_expected_pane_and_document_can_acknowledge_a_jump() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let pid = std::process::id();
        let path = dir.path().join("draft.md");
        let reader = Listener::bind(dir.path(), &pid, "pane".into())?;
        let jump = |id: &str, file: &Path, reply: Option<Reply>| {
            thread::scope(|scope| {
                let client = scope.spawn(|| send(dir.path(), &pid, id, file, "details-1"));
                while !client.is_finished() {
                    if let Some(request) = reader.receive(&path) {
                        assert_eq!(request.slug, "details-1");
                        request
                            .reply(reply.expect("Unexpected jump in the wrong pane or document"));
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                client.join().unwrap()
            })
        };
        assert!(jump("other", &path, None).is_err());
        assert!(jump("pane", &dir.path().join("another.md"), None).is_err());
        jump("pane", &path, Some(Reply::Landed))?;
        for (status, message) in [
            (Reply::Busy, "Reader busy"),
            (Reply::Missing, "No heading #details-1"),
        ] {
            let error = jump("pane", &path, Some(status)).unwrap_err();
            assert!(error.to_string().contains(message), "{error:#}");
        }
        drop(reader);
        assert!(!endpoint(dir.path(), &pid).exists());
        Ok(())
    }

    #[test]
    fn a_reader_name_is_unique_and_cannot_leave_the_directory() -> Result<()> {
        let name = Name::random()?;
        assert_ne!(name, Name::random()?);
        assert_eq!(Name::parse(&name.to_string()), Some(name));
        for text in [
            "",
            "../../secret",
            "0123456789a",
            "0123456789abc",
            "0123456789a/",
        ] {
            assert_eq!(Name::parse(text), None, "{text}");
        }
        Ok(())
    }
}

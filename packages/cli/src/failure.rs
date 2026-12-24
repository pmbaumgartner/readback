//! How a command fails: the kind that picks its exit code and JSON error code.
use readback_backend::{files::NotUtf8, paths::PathError, socket::RequestError};
use std::io;

/// What kind of failure ended a command. Usage and path problems exit 2: the command or
/// its path argument needs changing. The rest exit 1: the settings file, Readback Desktop, the
/// system, the file's bytes or something unforeseen failed the command. Markup errors are not a
/// failure: the command prints its output and exits 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Usage,
    Path,
    /// The settings file can't be used.
    Config,
    /// Readback Desktop is missing, incompatible or didn't answer.
    App,
    Io,
    Encoding,
    /// Anything no command classified.
    Internal,
}
impl Kind {
    pub(crate) fn exit_code(self) -> i32 {
        match self {
            Self::Usage | Self::Path => 2,
            Self::Config | Self::App | Self::Io | Self::Encoding | Self::Internal => 1,
        }
    }
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Path => "path",
            Self::Config => "config",
            Self::App => "app",
            Self::Io => "io",
            Self::Encoding => "encoding",
            Self::Internal => "internal",
        }
    }
}
/// A failure whose kind the command decides, as the error or as context over its cause.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub(crate) struct Failure {
    kind: Kind,
    message: String,
}
impl Failure {
    pub(crate) fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
/// What kind of failure `error` is: the outermost [`Failure`]'s, or else its cause's. A
/// path the command refuses is a path failure; bytes that are not UTF-8 an encoding one; a
/// request to Desktop the app's; any other `io::Error` an I/O one; the rest internal.
pub(crate) fn kind(error: &anyhow::Error) -> Kind {
    if let Some(failure) = error.downcast_ref::<Failure>() {
        return failure.kind;
    }
    error
        .chain()
        .find_map(|cause| {
            if cause.is::<PathError>() {
                Some(Kind::Path)
            } else if cause.is::<NotUtf8>() {
                Some(Kind::Encoding)
            } else if cause.is::<RequestError>() {
                Some(Kind::App)
            } else {
                cause.is::<io::Error>().then_some(Kind::Io)
            }
        })
        .unwrap_or(Kind::Internal)
}

pub(crate) fn usage(message: impl Into<String>) -> Failure {
    Failure::new(Kind::Usage, message)
}

//! The paths commands take, find and print.
use crate::failure::{Failure, Kind};
use anyhow::{Context, Result};
use readback_backend::paths::{DocumentPath, PathError};
use std::{
    env,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// A command on one document.
#[derive(clap::Args)]
pub(crate) struct Doc {
    /// A Markdown (.md) file.
    #[arg(value_name = "path")]
    pub path: PathBuf,
}

/// `name` in each absolute directory on `PATH`, in order.
pub(crate) fn on_path(name: &str) -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .collect()
}
/// The path joined to the current directory. `..` stays for the filesystem to resolve: after
/// a symlink it names the target's parent, not the link's.
pub(crate) fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).with_context(|| {
        Failure::new(
            Kind::Path,
            format!("Cannot resolve path: {}", path.display()),
        )
    })
}
/// The path quoted for a POSIX shell.
pub(crate) fn quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn not_found(path: &Path) -> Failure {
    Failure::new(Kind::Path, format!("Path not found: {}", path.display()))
}
fn not_a_file(path: &Path) -> Failure {
    Failure::new(
        Kind::Path,
        format!("Path is not a file: {}", path.display()),
    )
}
fn not_markdown(path: &Path, command: &str) -> Failure {
    Failure::new(
        Kind::Path,
        format!(
            "Readback {command} can only read .md files: {}",
            path.display()
        ),
    )
}
/// The Markdown document `path` names, or the failure `command` reports.
pub(crate) fn document_path(path: &Path, command: &str) -> Result<DocumentPath> {
    let path = absolute(path)?;
    let target = DocumentPath::resolve(&path).map_err(|error| match error {
        PathError::NotMarkdown(target) => not_markdown(&target, command),
        PathError::NotAFile => not_a_file(&path),
        PathError::Relative | PathError::NotFound => not_found(&path),
    })?;
    Ok(target)
}

/// The file and heading ID in `plan.md#open-questions`, unless a file has that whole name.
/// Look only at the last # in the final component, so both directories and Markdown
/// filenames can contain #.
pub(crate) fn split_heading(path: &Path) -> Option<(PathBuf, &OsStr)> {
    let name = path.file_name()?.as_bytes();
    let at = name.iter().rposition(|&b| b == b'#').filter(|&at| at > 0)?;
    // A heading ID can make the argument longer than a filesystem component. Only an
    // actual entry can take precedence.
    (!path.exists()).then(|| {
        let file = path.with_file_name(OsStr::from_bytes(&name[..at]));
        (file, OsStr::from_bytes(&name[at + 1..]))
    })
}

/// The document for a command that takes the whole file. One given a heading says so rather
/// than calling the file missing.
pub(crate) fn whole_document(path: &Path, command: &str) -> Result<DocumentPath> {
    document_path(path, command).map_err(|error| {
        split_heading(path)
            .filter(|(file, _)| document_path(file, command).is_ok())
            .map_or(error, |(file, heading)| {
                Failure::new(
                    Kind::Path,
                    format!(
                        "readback {command} takes the whole file. Leave off #{}: {}",
                        heading.display(),
                        file.display()
                    ),
                )
                .into()
            })
    })
}

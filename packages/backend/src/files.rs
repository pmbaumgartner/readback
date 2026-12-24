use crate::paths::{self, DocumentPath};
use anyhow::{Context, Result, anyhow};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

pub const MAX_ASSET_BYTES: u64 = 5 * 1024 * 1024;

/// A read refused a file's bytes because they are not valid UTF-8, as the cause of its error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Markdown file is not valid UTF-8.")]
pub struct NotUtf8;

/// A document's bytes as read, with the version token they were read at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSnapshot {
    pub path: DocumentPath,
    pub content: String,
    /// Opaque snapshot token: compare for equality; do not parse its representation.
    pub version: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveResult {
    Saved { snapshot: DocumentSnapshot },
    Conflict { current: DocumentSnapshot },
}

/// The version token of a file's bytes, their SHA-256: any change to the bytes makes a
/// new version, and nothing else does.
fn version(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// The version the document is at on disk.
pub fn file_version(path: &DocumentPath) -> Result<String> {
    Ok(version(
        &fs::read(path.as_path()).with_context(|| reading(path))?,
    ))
}

fn reading(path: &Path) -> String {
    format!("Could not read {}", path.display())
}

/// Markdown is UTF-8; any other bytes are refused rather than replaced, so byte offsets
/// match the file and a save never rewrites what was not understood.
fn decode(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| anyhow::Error::from(NotUtf8))
}
/// A file's text. Read mechanics only: callers retain their own path validation and error
/// presentation.
pub fn read_text(path: &Path) -> Result<String> {
    fs::read(path)
        .map_err(anyhow::Error::from)
        .and_then(decode)
        .with_context(|| reading(path))
}

/// The document as it is on disk.
pub fn read_document(path: &DocumentPath) -> Result<DocumentSnapshot> {
    let bytes = fs::read(path.as_path()).with_context(|| reading(path))?;
    let version = version(&bytes);
    Ok(DocumentSnapshot {
        path: path.clone(),
        content: decode(bytes).with_context(|| reading(path))?,
        version,
    })
}
/// Whether a save first checks that the disk holds the version it expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveIntent<'a> {
    Overwrite,
    IfVersion(&'a str),
}

/// Hold across the read, decision and atomic replacement. The directory survives
/// the rename, unlike a lock on the old file. This coordinates Readback writers
/// across processes without leaving a lock file beside the document.
pub(crate) fn lock_directory(directory: &Path) -> Result<fs::File> {
    let lock = fs::File::open(directory)
        .with_context(|| format!("Could not open {}", directory.display()))?;
    lock.lock()
        .with_context(|| format!("Could not lock {}", directory.display()))?;
    Ok(lock)
}

/// Save the document. Readers see a whole version. Among Readback writers,
/// only one can replace a given version with different content.
pub fn write_document(
    path: &DocumentPath,
    content: &str,
    intent: SaveIntent<'_>,
) -> Result<SaveResult> {
    let _save = lock_directory(path.parent().context("A file path is required.")?)?;
    // Also checks UTF-8, so a save never replaces bytes it could not decode.
    let current = read_document(path)?;
    if let SaveIntent::IfVersion(expected) = intent
        && expected != current.version
    {
        return Ok(SaveResult::Conflict { current });
    }
    // A file that refuses writes refuses the save, though its directory would let the
    // replacement through.
    let saving = || format!("Could not save {}", path.display());
    let permissions = fs::OpenOptions::new()
        .write(true)
        .open(path.as_path())
        .and_then(|file| file.metadata())
        .with_context(saving)?
        .permissions();
    write_atomic(path, content.as_bytes(), permissions).with_context(saving)?;
    Ok(SaveResult::Saved {
        snapshot: DocumentSnapshot {
            path: path.clone(),
            content: content.to_owned(),
            version: version(content.as_bytes()),
        },
    })
}

/// The document's feedback, or None when the document is no longer at `version`.
pub fn review_feedback(path: &DocumentPath, version: &str) -> Result<Option<Feedback>> {
    let snapshot = read_document(path)?;
    if snapshot.version != version {
        return Ok(None);
    }
    let document = readback_core::review_document(&snapshot.content);
    Ok(Some(Feedback {
        message: readback_core::feedback_message(&document, &snapshot.path),
        pending: document.waiting_on(readback_core::WaitsOn::Agent).count(),
        approval_blocker: document.approval_blocker(),
        unanswered_questions: document.unanswered_questions(),
    }))
}
/// A document's feedback at one version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feedback {
    /// The message to the agent.
    pub message: String,
    /// Items in this message, after saving any draft.
    pub pending: usize,
    /// Why approval is unavailable for this version, if anything.
    pub approval_blocker: Option<readback_core::ApprovalBlocker>,
    /// The agent's questions waiting on the reviewer.
    pub unanswered_questions: usize,
}

/// Replace `path` with `bytes` and `permissions` all at once: a reader, or a crash, sees
/// the old file or the new one, never part of either. The bytes go to a private file
/// beside it, synced, then renamed over it; a failure removes that file.
pub fn write_atomic(path: &Path, bytes: &[u8], permissions: fs::Permissions) -> Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| anyhow!("A file path is required."))?;
    let mut output = tempfile::NamedTempFile::new_in(directory)?;
    output.as_file().set_permissions(permissions)?;
    output.write_all(bytes)?;
    output.as_file().sync_all()?;
    output.persist(path).map_err(|e| e.error)?;
    Ok(())
}
fn mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}
pub fn read_asset(path: &Path) -> Result<Asset> {
    let path = paths::canonical_file(path).with_context(|| reading(path))?;
    let mime_type = mime(&path).ok_or_else(|| anyhow!("Only image assets are supported."))?;
    // The read consumes at most one byte beyond the limit, even if the file grows mid-read.
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .and_then(|file| file.take(MAX_ASSET_BYTES + 1).read_to_end(&mut bytes))
        .with_context(|| reading(&path))?;
    if bytes.len() as u64 > MAX_ASSET_BYTES {
        return Err(anyhow!(
            "Image is larger than {} MiB.",
            MAX_ASSET_BYTES / (1024 * 1024)
        ))
        .with_context(|| reading(&path));
    }
    Ok(Asset {
        mime_type: mime_type.into(),
        bytes,
    })
}

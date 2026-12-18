//! Path policies shared by document services.
#![expect(
    clippy::disallowed_methods,
    reason = "this module owns canonicalization"
)]
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

/// Why a path names no file a document service accepts.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("An absolute path is required.")]
    Relative,
    #[error("File not found.")]
    NotFound,
    #[error("Path is not a file.")]
    NotAFile,
    /// The resolved file, which is not Markdown.
    #[error("Not a Markdown file: {}", .0.display())]
    NotMarkdown(PathBuf),
}

/// A canonical path to an existing Markdown file. Hosts resolve request paths
/// once at their boundary; document services accept only this type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DocumentPath(PathBuf);
impl DocumentPath {
    pub fn resolve(path: &Path) -> Result<Self, PathError> {
        let path = canonical_file(path)?;
        if !is_markdown(&path) {
            return Err(PathError::NotMarkdown(path));
        }
        Ok(Self(path))
    }
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}
impl std::ops::Deref for DocumentPath {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::fmt::Display for DocumentPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.display().fmt(f)
    }
}

/// A canonical path to an existing file of any type.
pub fn canonical_file(path: &Path) -> Result<PathBuf, PathError> {
    absolute(path)?;
    let path = fs::canonicalize(path).map_err(|_| PathError::NotFound)?;
    if !fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(PathError::NotAFile);
    }
    Ok(path)
}

fn absolute(path: &Path) -> Result<(), PathError> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err(PathError::Relative)
    }
}

fn canonical_parent(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Path has no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("Path has no file name"))?;
    Ok(fs::canonicalize(parent)?.join(name))
}

fn canonical_or_deleted(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => canonical_parent(path),
        Err(error) => Err(error),
    }
}

/// The canonical path a watch follows for a Markdown file, which may have been deleted:
/// its parent resolves, and the target must still be Markdown and not another kind of file.
pub fn watch_path(path: &Path) -> Result<PathBuf, PathError> {
    absolute(path)?;
    let target = canonical_or_deleted(path).map_err(|_| PathError::NotFound)?;
    if fs::metadata(&target).is_ok_and(|metadata| !metadata.is_file()) {
        return Err(PathError::NotAFile);
    }
    if !is_markdown(&target) {
        return Err(PathError::NotMarkdown(target));
    }
    Ok(target)
}

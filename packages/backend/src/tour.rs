//! The tour: a document that walks a new reviewer through Readback. The app and the CLI
//! write a fresh copy into the profile's data directory for the reviewer to practise on.
use crate::files;
use anyhow::{Context, Result};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// The field guide shared by both readers and their screenshots.
pub const TEXT: &str = include_str!("../../../docs/field-guide.md");

/// Where the copy of the tour lives under the data directory `data_dir`, whose folder for
/// it this creates. The path is canonical, as an open document's is, so its tab is found.
pub fn path(data_dir: &Path) -> Result<PathBuf> {
    let dir = data_dir.join("tour");
    let creating = || format!("Could not create {}", dir.display());
    fs::create_dir_all(&dir).with_context(creating)?;
    #[expect(
        clippy::disallowed_methods,
        reason = "names a file this module writes, not a document it was handed"
    )]
    let canonical = fs::canonicalize(&dir).with_context(creating)?;
    Ok(canonical.join("Readback Tour.md"))
}

/// Write a fresh copy of the tour at [`path`], replacing the last one; its path.
pub fn write(data_dir: &Path) -> Result<PathBuf> {
    let path = path(data_dir)?;
    files::write_atomic(&path, TEXT.as_bytes(), fs::Permissions::from_mode(0o600))
        .with_context(|| format!("Could not write {}", path.display()))?;
    Ok(path)
}

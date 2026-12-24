//! Only read and handoff open at a heading. The document, its watches, saved
//! position and reader pane always use the resolved file alone.
use crate::{
    failure::{Failure, usage},
    paths::{document_path, split_heading},
};
use anyhow::Result;
use readback_backend::files::{self, DocumentSnapshot};
use std::path::{Path, PathBuf};

pub(crate) struct Target {
    pub snapshot: DocumentSnapshot,
    pub slug: Option<String>,
}

impl Target {
    pub(crate) fn resolve(path: &Path, command: &str) -> Result<Self> {
        let (file, slug) = if let Some((file, slug)) = split_heading(path) {
            let slug = slug
                .to_str()
                .ok_or_else(|| usage("A heading must be valid UTF-8."))?;
            if slug.is_empty() || slug.chars().any(char::is_control) {
                return Err(
                    usage("Give a heading after #, for example plan.md#open-questions.").into(),
                );
            }
            (file, Some(slug.to_owned()))
        } else {
            (path.to_owned(), None)
        };
        Ok(Self {
            snapshot: files::read_document(&document_path(&file, command)?)?,
            slug,
        })
    }

    /// Preserve the file's identity when appending a fragment to its canonical path.
    pub(crate) fn path_with_fragment(&self) -> Result<PathBuf> {
        let mut path = self.snapshot.path.as_os_str().to_owned();
        if let Some(slug) = &self.slug {
            path.push("#");
            path.push(slug);
            // A symlink's canonical spelling can collide with another file.
            if Path::new(&path).exists() {
                return Err(usage("The resolved heading target names a different file.").into());
            }
        }
        Ok(path.into())
    }
}

pub(crate) fn missing(slug: &str) -> Failure {
    usage(format!(
        "No heading #{slug}. Open the file without the anchor and press o for Contents."
    ))
}

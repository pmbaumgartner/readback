// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
#![expect(
    clippy::disallowed_methods,
    reason = "tests compare against canonical paths"
)]
use readback_backend::{
    files::*,
    paths::{DocumentPath, PathError},
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};
use tempfile::tempdir;

fn document(directory: &Path, name: &str, content: &str) -> std::path::PathBuf {
    let path = directory.join(name);
    fs::write(&path, content).unwrap();
    fs::canonicalize(path).unwrap()
}
#[test]
fn canonical_paths_allow_other_folders_and_share_symlink_identity() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let path = document(b.path(), "other.MD", "# Title\n");
    let alias = a.path().join("alias.md");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    let resolved = DocumentPath::resolve(&alias).unwrap();
    assert_eq!(resolved.as_path(), path);
    assert_eq!(read_document(&resolved).unwrap().path.as_path(), path);
    assert_eq!(
        DocumentPath::resolve(Path::new("relative.md")),
        Err(PathError::Relative)
    );
    assert_eq!(
        DocumentPath::resolve(&a.path().join("missing.md")),
        Err(PathError::NotFound)
    );
    assert_eq!(DocumentPath::resolve(a.path()), Err(PathError::NotAFile));
    // The error names the target, which is not Markdown, rather than the alias.
    let not_markdown = document(a.path(), "no.txt", "x");
    std::os::unix::fs::symlink(&not_markdown, a.path().join("no.md")).unwrap();
    assert_eq!(
        DocumentPath::resolve(&a.path().join("no.md")),
        Err(PathError::NotMarkdown(not_markdown))
    );
}
#[test]
fn byte_changes_conflict_even_with_identical_metadata() {
    let temp = tempdir().unwrap();
    let path = document(temp.path(), "file.md", "old\n");
    let document = DocumentPath::resolve(&path).unwrap();
    let metadata = fs::metadata(&path).unwrap();
    let modified = metadata.modified().unwrap();
    let before = read_document(&document).unwrap();
    assert_eq!(before.version, file_version(&document).unwrap());
    fs::write(&path, "new\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let after = file_version(&document).unwrap();
    let current = fs::metadata(&path).unwrap();
    assert_eq!(current.modified().unwrap(), modified);
    assert_eq!(current.len(), metadata.len());
    assert_ne!(before.version, after);
    // Even an empty present token remains conditional and cannot overwrite the file.
    for expected in [before.version.as_str(), ""] {
        assert!(
            matches!(write_document(&document, "lost", SaveIntent::IfVersion(expected)).unwrap(), SaveResult::Conflict { current } if current.content == "new\n" && current.version == after)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(file_version(&document).unwrap(), after);
    }
}
#[test]
fn saves_and_reads_are_uncapped() {
    let temp = tempdir().unwrap();
    let path = document(temp.path(), "file.md", "small");
    let document = DocumentPath::resolve(&path).unwrap();
    let large = "x".repeat(8 * 1024 * 1024);
    assert!(matches!(
        write_document(&document, &large, SaveIntent::Overwrite).unwrap(),
        SaveResult::Saved { .. }
    ));
    assert_eq!(read_document(&document).unwrap().content, large);
    assert_eq!(fs::metadata(&path).unwrap().len(), large.len() as u64);
    assert_eq!(read_text(&path).unwrap(), large);
}
#[test]
fn saves_replace_the_whole_file_keep_its_permissions_and_never_overwrite_a_newer_version() {
    let temp = tempdir().unwrap();
    let path = document(temp.path(), "file.md", "initial");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let document = DocumentPath::resolve(&path).unwrap();
    let base = read_document(&document).unwrap().version;
    let contents = ["a".repeat(256 * 1024), "b".repeat(256 * 1024 + 17)];
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        // Another process reading the file sees one whole version or another.
        let reader = scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Acquire) {
                let content = fs::read_to_string(&path).unwrap();
                assert!(
                    content == "initial" || contents.contains(&content),
                    "partial content"
                );
            }
        });
        // Saves from the same version race: one lands, the rest conflict.
        let saves: Vec<_> = (0..8)
            .map(|i| {
                let (document, base, content) = (&document, &base, &contents[i % 2]);
                scope.spawn(move || {
                    write_document(document, content, SaveIntent::IfVersion(base)).unwrap()
                })
            })
            .collect();
        let saved: Vec<_> = saves
            .into_iter()
            .filter_map(|save| match save.join().unwrap() {
                SaveResult::Saved { snapshot } => Some(snapshot),
                SaveResult::Conflict { .. } => None,
            })
            .collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(read_document(&document).unwrap(), saved[0]);
        for i in 0..20 {
            write_document(&document, &contents[i % 2], SaveIntent::Overwrite).unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Release);
        reader.join().unwrap();
    });
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    // Nothing is left beside it.
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}
#[test]
fn independent_writers_save_one_revision_and_keep_every_bookmark() {
    use readback_backend::state::{ReadingPosition, Store};
    use std::{
        env,
        io::{Read, Write},
        process::{self, Command, Stdio},
    };

    // Run this test in separate processes so an in-process mutex cannot pass it.
    const BASE: &str = "READBACK_TEST_RACE_VERSION";
    if let Ok(version) = env::var(BASE) {
        let root = env::current_dir().unwrap();
        let doc = DocumentPath::resolve(&root.join("book.md")).unwrap();
        let writer = process::id().to_string();
        std::io::stdin().read_exact(&mut [0]).unwrap();
        let result = write_document(&doc, &writer, SaveIntent::IfVersion(&version)).unwrap();
        Store::new(&root.join("terminal"))
            .update(|state| {
                // Widen the race between loading and replacing state.json.
                std::thread::sleep(std::time::Duration::from_millis(5));
                state.reading.push(ReadingPosition {
                    path: writer,
                    offset: usize::from(matches!(result, SaveResult::Saved { .. })),
                });
            })
            .unwrap();
        return;
    }

    let temp = tempdir().unwrap();
    let path = document(temp.path(), "book.md", &"x".repeat(512 * 1024));
    let version = file_version(&DocumentPath::resolve(&path).unwrap()).unwrap();
    let mut writers: Vec<_> = (0..6)
        .map(|_| {
            Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "independent_writers_save_one_revision_and_keep_every_bookmark",
                ])
                .env(BASE, &version)
                .current_dir(temp.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in &mut writers {
        child.stdin.take().unwrap().write_all(&[1]).unwrap();
    }
    for child in writers {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    let state = Store::new(&temp.path().join("terminal")).read().unwrap();
    assert_eq!(state.reading.len(), 6);
    let saved: Vec<_> = state.reading.iter().filter(|p| p.offset == 1).collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(fs::read_to_string(path).unwrap(), saved[0].path);
}

#[test]
fn a_file_that_refuses_writes_refuses_the_save() {
    let temp = tempdir().unwrap();
    let path = document(temp.path(), "file.md", "kept\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    // Root opens it for writing anyway, so there is nothing to refuse.
    if fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return;
    }
    let document = DocumentPath::resolve(&path).unwrap();
    let version = read_document(&document).unwrap().version;
    for intent in [SaveIntent::IfVersion(&version), SaveIntent::Overwrite] {
        assert!(write_document(&document, "lost\n", intent).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "kept\n");
    }
}
#[test]
fn invalid_utf8_is_refused_rather_than_replaced() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("file.md");
    let bytes = b"a\xffb{>>hi<<}";
    fs::write(&path, bytes).unwrap();
    let document = DocumentPath::resolve(&path).unwrap();
    let refused = |error: anyhow::Error| error.downcast_ref::<NotUtf8>().is_some();
    assert!(refused(read_document(&document).unwrap_err()));
    // A save checks the current file first, so it cannot replace bytes it never decoded.
    assert!(refused(
        write_document(&document, "a\u{fffd}b", SaveIntent::Overwrite).unwrap_err()
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
#[test]
fn asset_reads_are_image_only_and_limited() {
    let temp = tempdir().unwrap();
    let image = temp.path().join("test.PNG");
    let bytes = b"\x89PNG\r\n\x1a\n\0\xff";
    fs::write(&image, bytes).unwrap();
    let asset = read_asset(&image).unwrap();
    assert_eq!(asset.mime_type, "image/png");
    assert_eq!(asset.bytes, bytes);
    assert!(read_asset(&document(temp.path(), "page.html", "hi")).is_err());
    let huge = temp.path().join("huge.png");
    fs::write(&huge, vec![0u8; MAX_ASSET_BYTES as usize + 1]).unwrap();
    assert!(read_asset(&huge).is_err());
}

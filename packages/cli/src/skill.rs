#![expect(
    clippy::disallowed_methods,
    reason = "resolves the executable and the packaged skill, not documents"
)]
use super::{Failure, Kind};
use anyhow::{Context, Result};
use readback_backend::profile::{self, Package, SKILL_IN_RESOURCES};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
use walkdir::WalkDir;
/// The packaged skill, or the checkout's for a CLI outside a package.
pub(crate) fn source(package: Option<&Package>) -> PathBuf {
    match package {
        Some(package) => package.resource(SKILL_IN_RESOURCES),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(SKILL_IN_RESOURCES),
    }
}
/// Where `skill install` puts the skill by default: the shared `~/.agents/skills`, which
/// Codex, Pi and other agents read, and Claude Code's `~/.claude/skills` when it is set up.
pub(crate) fn default_roots() -> Result<Vec<PathBuf>> {
    let home = profile::home().ok_or_else(|| Failure::new(Kind::Path, "HOME is unavailable."))?;
    let mut roots = vec![home.join(".agents/skills")];
    if home.join(".claude").is_dir() {
        roots.push(home.join(".claude/skills"));
    }
    Ok(roots)
}
/// A skills root's `readback` entry, as `install`, `uninstall` and `doctor` all treat it.
pub(crate) enum Entry {
    /// A symlink, which the skill commands never write through; it points here.
    Link(PathBuf),
    /// A directory whose `SKILL.md` names it `readback`.
    Ours,
    /// Anything else.
    Other,
}
/// What is at `target`, a root's `readback`; `None` when nothing is.
pub(crate) fn entry(target: &Path) -> Option<Entry> {
    if let Ok(link) = fs::read_link(target) {
        return Some(Entry::Link(link));
    }
    if fs::symlink_metadata(target).is_err() {
        return None;
    }
    let ours = fs::read_to_string(target.join("SKILL.md"))
        .is_ok_and(|text| text.lines().any(|line| line == "name: readback"));
    Some(if ours { Entry::Ours } else { Entry::Other })
}
/// What `install` did with one root's `readback` directory.
pub(crate) enum Installed {
    Copied,
    /// The same directory as this earlier root's, through a symlink.
    Same(PathBuf),
    /// A symlink, left alone; it points here.
    Link(PathBuf),
}
/// `path` with its existing part resolved through symlinks.
fn resolve(path: &Path) -> Option<PathBuf> {
    let ancestor = path.ancestors().find(|p| p.exists())?;
    let rest = path.strip_prefix(ancestor).ok()?;
    // Below the deepest existing ancestor, `..` would name a directory that does not exist yet.
    if rest
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(fs::canonicalize(ancestor).ok()?.join(rest))
}

/// One file of the packaged skill: its path in the skill, its permissions and its bytes.
type SkillFile = (PathBuf, fs::Permissions, Vec<u8>);
/// Every file of the packaged skill, read once.
fn load(source: &Path) -> Result<Vec<SkillFile>> {
    const UNREADABLE: &str = "Could not read packaged skill";
    let mut files = Vec::new();
    for entry in WalkDir::new(source).min_depth(1).follow_links(false) {
        let entry = entry.context(UNREADABLE)?;
        // Not followed: a symlink is refused.
        if entry.file_type().is_symlink() {
            return Err(Failure::new(Kind::Io, "Packaged skill contains a symlink").into());
        }
        if entry.file_type().is_dir() {
            continue;
        }
        let path = entry.path().strip_prefix(source).context(UNREADABLE)?;
        let permissions = entry.metadata().context(UNREADABLE)?.permissions();
        let bytes = fs::read(entry.path()).context(UNREADABLE)?;
        files.push((path.to_owned(), permissions, bytes));
    }
    Ok(files)
}
/// Refuse a destination that installing the files under `target` would write through a
/// symlink, or where a file stands for a directory or a directory for a file.
fn validate(files: &[SkillFile], target: &Path) -> Result<()> {
    let check = |path: &Path, dir: bool| -> Result<()> {
        let problem = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // Such as a root that is a file: no copy could succeed.
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Could not read skill path: {}", path.display()));
            }
            Ok(meta) if meta.is_symlink() => "Skill file is a symlink",
            Ok(meta) if meta.is_dir() == dir => return Ok(()),
            Ok(_) if dir => "Skill directory is a file",
            Ok(_) => "Skill file is a directory",
        };
        Err(Failure::new(Kind::Path, format!("{problem}: {}", path.display())).into())
    };
    for (relative, _, _) in files {
        let mut path = target.to_owned();
        check(&path, true)?;
        let mut parts = relative.components().peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            check(&path, parts.peek().is_some())?;
        }
    }
    Ok(())
}
fn copy(files: &[SkillFile], target: &Path) -> Result<()> {
    for (relative, permissions, bytes) in files {
        let path = target.join(relative);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .with_context(|| format!("Could not create skill directory: {}", dir.display()))?;
        }
        readback_backend::files::write_atomic(&path, bytes, permissions.clone())
            .with_context(|| format!("Could not install skill file: {}", path.display()))?;
    }
    Ok(())
}
/// Installs or updates the skill as `readback` in each root, keeping unrelated files. Every
/// root is checked before any is written. Destinations the CLI refuses are path failures; a
/// copy that fails is an I/O failure.
pub(crate) fn install(source: &Path, roots: &[PathBuf]) -> Result<Vec<(PathBuf, Installed)>> {
    let source = fs::canonicalize(source).context("Could not resolve packaged skill")?;
    let files = load(&source)?;
    let mut plan: Vec<(PathBuf, Option<PathBuf>, Installed)> = Vec::new();
    for root in roots {
        let root = super::absolute(root)?;
        let target = root.join("readback");
        if let Some(Entry::Link(link)) = entry(&target) {
            plan.push((target, None, Installed::Link(link)));
            continue;
        }
        let resolved = resolve(&root)
            .ok_or_else(|| {
                Failure::new(
                    Kind::Path,
                    format!("Could not resolve skill directory: {}", root.display()),
                )
            })?
            .join("readback");
        // A destination inside the source would recursively copy itself.
        if resolved.starts_with(&source) {
            return Err(Failure::new(
                Kind::Path,
                "Choose a destination outside the packaged skill.",
            )
            .into());
        }
        let outcome = match plan.iter().find(|(_, r, _)| r.as_ref() == Some(&resolved)) {
            Some((first, _, _)) => Installed::Same(first.clone()),
            None => Installed::Copied,
        };
        plan.push((target, Some(resolved), outcome));
    }
    let copied = || {
        plan.iter()
            .filter(|(_, _, outcome)| matches!(outcome, Installed::Copied))
            .map(|(target, _, _)| target)
    };
    for target in copied() {
        validate(&files, target)?;
    }
    for target in copied() {
        copy(&files, target)?;
    }
    Ok(plan
        .into_iter()
        .map(|(target, _, outcome)| (target, outcome))
        .collect())
}
/// What `uninstall` did with one default root's `readback` directory.
pub(crate) enum Removed {
    Removed,
    /// A symlink, left alone; it points here.
    Link(PathBuf),
}
/// Removes the skill from each default root: a directory whose `SKILL.md` names it
/// `readback`. A symlink is left alone, as `install` leaves it.
pub(crate) fn uninstall() -> Result<Vec<(PathBuf, Removed)>> {
    let mut done = Vec::new();
    for target in default_roots()?
        .into_iter()
        .map(|root| root.join("readback"))
    {
        match entry(&target) {
            Some(Entry::Link(link)) => done.push((target, Removed::Link(link))),
            Some(Entry::Ours) => {
                fs::remove_dir_all(&target)
                    .with_context(|| format!("Could not remove {}", target.display()))?;
                done.push((target, Removed::Removed));
            }
            Some(Entry::Other) | None => {}
        }
    }
    Ok(done)
}
/// A copy of the skill in a default root, as `doctor` reports it.
pub(crate) struct SkillCopy {
    pub(crate) path: PathBuf,
    /// Whether it has the packaged skill's files.
    pub(crate) current: bool,
    /// The symlink's target, for a `readback` symlink that `install` leaves alone.
    pub(crate) link: Option<PathBuf>,
}
/// Each copy of the skill in the default roots; two roots that share a directory list it once.
pub(crate) fn installed(source: &Path) -> Vec<SkillCopy> {
    let Ok(roots) = default_roots() else {
        return Vec::new();
    };
    let files = load(source).ok();
    let mut seen = Vec::new();
    let mut found = Vec::new();
    for path in roots.into_iter().map(|root| root.join("readback")) {
        let Some(entry) = entry(&path) else {
            continue;
        };
        let resolved = fs::canonicalize(&path).ok();
        if resolved.is_some() && seen.contains(&resolved) {
            continue;
        }
        seen.push(resolved);
        let current = files.as_ref().is_some_and(|files| has_files(files, &path));
        let link = match entry {
            Entry::Link(link) => Some(link),
            Entry::Ours | Entry::Other => None,
        };
        found.push(SkillCopy {
            path,
            current,
            link,
        });
    }
    found
}
/// Whether `target` holds every file of the skill with the same bytes.
fn has_files(files: &[SkillFile], target: &Path) -> bool {
    files
        .iter()
        .all(|(relative, _, bytes)| fs::read(target.join(relative)).is_ok_and(|b| b == *bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_symlink_rejects_all_roots_before_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("SKILL.md"), "new").unwrap();
        fs::write(source.join("nested/file"), "new").unwrap();
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        fs::create_dir_all(second.join("readback")).unwrap();
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("file"), "old").unwrap();
        std::os::unix::fs::symlink(&outside, second.join("readback/nested")).unwrap();
        assert!(install(&source, &[first.clone(), second]).is_err());
        assert!(!first.exists());
        assert_eq!(fs::read_to_string(outside.join("file")).unwrap(), "old");
    }

    #[test]
    fn a_file_where_a_directory_goes_or_the_reverse_rejects_all_roots_before_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("SKILL.md"), "new").unwrap();
        fs::write(source.join("nested/file"), "new").unwrap();
        // The second root holds a file where the skill has a directory, the third a
        // directory where it has a file.
        let roots = ["first", "second", "third"].map(|name| tmp.path().join(name));
        fs::create_dir_all(roots[1].join("readback")).unwrap();
        fs::write(roots[1].join("readback/nested"), "old").unwrap();
        fs::create_dir_all(roots[2].join("readback/SKILL.md")).unwrap();
        for collision in [&roots[1], &roots[2]] {
            let Err(failure) = install(&source, &[roots[0].clone(), collision.clone()]) else {
                panic!("installed over a collision");
            };
            assert_eq!(super::super::kind(&failure), Kind::Path);
            assert!(!roots[0].exists());
        }
        assert_eq!(
            fs::read_to_string(roots[1].join("readback/nested")).unwrap(),
            "old"
        );
    }
}

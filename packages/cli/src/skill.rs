#![expect(
    clippy::disallowed_methods,
    reason = "resolves the executable and the packaged skill, not documents"
)]
use crate::{
    agents::Agent,
    failure::{Failure, Kind},
    paths,
};
use anyhow::{Context, Result};
use readback_backend::profile::{Package, SKILL_IN_RESOURCES};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

/// The skill is part of the program, so an installed copy always matches it.
const SKILL: &str = include_str!("../../skill/readback/SKILL.md");
const FILE: &str = "SKILL.md";

/// The packaged skill, or the checkout's for a CLI outside a package. Only
/// `skill path` uses it.
pub(crate) fn source(package: Option<&Package>) -> PathBuf {
    match package {
        Some(package) => package
            .root
            .join(readback_backend::profile::RESOURCES)
            .join(SKILL_IN_RESOURCES),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(SKILL_IN_RESOURCES),
    }
}
/// Where `skill install` puts the skill by default: the shared `~/.agents/skills`, which
/// Codex, Pi and other agents read, and Claude Code's `~/.claude/skills` when it is set up.
pub(crate) fn default_roots() -> Result<Vec<PathBuf>> {
    let mut roots = vec![Agent::Codex.skills()?];
    if Agent::Claude.root()?.is_dir() {
        roots.push(Agent::Claude.skills()?);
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
    let ours = fs::read_to_string(target.join(FILE))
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

/// Refuse a destination that would write through a symlink, or where a file stands
/// for a directory or a directory for a file.
fn validate(target: &Path) -> Result<()> {
    for (path, dir) in [(target.to_owned(), true), (target.join(FILE), false)] {
        let problem = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // Such as a root that is a file: no copy could succeed.
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Could not read skill path: {}", path.display()));
            }
            Ok(meta) if meta.is_symlink() => "Skill file is a symlink",
            Ok(meta) if meta.is_dir() == dir => continue,
            Ok(_) if dir => "Skill directory is a file",
            Ok(_) => "Skill file is a directory",
        };
        return Err(Failure::new(Kind::Path, format!("{problem}: {}", path.display())).into());
    }
    Ok(())
}
fn copy(target: &Path) -> Result<()> {
    fs::create_dir_all(target)
        .with_context(|| format!("Could not create skill directory: {}", target.display()))?;
    let path = target.join(FILE);
    let permissions = fs::Permissions::from_mode(0o644);
    readback_backend::files::write_atomic(&path, SKILL.as_bytes(), permissions)
        .with_context(|| format!("Could not install skill file: {}", path.display()))
}
/// Installs or updates the skill as `readback` in each root, keeping unrelated files. Every
/// root is checked before any is written. Destinations the CLI refuses are path failures; a
/// copy that fails is an I/O failure.
pub(crate) fn install(roots: &[PathBuf]) -> Result<Vec<(PathBuf, Installed)>> {
    let plan = plan(roots)?;
    plan.apply()?;
    Ok(plan.targets)
}

pub(crate) struct Plan {
    pub targets: Vec<(PathBuf, Installed)>,
}

impl Plan {
    /// Automatic setup can update a known release. Only the explicit skill
    /// install command may replace an unrecognized local copy.
    pub(crate) fn check(&self) -> Result<()> {
        for (target, outcome) in &self.targets {
            if matches!(outcome, Installed::Copied) {
                validate(target)?;
            }
            if matches!(outcome, Installed::Link(_)) && !current(target) {
                anyhow::bail!(
                    "The linked skill at {} is not current. Update its target before setup.",
                    target.display()
                );
            }
            if target.join(FILE).exists() && !managed(target) {
                anyhow::bail!(
                    "Kept an unrecognized skill at {}. Review it before using readback skill install to replace it.",
                    target.display()
                );
            }
        }
        Ok(())
    }
    pub(crate) fn apply(&self) -> Result<()> {
        for (target, outcome) in &self.targets {
            if matches!(outcome, Installed::Copied) && !current(target) {
                copy(target)?;
            }
        }
        Ok(())
    }
}

fn managed(target: &Path) -> bool {
    use sha2::{Digest, Sha256};
    // Recognize unmodified copies of earlier bundled skills during upgrades.
    const PREVIOUS: [&str; 4] = [
        "90c01ea35fbabb7ba04445014a837c8dc592999b6433353e4707caec00ac9426",
        "590af2d80b5667b8e99c1ddf130a5e1ad149b50bbe544a12e603db3a15c327cf",
        "3508a8eb8f5c2fea4bd06251726d0be56ea61f770e56658f502b446711e94bda",
        "f4f92b5748cba29d7682dc7bc8397b235e411bc4b162e72d729688a88c3f2323",
    ];
    fs::read(target.join(FILE)).is_ok_and(|text| {
        text == SKILL.as_bytes()
            || PREVIOUS.contains(&format!("{:x}", Sha256::digest(text)).as_str())
    })
}

pub(crate) fn plan(roots: &[PathBuf]) -> Result<Plan> {
    let mut plan: Vec<(PathBuf, Option<PathBuf>, Installed)> = Vec::new();
    for root in roots {
        let root = paths::absolute(root)?;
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
        validate(target)?;
    }
    let targets = plan
        .into_iter()
        .map(|(target, _, outcome)| (target, outcome))
        .collect();
    Ok(Plan { targets })
}
/// What `uninstall` did with one default root's `readback` directory.
pub(crate) enum Removed {
    Deleted,
    Modified,
    /// A symlink, left alone; it points here.
    Link(PathBuf),
}
/// Keep links, modified skills and unrelated files in a shared directory. Without `apply`,
/// only report what would happen.
pub(crate) fn uninstall(apply: bool) -> Result<Vec<(PathBuf, Removed)>> {
    let mut done = Vec::new();
    for target in default_roots()?
        .into_iter()
        .map(|root| root.join("readback"))
    {
        match entry(&target) {
            Some(Entry::Link(link)) => done.push((target, Removed::Link(link))),
            Some(Entry::Ours) => {
                if !managed(&target) || validate(&target).is_err() {
                    done.push((target, Removed::Modified));
                    continue;
                }
                if apply {
                    fs::remove_file(target.join(FILE))?;
                    match fs::remove_dir(&target) {
                        Ok(()) => (),
                        Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => (),
                        Err(e) => return Err(e.into()),
                    }
                }
                done.push((target, Removed::Deleted));
            }
            Some(Entry::Other) | None => {}
        }
    }
    Ok(done)
}
/// A copy of the skill in a default root, as `doctor` reports it.
pub(crate) struct SkillCopy {
    pub(crate) path: PathBuf,
    /// Whether it matches this program's skill.
    pub(crate) current: bool,
    /// The symlink's target, for a `readback` symlink that `install` leaves alone.
    pub(crate) link: Option<PathBuf>,
}
/// Each copy of the skill in the default roots; two roots that share a directory list it once.
pub(crate) fn installed() -> Vec<SkillCopy> {
    let Ok(roots) = default_roots() else {
        return Vec::new();
    };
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
        let current = current(&path);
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
/// Whether `target` holds this program's skill.
pub(crate) fn current(target: &Path) -> bool {
    fs::read(target.join(FILE)).is_ok_and(|text| text == SKILL.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_is_one_file() {
        // The program only includes SKILL.md. Another file would never be installed.
        let names: Vec<_> = fs::read_dir(source(None))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [FILE]);
    }

    #[test]
    fn a_collision_rejects_all_roots_before_writing() {
        let tmp = tempfile::tempdir().unwrap();
        // The second root holds a file where the skill's directory goes, the third a
        // directory where its file goes.
        let roots = ["first", "second", "third"].map(|name| tmp.path().join(name));
        fs::create_dir(&roots[1]).unwrap();
        fs::write(roots[1].join("readback"), "old").unwrap();
        fs::create_dir_all(roots[2].join("readback/SKILL.md")).unwrap();
        for collision in [&roots[1], &roots[2]] {
            let Err(failure) = install(&[roots[0].clone(), collision.clone()]) else {
                panic!("installed over a collision");
            };
            assert_eq!(crate::failure::kind(&failure), Kind::Path);
            assert!(!roots[0].exists());
        }
        assert_eq!(
            fs::read_to_string(roots[1].join("readback")).unwrap(),
            "old"
        );
    }
}

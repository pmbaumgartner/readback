//! `readback uninstall`: removes the installed Readback this CLI belongs to, the
//! `readback` command that launches it, and the agent skill; with `--data`, its app data
//! and logs too.
use super::{Failure, Kind, desktop::DesktopApp, skill};
use anyhow::{Context, Result};
use readback_backend::profile::Package;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The second line of the launcher the macOS installer puts on `PATH` in place of a
/// symlink, naming the app it runs. `install.sh` writes it; uninstall finds launchers by it.
#[cfg(target_os = "macos")]
fn launcher_marker(app: &Path) -> String {
    format!("# Readback launcher for {}", app.display())
}

pub(crate) fn run(package: Option<&Package>, app: &DesktopApp, data: bool) -> Result<()> {
    let Some(package) = package else {
        return Err(Failure::new(
            Kind::Usage,
            "This readback is not part of an installed Readback; there is nothing to uninstall.",
        )
        .into());
    };
    #[cfg(not(target_os = "macos"))]
    if package_managed(&package.root) {
        let slug = package.kind.slug();
        return Err(Failure::new(
            Kind::Usage,
            format!(
                "Your package manager installed Readback. Remove it with: sudo apt remove {slug} (or sudo dnf remove {slug})"
            ),
        )
        .into());
    }
    if app.running() {
        return Err(Failure::new(
            Kind::App,
            "Readback is running. Quit it, then run readback uninstall again.",
        )
        .into());
    }
    remove_package(package)?;
    #[cfg(target_os = "macos")]
    for launcher in launchers(&package.root) {
        remove(&launcher, false)?;
        println!("Removed {}", launcher.display());
    }
    for (target, outcome) in skill::uninstall()? {
        match outcome {
            skill::Removed::Removed => println!("Removed the agent skill: {}", target.display()),
            skill::Removed::Link(link) => {
                println!(
                    "Left {} alone: it links to {}",
                    target.display(),
                    link.display()
                );
            }
        }
    }
    let profile = &app.profile;
    let kept: Vec<&PathBuf> = [&profile.data_dir, &profile.log_dir]
        .into_iter()
        .filter(|dir| dir.exists())
        .collect();
    if data {
        for dir in kept {
            remove(dir, true)?;
            println!("Removed {}", dir.display());
        }
    } else if !kept.is_empty() {
        let quoted: Vec<String> = kept.iter().map(|dir| quote(dir)).collect();
        println!(
            "Kept your open tabs, preferences and logs. To remove them: rm -rf {}",
            quoted.join(" ")
        );
    }
    Ok(())
}

/// Whether apt or dnf installed the package: the .deb and .rpm install to `/usr`, while
/// `install.sh` and the tarball take any other prefix, `/usr/local` among them.
#[cfg(not(target_os = "macos"))]
fn package_managed(root: &Path) -> bool {
    root == Path::new("/usr")
}

/// Move the `.app` to the Trash, where Finder can put it back.
#[cfg(target_os = "macos")]
fn remove_package(package: &Package) -> Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&package.root.to_string_lossy()));
    let mut trashed = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut trashed))
        .map_err(|e| {
            Failure::new(
                Kind::Io,
                format!(
                    "Could not move {} to the Trash: {}",
                    package.root.display(),
                    e.localizedDescription()
                ),
            )
        })?;
    match trashed.and_then(|url| url.path()) {
        Some(path) => println!("Moved {} to the Trash: {path}", package.root.display()),
        None => println!("Moved {} to the Trash", package.root.display()),
    }
    Ok(())
}

/// Delete what the installer or tarball put in the prefix, as the bundler lays it out.
/// `share/readback` goes only once empty: under `~/.local` it is also where the
/// production profile keeps its app data.
#[cfg(not(target_os = "macos"))]
fn remove_package(package: &Package) -> Result<()> {
    use readback_backend::profile::{PackageLayout, RESOURCES};
    let root = &package.root;
    for (path, dir) in PackageLayout::owned(package.kind) {
        remove(&root.join(path), dir)?;
    }
    match fs::remove_dir(root.join(RESOURCES)) {
        Ok(()) => {}
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) => {}
        Err(e) => return Err(e).with_context(|| removing(&root.join(RESOURCES))),
    }
    println!("Removed Readback from {}", root.display());
    Ok(())
}

/// The launchers for `app` in the directories on `PATH` and in `~/.local/bin`.
#[cfg(target_os = "macos")]
fn launchers(app: &Path) -> Vec<PathBuf> {
    let marker = launcher_marker(app);
    let mut candidates = super::on_path("readback");
    if let Some(home) = readback_backend::profile::home().filter(|home| home.is_absolute()) {
        candidates.push(home.join(".local/bin/readback"));
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for candidate in candidates {
        let is_file = fs::symlink_metadata(&candidate).is_ok_and(|m| m.is_file() && m.len() < 4096);
        let is_launcher = is_file
            && fs::read_to_string(&candidate)
                .is_ok_and(|text| text.lines().nth(1) == Some(marker.as_str()));
        if is_launcher && !found.contains(&candidate) {
            found.push(candidate);
        }
    }
    found
}

/// Delete a file or, with `dir`, a directory and what it holds; one already gone is fine.
fn remove(path: &Path, dir: bool) -> Result<()> {
    let removed = if dir {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e).with_context(|| removing(path)),
        _ => Ok(()),
    }
}

fn removing(path: &Path) -> String {
    format!("Could not remove {}", path.display())
}

/// The path quoted for a POSIX shell.
fn quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn only_the_usr_prefix_is_left_to_the_package_manager() {
        assert!(package_managed(Path::new("/usr")));
        assert!(!package_managed(Path::new("/usr/local")));
    }
}

//! Linux: an install prefix tree, relocatable under `/usr`, `/usr/local` or
//! `~/.local`, and from it a tarball, a `.deb` and an `.rpm`.
//!
//! ```text
//! bin/readback                                    the CLI
//! bin/readback-gui                                the app
//! share/applications/<identifier>.desktop
//! share/icons/hicolor/512x512/apps/<identifier>.png
//! share/readback/identifier                       which profile this is
//! share/readback/skill/readback/
//! share/doc/readback/notices/
//! ```
use crate::{Build, Layout, copy, copy_dir, replace, run_command, walk, write};
use anyhow::{Context, Result, bail};
use readback_backend::profile::{self, PackageLayout};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const TARGET: &str = "x86_64-unknown-linux-gnu";
/// Release binaries ship without their symbol tables.
pub(crate) const BUILD_ARGS: &[&str] = &["--config", "profile.release.strip=\"symbols\""];

/// The architecture as the tarball, Debian and RPM name it.
const ARCH: (&str, &str, &str) = ("x86_64", "amd64", "x86_64");

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUMMARY: &str = "A fast, quiet place to read Markdown, and to talk back to it";
const DESCRIPTION: &str = "Readback opens local Markdown files for review: comments, suggestions and labels saved as CriticMarkup in the file itself, and a readback command that hands documents to the app and reads feedback back for an agent.";

/// The prefix tree, named for its archives.
pub(crate) fn layout(profile: profile::Kind) -> Layout {
    Layout {
        name: format!("{}-{VERSION}-linux-{}", profile.slug(), ARCH.0),
        app: PackageLayout::GUI.into(),
        notices: PackageLayout::notices_dir().to_string_lossy().into_owned(),
    }
}

/// Add the desktop entry, icon and identifier, normalize permissions, and make the
/// archives when asked.
pub(crate) fn finish(build: &Build<'_>, tree: &Path) -> Result<()> {
    let profile = build.profile;
    let id = profile.identifier();
    write(
        &tree.join(PackageLayout::desktop(profile)),
        desktop_entry(profile),
    )?;
    copy(
        &build.root.join("packages/gui/assets/icon.png"),
        &tree.join(PackageLayout::icon(profile)),
    )?;
    write(&tree.join(PackageLayout::IDENTIFIER), format!("{id}\n"))?;
    normalize(tree)?;
    if build.archives {
        let glibc = glibc_floor(tree)?;
        tarball(&build.out, &layout(profile).name)?;
        deb(build, tree, &glibc)?;
        rpm(build, tree, &glibc)?;
    }
    Ok(())
}

/// The desktop entry. Its file name, `Icon` and `StartupWMClass` are the identifier,
/// which the window also gives as its app id.
fn desktop_entry(profile: profile::Kind) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={name}\n\
         GenericName=Markdown Review\n\
         Comment={SUMMARY}\n\
         Exec=readback-gui %F\n\
         Icon={id}\n\
         Terminal=false\n\
         MimeType=text/markdown;\n\
         Categories=Office;TextEditor;\n\
         StartupWMClass={id}\n",
        name = profile.name(),
        id = profile.identifier(),
    )
}

/// Directories and executables 0755, everything else 0644, whatever the umask was. A
/// symlink is left alone: setting its mode would set its target's.
fn normalize(dir: &Path) -> Result<()> {
    let set = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .with_context(|| format!("Cannot set permissions on {}", path.display()))
    };
    set(dir, 0o755)?;
    for (path, meta) in walk(dir)? {
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() || path.parent().is_some_and(|p| p.ends_with("bin")) {
            set(&path, 0o755)?;
        } else {
            set(&path, 0o644)?;
        }
    }
    Ok(())
}

/// `<stem>.tar.gz`: the tree under one top directory, owned by root.
fn tarball(out: &Path, stem: &str) -> Result<()> {
    let archive = out.join(format!("{stem}.tar.gz"));
    replace(&archive)?;
    run_command(
        Command::new("tar")
            .args(["--owner=0", "--group=0", "--numeric-owner", "-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(out)
            .arg(stem),
    )
}

/// The runtime libraries the app loads itself, as Debian names them: the keyboard map,
/// Wayland or X11, and EGL or Vulkan for the GPU.
const DEB_DEPENDS: &str =
    "libgcc-s1, libxkbcommon0, libwayland-client0 | libx11-6, libegl1 | libvulkan1";
const DEB_RECOMMENDS: &str = "libwayland-egl1, libxkbcommon-x11-0, libx11-xcb1, libxcursor1, libxrandr2, libxi6, libegl-mesa0, xdg-desktop-portal";

/// `<slug>_<version>_<arch>.deb`, installing the tree under `/usr`.
fn deb(build: &Build<'_>, tree: &Path, glibc: &str) -> Result<()> {
    let slug = build.profile.slug();
    let stage = deb_stage(build, tree, glibc)?;
    let deb = build.out.join(format!("{slug}_{VERSION}_{}.deb", ARCH.1));
    replace(&deb)?;
    run_command(
        Command::new("dpkg-deb")
            .args(["--build", "--root-owner-group"])
            .arg(&stage)
            .arg(&deb),
    )?;
    replace(&stage)
}

/// The directory `dpkg-deb` packs: the tree under `usr`, and `DEBIAN/control`.
fn deb_stage(build: &Build<'_>, tree: &Path, glibc: &str) -> Result<PathBuf> {
    let slug = build.profile.slug();
    let stage = build.out.join(format!("{slug}-deb"));
    replace(&stage)?;
    copy_dir(tree, &stage.join("usr"))?;
    let size_kib = disk_usage(tree)? / 1024 + 1;
    write(
        &stage.join("DEBIAN/control"),
        format!(
            "Package: {slug}\n\
             Version: {VERSION}\n\
             Architecture: {arch}\n\
             Maintainer: Readback <noreply@readback.invalid>\n\
             Installed-Size: {size_kib}\n\
             Depends: libc6 (>= {glibc}), {DEB_DEPENDS}\n\
             Recommends: {DEB_RECOMMENDS}\n\
             Section: editors\n\
             Priority: optional\n\
             Description: {SUMMARY}\n {DESCRIPTION}\n",
            arch = ARCH.1,
        ),
    )?;
    // Copying made its directories under the umask; the package installs their modes.
    normalize(&stage)?;
    Ok(stage)
}

/// The same libraries as Fedora and openSUSE name them.
const RPM_REQUIRES: &str = "libgcc, libxkbcommon, (mesa-libEGL or vulkan-loader)";
const RPM_RECOMMENDS: &str = "libxkbcommon-x11, libXcursor, libXrandr, libXi, xdg-desktop-portal";

/// `<slug>-<version>-1.<arch>.rpm`, installing the tree under `/usr`.
fn rpm(build: &Build<'_>, tree: &Path, glibc: &str) -> Result<()> {
    let profile = build.profile;
    let top = build.out.join(format!("{}-rpm", profile.slug()));
    replace(&top)?;
    let spec = top.join("readback.spec");
    write(
        &spec,
        format!(
            "Name: {slug}\n\
             Version: {version}\n\
             Release: 1\n\
             Summary: {SUMMARY}\n\
             License: MIT\n\
             BuildArch: {arch}\n\
             AutoReqProv: no\n\
             Requires: glibc >= {glibc}\n\
             Requires: {RPM_REQUIRES}\n\
             Recommends: {RPM_RECOMMENDS}\n\
             %global debug_package %{{nil}}\n\
             %global __os_install_post %{{nil}}\n\
             \n\
             %description\n\
             {DESCRIPTION}\n\
             \n\
             %install\n\
             mkdir -p %{{buildroot}}/usr\n\
             cp -a \"$READBACK_TREE/.\" %{{buildroot}}/usr/\n\
             \n\
             %files\n\
             /usr/{cli}\n\
             /usr/{gui}\n\
             /usr/{desktop}\n\
             /usr/{icon}\n\
             /usr/{resources}\n\
             /usr/{docs}\n",
            slug = profile.slug(),
            version = VERSION.replace('-', "~"),
            arch = ARCH.2,
            cli = PackageLayout::CLI,
            gui = PackageLayout::GUI,
            desktop = PackageLayout::desktop(profile).display(),
            icon = PackageLayout::icon(profile).display(),
            resources = PackageLayout::RESOURCES,
            docs = PackageLayout::DOCS,
        ),
    )?;
    let define = |name: &str, value: &Path| format!("{name} {}", value.display());
    run_command(
        Command::new("rpmbuild")
            .env("READBACK_TREE", tree)
            .arg("-bb")
            .args(["--define", &define("_topdir", &top)])
            .args(["--define", &define("_rpmdir", &build.out)])
            .args([
                "--define",
                "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm",
            ])
            .arg(&spec),
    )?;
    replace(&top)
}

/// The newest glibc symbol version the tree's binaries need, such as `2.35`: the
/// oldest glibc they run on, which depends on where they were built.
fn glibc_floor(tree: &Path) -> Result<String> {
    let mut newest: Option<(u32, u32)> = None;
    for name in [PackageLayout::CLI, PackageLayout::GUI] {
        let output = std::process::Command::new("readelf")
            .args(["--version-info", "--wide"])
            .arg(tree.join(name))
            .env("LC_ALL", "C")
            .output()
            .context("Cannot run readelf")?;
        if !output.status.success() {
            bail!("readelf failed for {name}");
        }
        newest = newest.max(required_glibc(&String::from_utf8_lossy(&output.stdout)));
    }
    let (major, minor) = newest.context("The binaries name no glibc version")?;
    Ok(format!("{major}.{minor}"))
}

// Only version requirements count, not definitions or incidental string data.
fn required_glibc(info: &str) -> Option<(u32, u32)> {
    let mut lines = info.lines();
    lines.find(|line| line.starts_with("Version needs section"))?;
    lines
        .take_while(|line| !line.starts_with("Version "))
        .filter_map(|line| {
            let (_, name) = line.split_once("Name: GLIBC_")?;
            let mut parts = name.split_whitespace().next()?.split('.');
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        })
        .max()
}

/// The bytes of every file under `dir`.
fn disk_usage(dir: &Path) -> Result<u64> {
    Ok(walk(dir)?
        .iter()
        .filter(|(_, meta)| meta.is_file())
        .map(|(_, meta)| meta.len())
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizing_never_changes_a_symlink_target() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::write(&outside, "private").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o600)).unwrap();
        let tree = dir.path().join("tree");
        std::fs::create_dir(&tree).unwrap();
        std::os::unix::fs::symlink(&outside, tree.join("link")).unwrap();
        normalize(&tree).unwrap();
        let mode = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn deb_directories_are_world_readable_under_a_restrictive_umask() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        write(&tree.join(PackageLayout::CLI), "cli").unwrap();
        normalize(&tree).unwrap();
        let build = Build {
            root: dir.path(),
            profile: profile::Kind::Test,
            release: dir.path().join("release"),
            out: dir.path().join("out"),
            archives: true,
        };
        // SAFETY: umask only sets the process's file mode mask.
        let umask = unsafe { libc::umask(0o077) };
        let stage = deb_stage(&build, &tree, "2.35");
        // SAFETY: as above, restoring the mask.
        unsafe { libc::umask(umask) };
        let stage = stage.unwrap();
        for dir in [
            stage.join("usr"),
            stage.join("usr/bin"),
            stage.join("DEBIAN"),
        ] {
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755, "{}", dir.display());
        }
    }

    #[test]
    fn glibc_uses_requirements_only() {
        assert_eq!(
            required_glibc(
                "Version definition section
 Name: GLIBC_99.0
Version needs section
 Name: GLIBC_2.17
 Name: GLIBC_2.34
"
            ),
            Some((2, 34))
        );
    }
}

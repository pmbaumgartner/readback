//! Package one independently versioned product for the current platform.
//! cargo run -p readback-bundle -- production --product terminal --out dist --archives
#[cfg(not(target_os = "macos"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod notices;

#[cfg(not(target_os = "macos"))]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;

use anyhow::{Context, Result, bail};
use readback_backend::profile::{self, InstallRecord, Product, SKILL_IN_RESOURCES};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use walkdir::WalkDir;

/// What a platform packages: the checkout, the profile, the release binaries and where
/// the result goes.
pub(crate) struct Build<'a> {
    pub(crate) root: &'a Path,
    pub(crate) profile: profile::Kind,
    pub(crate) product: Product,
    pub(crate) version: String,
    pub(crate) release: PathBuf,
    pub(crate) out: PathBuf,
    /// Also make the downloadable archives.
    pub(crate) archives: bool,
}

impl Build<'_> {
    fn slug(&self) -> String {
        format!("{}-{}", self.profile.slug(), self.product.name())
    }

    fn stem(&self) -> String {
        format!("{}-{}-{}", self.slug(), self.version, platform::PLATFORM)
    }
}

fn crate_name(product: Product) -> &'static str {
    match product {
        Product::Terminal => "readback-cli",
        Product::Desktop => "readback-gui",
    }
}

/// The bundler's own version is unrelated to either shipped product.
fn product_version(root: &Path, product: Product) -> Result<String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !output.status.success() {
        bail!("cargo metadata failed");
    }
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    metadata["packages"]
        .as_array()
        .context("Missing package metadata")?
        .iter()
        .find(|p| p["name"] == crate_name(product))
        .and_then(|p| p["version"].as_str())
        .map(str::to_owned)
        .context("Missing product version")
}

fn main() -> ExitCode {
    match run() {
        Ok(app) => {
            println!("Built {}", app.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("readback-bundle: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Where cargo puts what it builds; a relative CARGO_TARGET_DIR is from the root.
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| root.join("target"), |dir| root.join(dir));
    let mut profile = profile::Kind::Production;
    let mut out = target.join("bundle");
    let mut archives = false;
    let mut product = Product::Terminal;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--out" {
            // Absolute, since rpmbuild runs the spec's commands in its own directory.
            let dir = args.next().context("--out needs a directory")?;
            out = std::path::absolute(&dir).with_context(|| format!("Cannot resolve {dir}"))?;
        } else if arg == "--product" {
            product = match args.next().as_deref() {
                Some("terminal") => Product::Terminal,
                Some("desktop") => Product::Desktop,
                _ => bail!("--product needs terminal or desktop"),
            };
        } else if arg == "--archives" {
            archives = true;
        } else {
            profile = profile::Kind::from_name(&arg).with_context(|| {
                format!("Unknown profile {arg}: use production, development or test")
            })?;
        }
    }
    run_command(
        Command::new(env!("CARGO"))
            .current_dir(&root)
            .args([
                "build",
                "--locked",
                "--release",
                "--target",
                platform::TARGET,
            ])
            .args(platform::BUILD_ARGS)
            .args(["-p", crate_name(product)]),
    )?;
    assemble(&Build {
        root: &root,
        profile,
        product,
        version: product_version(&root, product)?,
        release: target.join(platform::TARGET).join("release"),
        out,
        archives,
    })
}

/// Both Terminal packages and Linux Desktop use a relocatable prefix.
fn assemble(build: &Build<'_>) -> Result<PathBuf> {
    let bundle = cfg!(target_os = "macos") && build.product == Product::Desktop;
    let name = build.profile.name();
    let (package, executable, resources) = if bundle {
        (
            build.out.join(format!("{name}.app")),
            format!("Contents/MacOS/{name}"),
            "Contents/Resources",
        )
    } else {
        (
            build.out.join(build.stem()),
            build.product.executable().into(),
            build.product.resources(),
        )
    };
    replace(&package)?;
    let binary = match build.product {
        Product::Terminal => "readback",
        Product::Desktop => "readback-gui",
    };
    copy(&build.release.join(binary), &package.join(&executable))?;
    let resources = package.join(resources);
    write(
        &resources.join(InstallRecord::IDENTIFIER),
        format!("{}\n", build.profile.identifier()),
    )?;
    write(
        &resources.join(InstallRecord::VERSION),
        format!("{}\n", build.version),
    )?;
    if build.product == Product::Terminal {
        copy_dir(
            &build.root.join("packages/skill/readback"),
            &resources.join(SKILL_IN_RESOURCES),
        )?;
    }
    notices::assemble(build, platform::TARGET, &resources.join("notices"))?;
    platform::finish(build, &package)?;
    Ok(package)
}

pub(crate) fn run_command(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("Cannot run {:?}", command.get_program()))?;
    if !status.success() {
        bail!("{:?} failed: {status}", command.get_program());
    }
    Ok(())
}

/// Remove an earlier build's output at `path`, if any.
pub(crate) fn replace(path: &Path) -> Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };
    let removed = if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    removed.with_context(|| format!("Cannot replace {}", path.display()))
}

/// Write `bytes` to `path`, creating its directory.
pub(crate) fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    create_parent(path)?;
    std::fs::write(path, bytes).with_context(|| format!("Cannot write {}", path.display()))
}

pub(crate) fn copy(from: &Path, to: &Path) -> Result<()> {
    create_parent(to)?;
    std::fs::copy(from, to)
        .map(drop)
        .with_context(|| format!("Cannot copy {}", from.display()))
}

fn create_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(dir) => {
            std::fs::create_dir_all(dir).with_context(|| format!("Cannot create {}", dir.display()))
        }
        None => Ok(()),
    }
}

/// Copy every file under `from` to the same place under `to`. A symlink is refused:
/// a package holds only what is under `from`.
pub(crate) fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    for (path, meta) in walk(from)? {
        if meta.is_symlink() {
            bail!("Cannot package the symlink {}", path.display());
        }
        if meta.is_file() {
            let relative = path.strip_prefix(from)?;
            copy(&path, &to.join(relative))?;
        }
    }
    Ok(())
}

/// Every directory, file and symlink under `dir`, each directory before what it holds,
/// with its own metadata: a symlink is neither followed nor described by its target.
pub(crate) fn walk(dir: &Path) -> Result<Vec<(PathBuf, fs::Metadata)>> {
    let reading = |path: &Path| format!("Cannot read {}", path.display());
    WalkDir::new(dir)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .map(|entry| {
            let entry = entry.with_context(|| reading(dir))?;
            let meta = entry.metadata().with_context(|| reading(entry.path()))?;
            Ok((entry.into_path(), meta))
        })
        .collect()
}

#[cfg(test)]
mod walk_tests {
    #[test]
    fn copy_dir_never_copies_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(dir.path().join("private"), "private").unwrap();
        std::os::unix::fs::symlink(dir.path().join("private"), from.join("link")).unwrap();
        assert!(super::copy_dir(&from, &to).is_err());
        assert!(!to.join("link").exists());
    }
}

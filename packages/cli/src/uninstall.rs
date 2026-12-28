//! Remove only the selected product's owned files from the current prefix.
use crate::{
    confirm::{Confirmation, Prompt},
    desktop::DesktopApp,
    failure::{Failure, Kind},
    installation,
    paths::quote,
    skill,
};
use anyhow::{Context, Result};
use readback_backend::profile::{InstallRecord, Package, Product};
use std::{fs, io, path::Path};

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Remove only Readback Desktop. Quit the app first.
    #[arg(long, conflicts_with_all = ["all", "data"])]
    desktop: bool,
    /// Remove both Readback and Desktop.
    #[arg(long)]
    all: bool,
    /// Also delete shared application data and logs. Keeps your configuration file.
    #[arg(long)]
    data: bool,
    #[command(flatten)]
    confirmation: Confirmation,
}

/// The same steps preview a removal and make it, so the two can't differ.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Preview,
    Apply,
}

impl Pass {
    fn removed(self, what: std::fmt::Arguments<'_>) {
        match self {
            Self::Preview => println!("Remove {what}"),
            Self::Apply => println!("Removed {what}"),
        }
    }

    fn kept(self, what: std::fmt::Arguments<'_>) {
        match self {
            Self::Preview => println!("Keep {what}"),
            Self::Apply => println!("Kept {what}"),
        }
    }

    /// Delete a file or, with `dir`, a directory and what it holds. One already gone is fine.
    fn delete(self, path: &Path, dir: bool) -> Result<()> {
        if self == Self::Preview {
            return Ok(());
        }
        let removed = if dir {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match removed {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(e).with_context(|| format!("Could not remove {}", path.display()))
            }
            _ => Ok(()),
        }
    }
}

pub(crate) fn run(package: Option<&Package>, args: &Args) -> Result<i32> {
    let Some(package) = package else {
        return Err(Failure::new(
            Kind::Usage,
            "This readback is not part of an installed Readback; there is nothing to uninstall.",
        )
        .into());
    };
    #[cfg(not(target_os = "macos"))]
    if package_managed(&package.root) {
        let slug = match (args.desktop, args.all) {
            (true, _) => "readback-desktop",
            (_, true) => "readback-terminal readback-desktop",
            _ => "readback-terminal",
        };
        return Err(Failure::new(
            Kind::Usage,
            format!(
                "Your package manager installed Readback. Remove it with: sudo apt remove {slug} (or sudo dnf remove {slug})"
            ),
        )
        .into());
    }
    let interactive = args.confirmation.interactive("uninstall")?;
    if (args.desktop || args.all || args.data) && DesktopApp::new(Some(package))?.status().is_ok() {
        return Err(Failure::new(
            Kind::App,
            "Readback is running. Quit it, then run readback uninstall again.",
        )
        .into());
    }
    if !args.confirmation.yes {
        uninstall(package, args, Pass::Preview)?;
        if !interactive || !Prompt::Plain.ask("Remove these?", false)? {
            println!("Nothing was removed.");
            return Ok(0);
        }
    }
    uninstall(package, args, Pass::Apply)?;
    Ok(0)
}

fn uninstall(package: &Package, args: &Args, pass: Pass) -> Result<()> {
    if args.desktop || args.all {
        remove_desktop(package, args.desktop, pass)?;
        if args.desktop {
            return Ok(());
        }
    }
    remove_instructions(pass)?;
    let skills = skill::uninstall(pass == Pass::Apply)?;
    let link = package
        .root
        .join(Product::Terminal.resources())
        .join(InstallRecord::COMMAND_LINK);
    if let Ok(path) = fs::read_to_string(link) {
        let path = Path::new(path.trim_end());
        if path.is_absolute()
            && fs::read_link(path)
                .is_ok_and(|p| p == package.root.join(Product::Terminal.executable()))
        {
            pass.delete(path, false)?;
            pass.removed(format_args!("the command link: {}", path.display()));
        }
    }
    remove_prefix(package, Product::Terminal, pass)?;
    for (target, outcome) in skills {
        let target = target.display();
        match outcome {
            skill::Removed::Modified => pass.kept(format_args!("modified skill: {target}")),
            skill::Removed::Deleted => pass.removed(format_args!("the agent skill: {target}")),
            skill::Removed::Link(link) => {
                pass.kept(format_args!("{target}, which links to {}", link.display()))
            }
        }
    }
    let profile = installation::user_profile(Some(package))?;
    let config = crate::config::path(&profile)?;
    if config.exists() {
        pass.kept(format_args!("your configuration: {}", config.display()));
    }
    let found = [&profile.data_dir, &profile.log_dir]
        .into_iter()
        .filter(|dir| dir.exists());
    if args.data {
        for dir in found {
            pass.delete(dir, true)?;
            pass.removed(format_args!("application data: {}", dir.display()));
        }
        return Ok(());
    }
    let quoted: Vec<String> = found.map(|dir| quote(dir)).collect();
    if !quoted.is_empty() {
        let quoted = quoted.join(" ");
        // The command that could remove them with --data is gone after this.
        let how = match pass {
            Pass::Preview => "Add --data to remove them:",
            Pass::Apply => "To remove them: rm -rf",
        };
        pass.kept(format_args!(
            "your open tabs, preferences and logs. {how} {quoted}"
        ));
    }
    Ok(())
}

/// Remove what setup added to each agent, except what the user has since edited.
fn remove_instructions(pass: Pass) -> Result<()> {
    for agent in crate::agents::SUPPORTED {
        let instruction = match agent.instruction() {
            Ok(instruction) => instruction,
            Err(e) => {
                eprintln!("Skipped {} instructions: {e:#}", agent.name());
                continue;
            }
        };
        if let Some(edit) = instruction.plan(true) {
            if pass == Pass::Apply {
                edit.apply()?;
            }
            pass.removed(format_args!(
                "Readback instructions from {}",
                edit.path.display()
            ));
        } else if instruction.status != "missing" {
            pass.kept(format_args!(
                "{} ({})",
                instruction.path.display(),
                instruction.status
            ));
        }
    }
    match crate::agents::CodexRule::find() {
        Ok(rule) => {
            if let Some(edit) = rule.plan(true) {
                if pass == Pass::Apply {
                    edit.apply()?;
                }
                pass.removed(format_args!("the Codex rule: {}", edit.path.display()));
            } else if rule.status != "missing" {
                pass.kept(format_args!("{} ({})", rule.path.display(), rule.status));
            }
        }
        Err(e) => eprintln!("Skipped the Codex rule: {e:#}"),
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

fn remove_desktop(package: &Package, required: bool, pass: Pass) -> Result<()> {
    let record = package.root.join(Product::Desktop.resources());
    if !record.try_exists()? && !required {
        return Ok(());
    }
    if !fs::read_to_string(record.join(InstallRecord::IDENTIFIER))
        .is_ok_and(|id| id.trim() == package.kind.identifier())
    {
        anyhow::bail!("No matching Desktop installation in this prefix.");
    }
    #[cfg(target_os = "macos")]
    {
        let path = fs::read_to_string(record.join(InstallRecord::APP_PATH))?;
        let path = Path::new(path.trim_end());
        if path.try_exists()? {
            let app = Package::of(path)?
                .filter(|p| p.root == path && path.is_absolute() && p.kind == package.kind)
                .context("Unrecognized Desktop app")?;
            match pass {
                Pass::Preview => println!("Move {} to the Trash", app.root.display()),
                Pass::Apply => remove_package(&app)?,
            }
        }
        pass.delete(&record, true)?;
    }
    #[cfg(not(target_os = "macos"))]
    remove_prefix(package, Product::Desktop, pass)?;
    Ok(())
}

fn remove_prefix(package: &Package, product: Product, pass: Pass) -> Result<()> {
    for (path, dir) in product.owned(package.kind) {
        pass.delete(&package.root.join(path), dir)?;
    }
    pass.removed(format_args!(
        "Readback {} from {}",
        product.name(),
        package.root.display()
    ));
    Ok(())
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

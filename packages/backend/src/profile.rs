//! Both readers use the same profile and socket but own separate installations.
use anyhow::{Context, Result, anyhow, bail};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

pub const PRODUCTION: &str = "com.readback.app";
pub const DEVELOPMENT: &str = "com.readback.app.dev";
pub const TEST: &str = "com.readback.app.test";

/// Terminal archives have the same layout on both platforms.
pub const RESOURCES: &str = "share/readback-terminal";
pub const PACKAGED_CLI: &str = "bin/readback";
pub const SKILL_IN_RESOURCES: &str = "skill/readback";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Terminal,
    Desktop,
}

impl Product {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Desktop => "desktop",
        }
    }

    pub const fn resources(self) -> &'static str {
        match self {
            Self::Terminal => RESOURCES,
            Self::Desktop => "share/readback-desktop",
        }
    }

    pub const fn executable(self) -> &'static str {
        match self {
            Self::Terminal => PACKAGED_CLI,
            Self::Desktop => PackageLayout::GUI,
        }
    }

    /// Only these prefix entries belong to the product. User data lives separately.
    pub fn owned(self, kind: Kind) -> Vec<(PathBuf, bool)> {
        let mut paths = vec![
            (self.executable().into(), false),
            (self.resources().into(), true),
        ];
        if self == Self::Desktop {
            paths.push((PackageLayout::desktop(kind), false));
            paths.push((PackageLayout::icon(kind), false));
        }
        paths
    }
}

/// Files an installation keeps in its product's resources. `install.sh` reads and
/// writes the same names.
pub struct InstallRecord;

impl InstallRecord {
    /// The profile's identifier.
    pub const IDENTIFIER: &str = "identifier";
    pub const VERSION: &str = "version";
    /// Where the installer put the macOS app.
    pub const APP_PATH: &str = "app-path";
    /// The command's link in a directory outside the prefix.
    pub const COMMAND_LINK: &str = "command-link";
}

pub struct PackageLayout;

impl PackageLayout {
    pub const GUI_NAME: &str = "readback-gui";
    pub const GUI: &str = "bin/readback-gui";

    pub fn desktop(kind: Kind) -> PathBuf {
        format!("share/applications/{}.desktop", kind.identifier()).into()
    }

    pub fn icon(kind: Kind) -> PathBuf {
        format!("share/icons/hicolor/512x512/apps/{}.png", kind.identifier()).into()
    }
}

/// The three Readback profiles, each with its own identifier, data, socket and logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Production,
    Development,
    Test,
}

impl Kind {
    pub fn from_identifier(identifier: &str) -> Option<Self> {
        match identifier {
            PRODUCTION => Some(Self::Production),
            DEVELOPMENT => Some(Self::Development),
            TEST => Some(Self::Test),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "production" => Some(Self::Production),
            "development" => Some(Self::Development),
            "test" => Some(Self::Test),
            _ => None,
        }
    }

    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Production => PRODUCTION,
            Self::Development => DEVELOPMENT,
            Self::Test => TEST,
        }
    }

    /// The package and archive name: `readback`, `readback-dev` or `readback-test`.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Production => "readback",
            Self::Development => "readback-dev",
            Self::Test => "readback-test",
        }
    }

    /// The profile's directory under the data and log roots.
    pub const fn directory_name(self) -> &'static str {
        if cfg!(target_os = "macos") {
            self.identifier()
        } else {
            self.slug()
        }
    }

    /// The display name: the window title, the app bundle and the desktop entry, which
    /// tell development and test builds apart.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Production => "Readback",
            Self::Development => "Readback Dev",
            Self::Test => "Readback Test",
        }
    }
}

/// The installed package an executable belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub kind: Kind,
    /// The install prefix, or the app bundle for a macOS desktop.
    pub root: PathBuf,
}

impl Package {
    /// The package around the running executable, if it is in one.
    pub fn current() -> Result<Option<Self>> {
        Self::of(&current_exe()?)
    }

    /// The package around `exe`, a resolved executable path, if it is in one.
    #[cfg(target_os = "macos")]
    pub fn of(exe: &Path) -> Result<Option<Self>> {
        let Some(root) = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
        else {
            return Ok(None);
        };
        let info = plist::Value::from_file(root.join("Contents/Info.plist"))
            .context("Malformed bundle identity")?;
        let id = info
            .as_dictionary()
            .and_then(|d| d.get("CFBundleIdentifier"))
            .and_then(plist::Value::as_string)
            .ok_or_else(|| anyhow!("Missing bundle identity."))?;
        Self::known(id, root).map(Some)
    }

    /// The package around `exe`, a resolved executable path, if it is in one.
    #[cfg(not(target_os = "macos"))]
    pub fn of(exe: &Path) -> Result<Option<Self>> {
        Self::in_prefix(exe, Product::Desktop)
    }

    fn in_prefix(exe: &Path, product: Product) -> Result<Option<Self>> {
        let Some(root) = exe.parent().and_then(Path::parent) else {
            return Ok(None);
        };
        if exe.strip_prefix(root).ok() != Some(Path::new(product.executable())) {
            return Ok(None);
        }
        let id = match std::fs::read_to_string(
            root.join(product.resources())
                .join(InstallRecord::IDENTIFIER),
        ) {
            Ok(id) => id,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).context("Malformed package identity"),
        };
        Self::known(id.trim(), root).map(Some)
    }

    fn known(id: &str, root: &Path) -> Result<Self> {
        let Some(kind) = Kind::from_identifier(id) else {
            bail!("Unknown package identity: {id}");
        };
        Ok(Self {
            kind,
            root: root.to_owned(),
        })
    }

    pub fn of_cli(cli: &Path) -> Result<Option<Self>> {
        Self::in_prefix(cli, Product::Terminal)
    }
}

/// The running executable with every symlink resolved.
pub fn current_exe() -> Result<PathBuf> {
    let exe = env::current_exe().context("Cannot locate executable")?;
    #[expect(
        clippy::disallowed_methods,
        reason = "resolves the executable, not a document"
    )]
    std::fs::canonicalize(exe).context("Cannot resolve executable")
}

/// The user's home directory, if `HOME` names one.
pub fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// One profile's places on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub kind: Kind,
    /// App state and the CLI socket; `READBACK_DATA_DIR` overrides it.
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    /// Whether `READBACK_DATA_DIR` chose the data directory.
    pub isolated: bool,
}

impl Profile {
    /// The profile for `kind`, placed by the environment.
    pub fn new(kind: Kind) -> Result<Self> {
        Self::with_env(kind, |name| env::var_os(name))
    }

    /// The profile for `kind`, placed by the variables `var` reads.
    fn with_env(kind: Kind, var: impl Fn(&str) -> Option<OsString>) -> Result<Self> {
        let var = |name: &str| var(name).filter(|v| !v.is_empty());
        let home = var("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("HOME is unavailable."))?;
        let (data, logs) = roots(&home, &var);
        let name = kind.directory_name();
        let chosen = var("READBACK_DATA_DIR").map(PathBuf::from);
        Ok(Self {
            kind,
            isolated: chosen.is_some(),
            data_dir: chosen.unwrap_or_else(|| data.join(name)),
            log_dir: logs.join(name),
        })
    }

    /// The app's socket, which the CLI talks to.
    pub fn socket(&self) -> PathBuf {
        self.data_dir.join(crate::socket::FILE)
    }
}

/// The directories that hold each profile's data and logs.
#[cfg(target_os = "macos")]
fn roots(home: &Path, _var: &impl Fn(&str) -> Option<OsString>) -> (PathBuf, PathBuf) {
    (
        home.join("Library/Application Support"),
        home.join("Library/Logs"),
    )
}

/// The directories that hold each profile's data and logs: the XDG data and state
/// homes. Relative values are invalid there and are ignored.
#[cfg(not(target_os = "macos"))]
fn roots(home: &Path, var: &impl Fn(&str) -> Option<OsString>) -> (PathBuf, PathBuf) {
    let xdg = |name: &str, default: &str| {
        var(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(default))
    };
    (
        xdg("XDG_DATA_HOME", ".local/share"),
        xdg("XDG_STATE_HOME", ".local/state"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(kind: Kind, vars: &[(&str, &str)]) -> Profile {
        Profile::with_env(kind, |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        })
        .unwrap()
    }

    #[test]
    fn isolation_overrides_only_the_data_directory() {
        let p = profile(
            Kind::Test,
            &[("HOME", "/home/r"), ("READBACK_DATA_DIR", "/tmp/d")],
        );
        assert!(p.isolated);
        assert_eq!(p.data_dir, Path::new("/tmp/d"));
        assert_eq!(p.socket(), Path::new("/tmp/d/readback.sock"));
        assert!(p.log_dir.starts_with("/home/r"));
        let p = profile(
            Kind::Test,
            &[("HOME", "/home/r"), ("READBACK_DATA_DIR", "")],
        );
        assert!(!p.isolated);
        assert!(p.data_dir.starts_with("/home/r"));
    }

    #[test]
    fn home_is_required() {
        assert!(Profile::with_env(Kind::Production, |_| None).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_profiles_live_in_the_library() {
        let p = profile(
            Kind::Development,
            &[("HOME", "/Users/r"), ("XDG_DATA_HOME", "/x")],
        );
        assert_eq!(
            p.data_dir,
            Path::new("/Users/r/Library/Application Support/com.readback.app.dev")
        );
        assert_eq!(
            p.log_dir,
            Path::new("/Users/r/Library/Logs/com.readback.app.dev")
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn linux_profiles_follow_xdg() {
        let home = [("HOME", "/home/r")];
        let p = profile(Kind::Production, &home);
        assert_eq!(p.data_dir, Path::new("/home/r/.local/share/readback"));
        assert_eq!(p.log_dir, Path::new("/home/r/.local/state/readback"));
        assert_eq!(
            profile(Kind::Development, &home).data_dir,
            Path::new("/home/r/.local/share/readback-dev")
        );
        let p = profile(
            Kind::Test,
            &[
                ("HOME", "/home/r"),
                ("XDG_DATA_HOME", "/d"),
                ("XDG_STATE_HOME", "/s"),
            ],
        );
        assert_eq!(p.data_dir, Path::new("/d/readback-test"));
        assert_eq!(p.log_dir, Path::new("/s/readback-test"));
        // The XDG specification says to ignore relative paths.
        let p = profile(
            Kind::Production,
            &[("HOME", "/home/r"), ("XDG_DATA_HOME", "rel")],
        );
        assert_eq!(p.data_dir, Path::new("/home/r/.local/share/readback"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_prefix_names_its_identifier() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("bin/readback-gui");
        assert_eq!(Package::of(&exe).unwrap(), None);
        std::fs::create_dir_all(root.join(Product::Desktop.resources())).unwrap();
        std::fs::write(
            root.join(Product::Desktop.resources()).join("identifier"),
            "com.readback.app.test\n",
        )
        .unwrap();
        let package = Package::of(&exe).unwrap().unwrap();
        assert_eq!(package.kind, Kind::Test);
        assert_eq!(package.root, root);
        // Only an executable directly in the prefix's bin belongs to it.
        assert_eq!(Package::of(&root.join("share/readback-gui")).unwrap(), None);
        std::fs::write(
            root.join(Product::Desktop.resources()).join("identifier"),
            "com.readback.other",
        )
        .unwrap();
        assert!(Package::of(&exe).is_err());
    }
}

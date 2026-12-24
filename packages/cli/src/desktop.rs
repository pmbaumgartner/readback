use crate::{
    failure::{Failure, Kind},
    installation,
};
use anyhow::{Context, Result};
use readback_backend::{
    profile::{self, InstallRecord, Package, Profile},
    reviews::ReviewOutcome,
    socket,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long a quick request waits for the app's reply.
const WAIT: Duration = Duration::from_millis(750);
/// How long a launched app has to answer.
const LAUNCH_WAIT: Duration = Duration::from_secs(15);

fn failure(message: impl Into<String>) -> Failure {
    Failure::new(Kind::App, message)
}

/// A failure to launch the desktop app, whatever its cause.
fn launch_failure() -> Failure {
    failure(
        "Could not launch Readback Desktop. Rerun the installer with --desktop-only or use readback handoff <path> --viewer terminal",
    )
}

/// The Readback Desktop app this CLI talks to: its profile, and how to launch it.
pub(crate) struct DesktopApp {
    pub profile: Profile,
    /// What `open` launches: on macOS the packaged `.app` (else the identifier), elsewhere
    /// the app's executable.
    app: Option<PathBuf>,
}
impl DesktopApp {
    /// Discover the optional desktop installation for this command’s profile.
    pub(crate) fn new(package: Option<&Package>) -> Result<Self> {
        Ok(Self {
            profile: installation::user_profile(package)?,
            app: app(package),
        })
    }
    pub(crate) fn status(&self) -> Result<socket::Status, socket::RequestError> {
        socket::status(&self.profile.socket(), WAIT)
    }

    pub(crate) fn installed_version(&self) -> Option<String> {
        let app = self.app.as_ref()?;
        #[cfg(target_os = "macos")]
        let record = app.join("Contents/Resources").join(InstallRecord::VERSION);
        #[cfg(not(target_os = "macos"))]
        let record = app
            .parent()?
            .parent()?
            .join(profile::Product::Desktop.resources())
            .join(InstallRecord::VERSION);
        let version = std::fs::read_to_string(record).ok()?;
        Some(version.trim().to_owned())
    }

    fn ready(&self) -> Result<bool> {
        match self.status() {
            Ok(s) if s.compatible() => Ok(true),
            Ok(s) => Err(failure(format!(
                "Incompatible Readback Desktop protocol ({}). Update Readback and Desktop and restart the app. For terminal handoff, use --viewer terminal.",
                s.protocol
                    .map_or_else(|| "legacy".into(), |n| n.to_string())
            ))
            .into()),
            Err(socket::RequestError::Unavailable) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    /// Make sure an app answers, launching the installed one if none does.
    pub(crate) fn start(&self) -> Result<()> {
        if self.ready()? {
            return Ok(());
        }
        if self.profile.isolated {
            return Err(failure(
                "Readback Desktop is unavailable in READBACK_DATA_DIR, refusing to launch another profile. For terminal handoff use --viewer terminal.",
            )
            .into());
        }
        let mut launched = self.launch()?;
        let deadline = Instant::now() + LAUNCH_WAIT;
        while !self.ready()? {
            if launched
                .as_mut()
                .is_some_and(|app| !matches!(app.try_wait(), Ok(None)))
            {
                return Err(failure("Readback Desktop quit before it was ready").into());
            }
            if Instant::now() >= deadline {
                return Err(failure(
                    "Timed out waiting for Readback Desktop. Open the installed Readback app and try again.",
                )
                .into());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        Ok(())
    }
    /// Open the document; returns whether a window received it.
    pub(crate) fn open(&self, path: &Path) -> Result<bool> {
        self.start()?;
        Ok(socket::open(&self.profile.socket(), path, WAIT)?.delivered)
    }
    /// Ask the running app to open the document and wait, however long it takes, until
    /// its review is sent or closed.
    pub(crate) fn review(&self, path: &Path) -> Result<ReviewOutcome> {
        Ok(socket::review(&self.profile.socket(), path)?)
    }
    /// Start the app without a document; elsewhere than macOS, the started app's process.
    #[cfg(target_os = "macos")]
    fn launch(&self) -> Result<Option<std::process::Child>> {
        let mut cmd = std::process::Command::new("/usr/bin/open");
        if let Some(app) = &self.app {
            cmd.arg("-a").arg(app);
        } else {
            cmd.arg("-b").arg(self.profile.kind.identifier());
        }
        // The document is sent once over the socket after startup.
        let status = cmd
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .with_context(launch_failure)?;
        if !status.success() {
            return Err(launch_failure().into());
        }
        Ok(None)
    }

    /// Start the app without a document, detached so it outlives this command.
    #[cfg(not(target_os = "macos"))]
    fn launch(&self) -> Result<Option<std::process::Child>> {
        use std::{os::unix::process::CommandExt, process::Stdio};
        let Some(app) = self.app.as_ref() else {
            return Err(failure(
                "Readback Desktop is unavailable. Rerun the installer with --desktop-only or use readback handoff <path> --viewer terminal.",
            )
            .into());
        };
        std::process::Command::new(app)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Some)
            .with_context(launch_failure)
    }
}

/// What `open` launches when the app is not running: the packaged `.app`, or the
/// identifier's registered app.
#[cfg(target_os = "macos")]
fn app(package: Option<&Package>) -> Option<PathBuf> {
    let package = package?;
    let record = package
        .root
        .join(profile::Product::Desktop.resources())
        .join(InstallRecord::APP_PATH);
    let path = PathBuf::from(std::fs::read_to_string(record).ok()?.trim_end());
    if !path.is_absolute() || !path.is_dir() {
        return None;
    }
    Package::of(&path)
        .ok()
        .flatten()
        .filter(|p| p.kind == package.kind)
        .map(|p| p.root)
}

/// What `open` launches when the app is not running: the packaged app beside this CLI,
/// or else `readback-gui` on `PATH`. A checkout's own build is never used: as a debug
/// build it runs on the development profile, whose socket this CLI would never reach.
#[cfg(not(target_os = "macos"))]
fn app(package: Option<&Package>) -> Option<PathBuf> {
    use profile::PackageLayout;
    let kind = package.map_or(profile::Kind::Production, |p| p.kind);
    if let Some(package) = package {
        let candidate = package.root.join(PackageLayout::GUI);
        if candidate.is_file()
            && Package::of(&candidate).is_ok_and(|p| p.is_none_or(|p| p.kind == kind))
        {
            return Some(candidate);
        }
    }
    if kind != profile::Kind::Production {
        return None;
    }
    crate::paths::on_path(PackageLayout::GUI_NAME)
        .into_iter()
        .find(|candidate| {
            use std::os::unix::fs::PermissionsExt;
            Package::of(candidate).is_ok_and(|p| p.is_none_or(|p| p.kind == kind))
                && std::fs::metadata(candidate)
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

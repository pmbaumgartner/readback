use crate::{Failure, Kind};
use anyhow::{Context, Result, bail};
use readback_backend::{
    profile::{self, Package, Profile},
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

/// A failure to launch the desktop app, whatever its cause.
fn launch_failure() -> Failure {
    Failure::new(Kind::App, "Could not launch Readback desktop")
}

/// The Readback desktop app this CLI talks to: its profile, and how to launch it.
pub(crate) struct DesktopApp {
    pub profile: Profile,
    /// What `open` launches: on macOS the packaged `.app` (else the identifier), elsewhere
    /// the app's executable.
    app: Option<PathBuf>,
}
impl DesktopApp {
    /// The app of this CLI's package, or production for a CLI outside one.
    pub(crate) fn new(package: Option<&Package>) -> Result<Self> {
        let kind = package.map_or(profile::Kind::Production, |p| p.kind);
        Ok(Self {
            profile: Profile::new(kind)?,
            app: app(package),
        })
    }
    /// Whether this profile's app answers on its socket.
    pub(crate) fn running(&self) -> bool {
        socket::running(&self.profile.socket(), WAIT)
    }
    /// Make sure an app answers, launching the installed one if none does.
    pub(crate) fn start(&self) -> Result<()> {
        if self.running() {
            return Ok(());
        }
        if self.profile.isolated {
            bail!(
                "Readback desktop is unavailable in READBACK_DATA_DIR; refusing to launch another profile"
            );
        }
        let mut launched = self.launch()?;
        let deadline = Instant::now() + LAUNCH_WAIT;
        while !self.running() {
            if launched
                .as_mut()
                .is_some_and(|app| !matches!(app.try_wait(), Ok(None)))
            {
                bail!("Readback desktop quit before it was ready");
            }
            if Instant::now() >= deadline {
                bail!(
                    "Timed out waiting for Readback desktop. Open the installed Readback app and try again."
                );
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
            bail!("Could not find readback-gui; install the Readback desktop app");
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
    package.map(|p| p.root.clone())
}

/// What `open` launches when the app is not running: the packaged app beside this CLI,
/// or else `readback-gui` on `PATH`. A checkout's own build is never used: as a debug
/// build it runs on the development profile, whose socket this CLI would never reach.
#[cfg(not(target_os = "macos"))]
fn app(package: Option<&Package>) -> Option<PathBuf> {
    use profile::PackageLayout;
    if let Some(package) = package {
        return Some(package.root.join(PackageLayout::GUI));
    }
    crate::on_path(PackageLayout::GUI_NAME)
        .into_iter()
        .find(|candidate| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(candidate)
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

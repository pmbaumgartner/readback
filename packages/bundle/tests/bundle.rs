//! The packaged test-profile app under a temporary home: its layout, its CLI with only
//! system tools on PATH, the socket as the single way in, and tabs across a relaunch.
//! Behavior inside the window is covered by the readback-gui tests on the same App.
//! On macOS the package is the `.app`; on Linux the prefix tree the archives are made
//! from, and the app needs a display (`xvfb-run` in CI).
//!
//! cargo test -p readback-bundle --test bundle -- --ignored
// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
use readback_backend::{
    profile::{Kind, PACKAGED_CLI},
    state::Store,
};
use serde_json::{Value, json};
use std::{
    cell::OnceCell,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const IDENTIFIER: &str = "com.readback.app.test";
const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

struct Sandbox {
    _dir: tempfile::TempDir,
    root: PathBuf,
    /// The `.app` on macOS, the prefix tree on Linux.
    app: PathBuf,
    home: PathBuf,
    work: PathBuf,
    data: PathBuf,
    /// Where uninstall put the app, on macOS the user's own Trash.
    trashed: OnceCell<PathBuf>,
}

/// Whatever a test leaves, failed or not: the app answering this profile's socket, which
/// may not be a child of the test, and on macOS the bundles registered with LaunchServices
/// and the app moved to the Trash.
impl Drop for Sandbox {
    fn drop(&mut self) {
        let socket = self.data.join("readback.sock");
        if let Some(pid) = status(&socket) {
            let pid = pid.to_string();
            let _ = Command::new("kill").args(["-TERM", &pid]).status();
            let deadline = Instant::now() + Duration::from_secs(5);
            while status(&socket).is_some() {
                if Instant::now() > deadline {
                    let _ = Command::new("kill").args(["-KILL", &pid]).status();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        #[cfg(target_os = "macos")]
        for app in [&self.app, &self.root.join("Applications/Readback Test.app")]
            .into_iter()
            .chain(self.trashed.get())
            .filter(|app| app.exists())
        {
            unregister(app);
        }
        if let Some(trashed) = self.trashed.get() {
            let _ = std::fs::remove_dir_all(trashed);
        }
    }
}

impl Sandbox {
    fn env(&self, command: &mut Command) {
        command
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", SYSTEM_PATH)
            .env("TMPDIR", &self.root)
            .current_dir(&self.work);
        // The app draws on the test's display.
        #[cfg(not(target_os = "macos"))]
        for name in [
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
    }

    /// The packaged CLI.
    fn packaged_cli(&self) -> PathBuf {
        self.app.join(PACKAGED_CLI)
    }

    /// The bundled CLI through a symlink outside the checkout.
    fn cli(&self, args: &[&str]) -> Output {
        let mut command = Command::new(self.work.join("readback"));
        self.env(&mut command);
        command.args(args).output().unwrap()
    }

    fn cli_json(&self, args: &[&str]) -> Value {
        let out = self.cli(args);
        assert!(out.status.success(), "readback {args:?} failed");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// `readback open` on this profile's data directory, which only reaches a running app.
    fn open(&self, document: &str) -> Value {
        let mut command = Command::new(self.work.join("readback"));
        self.env(&mut command);
        let out = command
            .env("READBACK_DATA_DIR", &self.data)
            .args(["open", document, "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "readback open {document} succeeds");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    #[cfg(target_os = "macos")]
    fn executable(&self) -> PathBuf {
        let plist: plist::Dictionary =
            plist::from_file(self.app.join("Contents/Info.plist")).unwrap();
        let name = plist["CFBundleExecutable"].as_string().unwrap();
        self.app.join("Contents/MacOS").join(name)
    }

    #[cfg(not(target_os = "macos"))]
    fn executable(&self) -> PathBuf {
        self.app.join("bin/readback-gui")
    }

    /// Launch the owned app on this profile's data directory.
    fn launch(&self, args: &[&Path]) -> Child {
        let mut command = Command::new(self.executable());
        self.env(&mut command);
        command
            .env("READBACK_DATA_DIR", &self.data)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// Ask macOS to open the document in the app, as Finder does, on this profile's data.
    #[cfg(target_os = "macos")]
    fn finder_open(&self, document: &Path) {
        let mut command = Command::new("/usr/bin/open");
        self.env(&mut command);
        let status = command
            .arg("--env")
            .arg(format!("HOME={}", self.home.display()))
            .arg("--env")
            .arg(format!("READBACK_DATA_DIR={}", self.data.display()))
            .arg("-a")
            .arg(&self.app)
            .arg(document)
            .status()
            .unwrap();
        assert!(status.success(), "macOS takes the document");
    }

    fn open_tabs(&self) -> Vec<String> {
        Store::new(&self.data)
            .read()
            .map(|s| s.open_tabs.order)
            .unwrap_or_default()
    }
}

fn until(label: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !check() {
        assert!(Instant::now() < deadline, "timed out: {label}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The app's pid from its socket's status reply.
fn status(socket: &Path) -> Option<u64> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    writeln!(stream, "{}", json!({"operation": "status"})).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    let reply: Value = serde_json::from_str(&line).ok()?;
    (reply["result"]["app"] == "readback")
        .then(|| reply["result"]["pid"].as_u64())
        .flatten()
}

/// Keep a bundle out of Open With.
#[cfg(target_os = "macos")]
fn unregister(app: &Path) {
    let _ = Command::new(
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
    )
    .arg("-u")
    .arg(app)
    .stderr(Stdio::null())
    .status();
}

fn stop(mut child: Child) {
    let _ = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn build() -> Sandbox {
    // Under /tmp: socket paths must fit in sun_path's 104 bytes.
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = real(dir.path());
    let out = root.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_readback-bundle"))
        .args(["test", "--out"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "the bundler failed");
    let app = if cfg!(target_os = "macos") {
        out.join("Readback Test.app")
    } else {
        std::fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| {
                p.is_dir()
                    && p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("readback-test-")
            })
            .expect("the bundler lays out the test tree")
    };
    let (home, work) = (root.join("home"), root.join("work"));
    let mut s = Sandbox {
        _dir: dir,
        root,
        app,
        home,
        work,
        data: PathBuf::new(),
        trashed: OnceCell::new(),
    };
    std::fs::create_dir_all(&s.work).unwrap();
    std::os::unix::fs::symlink(s.packaged_cli(), s.work.join("readback")).unwrap();
    // The test profile's data directory, where its CLI says its socket is.
    let doctor = s.cli_json(&["doctor", "--json"]);
    let socket = Path::new(doctor["socketPath"].as_str().unwrap());
    s.data = socket.parent().unwrap().to_owned();
    s
}

/// The package names its profile and the system can tell it apart.
#[cfg(target_os = "macos")]
fn check_identity(s: &Sandbox) {
    let plist: plist::Dictionary = plist::from_file(s.app.join("Contents/Info.plist")).unwrap();
    assert_eq!(plist["CFBundleIdentifier"].as_string(), Some(IDENTIFIER));
    let signed = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"])
        .arg(&s.app)
        .status()
        .unwrap();
    assert!(signed.success(), "the bundle's signature verifies");
}

/// The package names its profile, and its desktop entry and icon match the window.
#[cfg(not(target_os = "macos"))]
fn check_identity(s: &Sandbox) {
    let named = std::fs::read_to_string(
        s.app
            .join(readback_backend::profile::PackageLayout::IDENTIFIER),
    )
    .unwrap();
    assert_eq!(named.trim(), IDENTIFIER);
    let entry = std::fs::read_to_string(
        s.app
            .join(format!("share/applications/{IDENTIFIER}.desktop")),
    )
    .unwrap();
    assert!(entry.contains("\nExec=readback-gui %F\n"), "{entry}");
    assert!(entry.contains(&format!("\nIcon={IDENTIFIER}\n")), "{entry}");
    assert!(
        entry.contains(&format!("\nStartupWMClass={IDENTIFIER}\n")),
        "{entry}"
    );
    assert!(
        s.app
            .join(format!("share/icons/hicolor/512x512/apps/{IDENTIFIER}.png"))
            .is_file()
    );
}

/// The system libraries a binary links, one per line.
#[cfg(target_os = "macos")]
fn linked_libraries(binary: &Path) -> Vec<String> {
    let otool = Command::new("/usr/bin/otool")
        .arg("-L")
        .arg(binary)
        .output()
        .unwrap();
    let libraries = String::from_utf8(otool.stdout).unwrap();
    libraries
        .lines()
        .skip(1)
        .map(|line| line.trim().to_owned())
        .inspect(|line| {
            assert!(
                line.starts_with("/usr/lib/") || line.starts_with("/System/Library/"),
                "{binary:?} links a non-system library: {line}"
            );
        })
        .collect()
}

/// The system libraries a binary links, one per line.
#[cfg(not(target_os = "macos"))]
fn linked_libraries(binary: &Path) -> Vec<String> {
    let ldd = Command::new("ldd").arg(binary).output().unwrap();
    assert!(ldd.status.success(), "ldd reads {binary:?}");
    let libraries = String::from_utf8(ldd.stdout).unwrap();
    libraries
        .lines()
        .map(|line| line.trim().to_owned())
        .inspect(|line| {
            // "name => /path (address)", or the vDSO and the loader on their own.
            let path = line.split(" => ").nth(1).unwrap_or(line);
            assert!(
                path.starts_with("/lib")
                    || path.starts_with("/usr/lib")
                    || path.starts_with("linux-vdso"),
                "{binary:?} links a non-system library: {line}"
            );
        })
        .collect()
}

/// Whether the process listens on or talks over TCP.
#[cfg(target_os = "macos")]
fn uses_tcp(pid: u64) -> bool {
    let lsof = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-iTCP", "-p", &pid.to_string()])
        .output()
        .unwrap();
    !lsof.stdout.is_empty()
}

/// Whether the process listens on or talks over TCP: any of its sockets in the kernel's
/// TCP tables.
#[cfg(not(target_os = "macos"))]
fn uses_tcp(pid: u64) -> bool {
    let sockets: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok())
        .filter_map(|link| {
            let link = link.to_string_lossy().into_owned();
            Some(link.strip_prefix("socket:[")?.strip_suffix(']')?.to_owned())
        })
        .collect();
    ["/proc/net/tcp", "/proc/net/tcp6"].iter().any(|table| {
        std::fs::read_to_string(table)
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|row| row.split_whitespace().nth(9))
            .any(|inode| sockets.iter().any(|s| s == inode))
    })
}

/// /tmp is a symlink to /private/tmp; the app reports real paths.
#[expect(
    clippy::disallowed_methods,
    reason = "a test resolving its own temp dir"
)]
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap()
}

/// Every file in the bundle, for checks over its contents.
fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.is_symlink() {
                let mut inner = files(&path);
                inner.push(path);
                inner
            } else {
                vec![path]
            }
        })
        .collect()
}

/// A local release of the package for `install.sh`, as `READBACK_RELEASES_URL`: its
/// archive under `download/v<version>` with `SHA256SUMS`.
fn release(s: &Sandbox) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let releases = s.root.join("releases");
    let dir = releases.join(format!("download/v{version}"));
    std::fs::create_dir_all(&dir).unwrap();
    let (asset, archive, sums) = if cfg!(target_os = "macos") {
        let asset = format!("readback-{version}-macos-arm64.zip");
        let mut zip = Command::new("/usr/bin/ditto");
        zip.args(["-c", "-k", "--keepParent"])
            .arg(&s.app)
            .arg(dir.join(&asset));
        (asset, zip, ["/usr/bin/shasum", "-a", "256"].as_slice())
    } else {
        let asset = format!("readback-{version}-linux-x86_64.tar.gz");
        let mut tar = Command::new("tar");
        tar.arg("-czf")
            .arg(dir.join(&asset))
            .arg("-C")
            .arg(s.app.parent().unwrap())
            .arg(s.app.file_name().unwrap());
        (asset, tar, ["sha256sum"].as_slice())
    };
    let mut archive = archive;
    assert!(archive.status().unwrap().success(), "the release archive");
    let sum = Command::new(sums[0])
        .args(&sums[1..])
        .arg(dir.join(&asset))
        .output()
        .unwrap();
    let sum = String::from_utf8(sum.stdout).unwrap();
    let hash = sum.split_whitespace().next().unwrap();
    std::fs::write(dir.join("SHA256SUMS"), format!("{hash}  {asset}\n")).unwrap();
    format!("file://{}", releases.display())
}

/// Run `install.sh` against the local release, into the sandbox's home.
fn install(s: &Sandbox, releases: &str) {
    let mut command = Command::new("/bin/sh");
    s.env(&mut command);
    let out = command
        .env("READBACK_RELEASES_URL", releases)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh"))
        .args(["--version", env!("CARGO_PKG_VERSION"), "--app-dir"])
        .arg(s.root.join("Applications"))
        .arg("--bin-dir")
        .arg(s.home.join(".local/bin"))
        .arg("--prefix")
        .arg(s.home.join(".local"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "install.sh: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The installed `readback` command, as a user runs it.
fn installed(s: &Sandbox, args: &[&str]) -> Output {
    let mut command = Command::new(s.home.join(".local/bin/readback"));
    s.env(&mut command);
    command.args(args).output().unwrap()
}

#[test]
#[ignore = "builds the release bundle and installs it"]
fn uninstall_removes_what_the_installer_put_in_place() {
    let s = build();
    let releases = release(&s);
    install(&s, &releases);
    std::fs::create_dir_all(s.home.join(".claude")).unwrap();
    assert!(installed(&s, &["skill", "install"]).status.success());
    let skills = [
        s.home.join(".agents/skills/readback"),
        s.home.join(".claude/skills/readback"),
    ];
    assert!(skills.iter().all(|skill| skill.join("SKILL.md").is_file()));
    let doctor: Value =
        serde_json::from_slice(&installed(&s, &["doctor", "--json"]).stdout).unwrap();
    let data = Path::new(doctor["socketPath"].as_str().unwrap())
        .parent()
        .unwrap()
        .to_owned();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("state.json"), "{}").unwrap();

    // Uninstall takes the app, the command, the skill and, with --data, the app data.
    let out = installed(&s, &["uninstall", "--data"]);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    #[cfg(target_os = "macos")]
    if let Some((_, path)) = stdout
        .lines()
        .find_map(|line| line.split_once(" to the Trash: "))
    {
        let _ = s.trashed.set(PathBuf::from(path));
    }
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!s.home.join(".local/bin/readback").exists(), "{stdout}");
    assert!(skills.iter().all(|skill| !skill.exists()), "{stdout}");
    assert!(!data.exists(), "{stdout}");
    #[cfg(target_os = "macos")]
    {
        let app = s.root.join("Applications/Readback Test.app");
        assert!(!app.exists(), "the app left /Applications: {stdout}");
        assert!(
            s.trashed.get().is_some_and(|trashed| trashed.exists()),
            "uninstall says where in the Trash the app went: {stdout}"
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        let left: Vec<PathBuf> = files(&s.home.join(".local"))
            .into_iter()
            .filter(|path| !path.is_dir())
            .collect();
        assert_eq!(left, Vec::<PathBuf>::new(), "{stdout}");
    }

    // On macOS, moving the app to the Trash is enough: the command removes itself.
    #[cfg(target_os = "macos")]
    {
        install(&s, &releases);
        let app = s.root.join("Applications/Readback Test.app");
        assert!(installed(&s, &["--version"]).status.success());
        unregister(&app);
        std::fs::remove_dir_all(&app).unwrap();
        let gone = installed(&s, &["--version"]);
        assert_eq!(gone.status.code(), Some(127));
        assert!(String::from_utf8_lossy(&gone.stderr).contains("removed itself"));
        assert!(!s.home.join(".local/bin/readback").exists());
    }
}

#[test]
#[ignore = "builds the release bundle and launches it"]
fn the_test_bundle_runs_on_its_own_profile_through_its_socket() {
    let s = build();

    // The package: its identity and system-only runtime.
    check_identity(&s);
    let contents = files(&s.app);
    assert!(
        contents
            .iter()
            .any(|p| p.parent().unwrap().ends_with("notices")),
        "the notices ship"
    );
    for binary in [s.executable(), s.packaged_cli()] {
        assert!(!linked_libraries(&binary).is_empty());
    }

    // The production profile must never be reached: a trap socket counts connections.
    let production = s.data.with_file_name(Kind::Production.directory_name());
    std::fs::create_dir_all(&production).unwrap();
    let trap = UnixListener::bind(production.join("readback.sock")).unwrap();
    trap.set_nonblocking(true).unwrap();
    let trapped = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&trapped);
    std::thread::spawn(move || {
        loop {
            if trap.accept().is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });

    // Standalone commands (feedback, show, check, doctor) work with only system tools on PATH, outside the checkout.
    let version = s.cli(&["--version"]);
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
    let doctor = s.cli_json(&["doctor", "--json"]);
    assert_eq!(doctor["appIdentifier"], IDENTIFIER);
    assert_eq!(doctor["socketExists"], false);
    let document = s.work.join("bundle.md");
    let second = s.work.join("second.md");
    std::fs::write(&document, "# Bundle verification\n\nDisposable check.\n").unwrap();
    std::fs::write(&second, "# Second\n\nSecond document.\n").unwrap();
    let feedback = s.cli_json(&["feedback", "bundle.md", "--json"]);
    assert_eq!(feedback["items"], json!([]));
    assert!(
        s.cli(&["skill", "install", s.work.join("skills").to_str().unwrap()])
            .status
            .success()
    );

    // An isolated profile with no app refuses to launch another one.
    let mut isolated = Command::new(s.work.join("readback"));
    s.env(&mut isolated);
    let refused = isolated
        .env("READBACK_DATA_DIR", s.root.join("unavailable"))
        .args(["open", "bundle.md"])
        .output()
        .unwrap();
    assert!(!refused.status.success());

    let socket = s.data.join("readback.sock");
    let doc = document.to_string_lossy().into_owned();

    // On Linux, open starts the packaged app beside the CLI when none is running.
    #[cfg(not(target_os = "macos"))]
    {
        let opened = s.cli_json(&["open", "bundle.md", "--json"]);
        assert_eq!(opened["path"], doc.as_str());
        let mut pid = None;
        until("the launched app's socket", || {
            pid = status(&socket);
            pid.is_some()
        });
        until("the launched app's tab to persist", || {
            s.open_tabs() == [doc.clone()]
        });
        let pid = pid.unwrap().to_string();
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
        until("the launched app to quit", || {
            !Path::new("/proc").join(&pid).exists()
        });
    }

    // The owned app answers on its socket; the CLI's open reaches it.
    let app = s.launch(&[]);
    let pid = u64::from(app.id());
    until("the app's socket", || status(&socket) == Some(pid));
    let opened = s.open("bundle.md");
    // The socket can accept requests before the first window subscribes; in
    // that case delivery is queued. In both cases the tab must open.
    assert_eq!(opened["path"], doc);
    until("the opened tab to persist", || {
        s.open_tabs() == [doc.clone()]
    });

    // A second launch hands its path to the running app and exits.
    let mut forwarded = s.launch(&[&second]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let exit = loop {
        if let Some(exit) = forwarded.try_wait().unwrap() {
            break exit;
        }
        assert!(Instant::now() < deadline, "the second launch exits");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(exit.success());
    assert_eq!(status(&socket), Some(pid), "the first app keeps the socket");
    let both = vec![doc.clone(), second.to_string_lossy().into_owned()];
    until("the forwarded tab to persist", || s.open_tabs() == both);

    // No TCP listener: the socket is the only way in.
    assert!(!uses_tcp(pid), "the app opens no TCP sockets");

    // Tabs come back after a relaunch.
    stop(app);
    let app = s.launch(&[]);
    let pid = u64::from(app.id());
    until("the relaunched app's socket", || {
        status(&socket) == Some(pid)
    });
    // A tab opened now follows the two the relaunch restored.
    let third = s.work.join("third.md");
    std::fs::write(&third, "# Third\n").unwrap();
    s.open("third.md");
    let mut tabs = both;
    tabs.push(third.to_string_lossy().into_owned());
    until("the relaunch to restore both tabs", || {
        s.open_tabs() == tabs
    });
    stop(app);

    // On macOS, the app opens the documents Finder hands it, as it starts and while it runs.
    #[cfg(target_os = "macos")]
    {
        for (name, when) in [("finder.md", "at launch"), ("running.md", "while running")] {
            let path = s.work.join(name);
            std::fs::write(&path, "# From Finder\n").unwrap();
            s.finder_open(&path);
            tabs.push(path.to_string_lossy().into_owned());
            until(&format!("the tab Finder opened {when}"), || {
                s.open_tabs() == tabs
            });
        }
    }

    assert_eq!(
        trapped.load(Ordering::SeqCst),
        0,
        "production was never contacted"
    );
    assert_eq!(
        std::fs::read_to_string(&document).unwrap(),
        "# Bundle verification\n\nDisposable check.\n"
    );
}

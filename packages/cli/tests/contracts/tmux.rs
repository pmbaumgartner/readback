use super::*;
use std::os::unix::fs::PermissionsExt;

/// tmux expands formats in titles, where #(...) would run a command.
const NAME: &str = "Jane's $(false) #{pane_id} #(touch ran) %H.md";

/// A stand-in tmux that lists `panes` and logs every other call, one argument per line.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    fs::write(root.join(NAME), "# Draft\n\n## Notes").unwrap();
    fs::create_dir_all(root.join(".config/readback")).unwrap();
    let cli = root.join("tmux");
    fs::write(
        &cli,
        r#"#!/bin/sh
set -eu
[ "$1" = -u ] && [ "$2" = -S ] && [ "$3" = '/tmp/a,b/sock' ] || exit 1
shift 3
case "$1" in
  list-panes)
    if [ -e denied ]; then
      echo "error connecting to sock (Operation not permitted)" >&2; exit 1
    fi
    /bin/cat panes ;;
  split-window|new-window)
    printf '%s\n' "$@" >> split.log
    if [ -e full ]; then echo "no space for new pane: permission denied" >&2; exit 1; fi
    echo %7 ;;
  select-pane) printf '%s\n' "$@" >> title.log ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o755)).unwrap();
    panes(root, &[&agent(std::process::id())]);
    dir
}

fn pane(id: &str, pid: u32, dead: u8, window: &str) -> String {
    format!("{id} {pid} {dead} {window} $0 240 80 0 42 /tmp/a,b/sock")
}

fn agent(pid: u32) -> String {
    pane("%3", pid, 0, "@1")
}

fn panes(root: &Path, lines: &[&str]) {
    fs::write(root.join("panes"), lines.join("\n")).unwrap();
}

fn command(root: &Path) -> Command {
    let mut cmd = cli(env!("CARGO_BIN_EXE_readback"), root);
    cmd.env("PATH", root)
        .env("READBACK_DATA_DIR", root.join("data"))
        .env("TMUX", "/tmp/a,b/sock,42,0")
        .env("TMUX_PANE", "%99");
    cmd
}

fn handoff(root: &Path, flags: &[&str]) -> Output {
    command(root)
        .args(["handoff", NAME, "--json"])
        .args(flags)
        .output()
        .unwrap()
}

fn configure(root: &Path, text: &str) {
    fs::write(root.join(".config/readback/config.toml"), text).unwrap();
}

#[test]
fn setup_and_doctor_cover_tmux_beside_the_other_terminals() {
    let dir = fixture();
    let root = dir.path();
    configure(
        root,
        "[terminal.rex]\nenabled=true\n[terminal.tmux]\nratio=30 # keep\n",
    );
    let setup = |flags: &[&str]| {
        command(root)
            .args(["setup", "--agent", "other", "--yes"])
            .args(flags)
            .output()
            .unwrap()
    };
    let doctor = || value(&command(root).args(["doctor", "--json"]).output().unwrap());
    assert!(setup(&["--tmux"]).status.success());
    let report = doctor();
    assert_eq!(report["terminals"]["tmux"]["settings"]["enabled"], true);
    assert_eq!(report["terminals"]["tmux"]["settings"]["ratio"], 30);
    assert_eq!(report["terminals"]["tmux"]["settings"]["additional"], "tab");
    assert_eq!(report["terminals"]["rex"]["settings"]["enabled"], true);
    assert_eq!(
        report["terminals"]["tmux"]["targetVerified"], true,
        "{report}"
    );
    assert_eq!(
        report["terminals"]["tmux"]["executable"],
        json!(root.join("tmux"))
    );
    let text = fs::read_to_string(root.join(".config/readback/config.toml")).unwrap();
    assert!(text.contains("# keep"), "{text}");
    assert!(setup(&["--no-tmux"]).status.success());
    assert_eq!(doctor()["terminals"]["tmux"]["settings"]["enabled"], false);
    assert_eq!(setup(&["--tmux", "--no-tmux"]).status.code(), Some(2));
    assert!(!root.join("split.log").exists());
    for setting in ["ratio=9", "ratio=91", "split='here'"] {
        configure(root, &format!("[terminal.tmux]\n{setting}"));
        let error = doctor()["configError"].as_str().unwrap().to_owned();
        assert!(error.contains("terminal.tmux"), "{error}");
    }
}

#[test]
fn splits_run_the_reader_directly_with_a_literal_title() {
    let sides = [
        ("right", &["-h"][..]),
        ("left", &["-h", "-b"]),
        ("below", &["-v"]),
        ("above", &["-v", "-b"]),
    ];
    for (split, direction) in sides {
        let dir = fixture();
        let root = fs::canonicalize(dir.path()).unwrap();
        let focus = split == "above";
        configure(
            &root,
            &format!("[terminal.tmux]\nenabled=true\nsplit='{split}'\nratio=35\nfocus={focus}"),
        );
        // A grouped session lists the same pane twice.
        let own = agent(std::process::id());
        panes(&root, &[&pane("%0", 1, 0, "@0"), &own, &own]);
        let out = command(&root)
            .args(["handoff", &format!("{NAME}#notes"), "--json"])
            .output()
            .unwrap();
        assert_eq!(
            value(&out),
            json!({
                "path":root.join(NAME), "viewer":"terminal", "outcome":"opened", "terminal":"tmux", "id":"%7", "placement":"pane"
            })
        );
        let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
        let data = format!("READBACK_DATA_DIR={}", root.join("data").display());
        let document = format!("{}#notes", root.join(NAME).display());
        let mut expected = vec!["split-window", "-t", "%3", "-l", "35%"];
        expected.extend(direction);
        expected.extend((!focus).then_some("-d"));
        expected.extend(["-e", "READBACK_TERMINAL=tmux", "-e", &data]);
        expected.extend(["-P", "-F", "#{pane_id}", "--"]);
        expected.extend([bin.to_str().unwrap(), "read", &document]);
        let split = fs::read_to_string(root.join("split.log")).unwrap();
        assert_eq!(split.lines().collect::<Vec<_>>(), expected);
        let title = fs::read_to_string(root.join("title.log")).unwrap();
        assert!(title.starts_with("select-pane\n-t\n%7\n-T\n"), "{title}");
        assert!(title.contains("##{pane_id} ##(touch ran)"), "{title}");
    }
}

#[test]
fn no_split_for_unverified_missing_or_denied_panes() {
    let dir = fixture();
    let root = dir.path();
    for flags in [
        &["--pane", "tmux", "--rex"][..],
        &["--pane", "tmux", "--cmux"],
        &["--pane", "tmux", "--no-tmux"],
        &["--pane", "tmux:3"],
        &["--pane", "tmux:%"],
        &["--pane", "tmux:"],
        &["--pane", "screen:%3"],
        &["--pane", "tmux", "--viewer", "desktop"],
    ] {
        assert_eq!(handoff(root, flags).status.code(), Some(2), "{flags:?}");
    }
    // Neither TMUX nor an installed tmux opts in.
    assert_eq!(value(&handoff(root, &[]))["outcome"], "manual");
    let pid = std::process::id();
    for (lines, flag) in [
        (vec![agent(1)], "tmux"),
        (vec![pane("%3", pid, 1, "@1")], "tmux"),
        (vec![agent(pid)], "tmux:%4"),
        (vec![pane("%3", pid, 1, "@1")], "tmux:%3"),
        (vec!["unexpected".to_owned()], "tmux"),
    ] {
        panes(root, &lines.iter().map(String::as_str).collect::<Vec<_>>());
        let result = value(&handoff(root, &["--pane", flag]));
        assert_eq!(result["outcome"], "manual", "{lines:?}");
        assert!(result.get("reasonCode").is_none(), "{result}");
    }
    fs::write(root.join("denied"), "").unwrap();
    let denied = value(&handoff(root, &["--pane", "tmux"]));
    assert_eq!(denied["terminal"], "tmux");
    assert_eq!(denied["reasonCode"], "access-denied", "{denied}");
    assert!(!root.join("split.log").exists());

    // A failed split is never offered as a denied probe, and is not remembered.
    fs::remove_file(root.join("denied")).unwrap();
    fs::write(root.join("full"), "").unwrap();
    panes(root, &[&agent(1)]);
    let full = value(&handoff(root, &["--pane", "tmux:%3"]));
    assert_eq!(full["outcome"], "manual");
    assert!(full.get("reasonCode").is_none());
    assert!(
        full["reason"].as_str().unwrap().contains("no space"),
        "{full}"
    );
    assert!(!root.join("data/terminal/tmux.json").exists());
}

#[test]
fn a_nested_multiplexer_wins_over_the_terminal_around_it() {
    let dir = fixture();
    let root = dir.path();
    configure(
        root,
        "[terminal.rex]\nenabled=true\n[terminal.tmux]\nenabled=true",
    );
    // This Rex verifies whichever process REX_PID names.
    let rex = root.join("rex");
    fs::write(
        &rex,
        r#"#!/bin/sh
shift 2
case "$1 $2" in
  'whoami --json')
    if [ -e rex-denied ]; then echo "permission denied" >&2; exit 1; fi
    echo '{"session_id":"s","block_id":"b","window_id":"w","host_id":"h"}' ;;
  'block call') if [ "$7" = size ]; then echo '{"columns":180,"rows":60}'; exit; fi; printf '{"child":{"pid":%s}}\n' "$REX_PID" ;;
  'block ls') echo '{"blocks":[{"window_id":"w","host_id":"h","placement":"placed","block_id":"b"}]}' ;;
  'split -s') echo '{"anchor_id":"b","block_ids":["reader"]}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(rex, fs::Permissions::from_mode(0o755)).unwrap();
    let near = std::process::id();
    let far = std::os::unix::process::parent_id();
    let outcome = |tmux: u32, rex: u32| {
        let _ = fs::remove_dir_all(root.join("data"));
        panes(root, &[&agent(tmux)]);
        let out = command(root)
            .env("REX_BLOCK", "b")
            .env("REX_PID", rex.to_string())
            .args(["handoff", NAME, "--json"])
            .output()
            .unwrap();
        value(&out)
    };
    assert_eq!(outcome(near, far)["terminal"], "tmux");
    assert_eq!(outcome(far, near)["terminal"], "rex");
    // An inherited variable without a matching process proves nothing.
    assert_eq!(outcome(1, near)["terminal"], "rex");
    assert_eq!(outcome(near, 1)["terminal"], "tmux");
    // The outer terminal must not take over because the inner one is hidden.
    fs::write(root.join("denied"), "").unwrap();
    assert_eq!(outcome(near, 1)["reasonCode"], "access-denied");
    fs::write(root.join("rex-denied"), "").unwrap();
    assert_eq!(outcome(near, 1)["reasonCode"], "access-denied");
}

#[test]
fn reuse_needs_a_live_reader_in_the_same_server_and_window() {
    let dir = fixture();
    let root = fs::canonicalize(dir.path()).unwrap();
    let own = agent(std::process::id());
    let state = root.join("data/terminal/tmux.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let remember = |server: &str| {
        let saved = json!([[format!("tmux:{server}:%5"), root.join(NAME)]]);
        fs::write(&state, saved.to_string()).unwrap();
    };
    let show = || handoff(&root, &["--pane", "tmux"]);
    // Another server's %5, another window, and a pane that outlived its reader.
    for (server, line) in [
        ("/tmp/a,b/sock,41", pane("%5", 1234, 0, "@1")),
        ("/tmp/a,b/sock,42", pane("%5", 1234, 0, "@2")),
        ("/tmp/a,b/sock,42", pane("%5", 1234, 1, "@1")),
    ] {
        remember(server);
        panes(&root, &[&own, &line]);
        let created = value(&show());
        assert_eq!(created["id"], "%7", "{created}");
        assert_eq!(created["outcome"], "opened");
    }
    remember("/tmp/a,b/sock,42");
    panes(&root, &[&own, &pane("%5", 1234, 0, "@1")]);
    let split = fs::read_to_string(root.join("split.log")).unwrap();
    // The pane is live, but no reader has answered from it.
    let unconfirmed = show();
    assert_eq!(unconfirmed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unconfirmed.stderr).contains("Cannot confirm the tmux"));

    let listener = UnixListener::bind(root.join("data/terminal/1234.sock")).unwrap();
    let handler = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        writeln!(stream, "ready").unwrap();
        let message = request(&stream);
        writeln!(stream, "\"Landed\"").unwrap();
        message
    });
    let reused = value(&show());
    assert_eq!(reused["id"], "%5");
    assert_eq!(reused["outcome"], "reused");
    assert_eq!(handler.join().unwrap()["block"], "tmux:/tmp/a,b/sock,42:%5");
    assert_eq!(fs::read_to_string(root.join("split.log")).unwrap(), split);
}

/// Ends the private server even if the test fails.
struct Server(PathBuf);

impl Server {
    fn tmux(&self, args: &[&str]) -> String {
        let out = Command::new("tmux")
            .arg("-S")
            .arg(&self.0)
            .args(args)
            .env_remove("TMUX")
            .output()
            .expect("install tmux 3.2 or later to run this test");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn until(&self, what: &str, ready: impl Fn() -> bool) {
        for _ in 0..200 {
            if ready() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        panic!("{what}\n{}", self.tmux(&["list-panes", "-a"]));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.tmux(&["kill-server"]);
    }
}

#[test]
#[ignore = "needs tmux 3.2 or later"]
fn a_real_tmux_opens_reuses_and_closes_the_reader() {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    fs::write(root.join(NAME), "# Draft\n\nHello.\n\n## Notes\n\nMore.").unwrap();
    // Each request runs in the agent's pane, as a tool call would.
    fs::write(
        root.join("agent"),
        "while :; do if [ -e ask ]; then rm ask; sh ./request > reply.tmp 2>&1; mv reply.tmp reply; fi; sleep 0.05; done",
    )
    .unwrap();
    let server = Server(root.join("sock"));
    let started = cli("tmux", &root)
        .arg("-S")
        .arg(&server.0)
        .args([
            "-f",
            "/dev/null",
            "new-session",
            "-d",
            "-x",
            "176",
            "-y",
            "40",
        ])
        .args(["sh", "./agent"])
        .env("READBACK_DATA_DIR", root.join("data"))
        .status()
        .unwrap();
    assert!(started.success());
    let ask = |target: &str| {
        let bin = env!("CARGO_BIN_EXE_readback");
        let target = target.replace('\'', r"'\''");
        let request = format!("exec '{bin}' handoff '{target}' --pane tmux --json");
        fs::write(root.join("request"), request).unwrap();
        fs::write(root.join("ask"), "").unwrap();
        server.until("no reply to the handoff", || root.join("reply").exists());
        let reply = fs::read_to_string(root.join("reply")).unwrap();
        fs::remove_file(root.join("reply")).unwrap();
        serde_json::from_str::<Value>(&reply).unwrap_or_else(|_| panic!("{reply}"))
    };
    let created = ask(NAME);
    assert_eq!(created["terminal"], "tmux", "{created}");
    assert_eq!(created["placement"], "pane");
    assert_eq!(server.tmux(&["list-panes"]).lines().count(), 2);
    let id = created["id"].as_str().unwrap();
    let screen = || server.tmux(&["capture-pane", "-p", "-t", id]);
    server.until("the reader did not start", || screen().contains("Hello."));
    let title = server.tmux(&["display-message", "-p", "-t", id, "#{pane_title}"]);
    assert!(
        title.trim_end().ends_with(&format!("/{NAME} · Readback")),
        "{title}"
    );
    assert!(!root.join("ran").exists());

    let reused = ask(&format!("{NAME}#notes"));
    assert_eq!(
        (&reused["id"], &reused["outcome"]),
        (&created["id"], &json!("reused"))
    );

    // By default tmux ignores the reader's OSC 52.
    server.tmux(&["send-keys", "-t", id, "i"]);
    server.until("the file path did not open", || {
        screen().contains("y Copy path")
    });
    server.tmux(&["send-keys", "-t", id, "y"]);
    let path = root.join(NAME);
    server.until("the path was not copied", || {
        server.tmux(&["show-buffer"]) == path.to_str().unwrap()
    });

    // A second document belongs in a background window of this session.
    fs::write(root.join("another.md"), "# Review\n\nAnother.").unwrap();
    let tab = ask("another.md");
    assert_eq!(tab["placement"], "tab", "{tab}");
    let second = tab["id"].as_str().unwrap();
    server.until("no reader in the new window", || {
        server
            .tmux(&["capture-pane", "-p", "-t", second])
            .contains("Another.")
    });
    assert_eq!(
        server
            .tmux(&["display-message", "-p", "-t", second, "#{window_active}"])
            .trim(),
        "0"
    );
    assert_eq!(ask("another.md#review")["outcome"], "reused");
    assert_eq!(server.tmux(&["list-windows"]).lines().count(), 2);

    server.tmux(&["send-keys", "-t", id, "q"]);
    server.until("the reader did not close its pane", || {
        !server
            .tmux(&["list-panes", "-a", "-F", "#{pane_id}"])
            .lines()
            .any(|l| l == id)
    });
}

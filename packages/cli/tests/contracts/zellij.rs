use super::*;
use std::os::unix::fs::PermissionsExt;

const NAME: &str = "Jane's $(false) draft.md";
const READER: &str = "0123456789ab";

/// A stand-in Zellij that lists `panes` and logs every other call, one argument per line.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    fs::write(root.join(NAME), "# Draft\n\n## Notes").unwrap();
    fs::create_dir_all(root.join(".config/readback")).unwrap();
    fs::create_dir(root.join("server")).unwrap();
    symlink("/bin/sh", root.join("server/zellij")).unwrap();
    let cli = root.join("zellij");
    fs::write(
        &cli,
        r#"#!/bin/sh
set -eu
case "$1" in --session=work|--session=other) ;; *) exit 1 ;; esac
session=$1
shift
case "$1 $2" in
  'action list-panes')
    if [ -e denied ]; then echo "There is no active session!" >&2; exit 1; fi
    /bin/cat panes ;;
  'action new-tab')
    printf '%s\n' "$@" >> tab.log
    for arg do
      case "$arg" in READBACK_READER=*) token=$arg ;; esac
    done
    printf '[{"id":8,"is_plugin":false,"exited":false,"tab_id":4,"terminal_command":"/usr/bin/env %s readback"}]\n' "$token" > panes
    echo 4 ;;
  'run --no-focus')
    printf '%s\n' "$session" "$ZELLIJ_PANE_ID" "$@" >> run.log
    if [ -e floating ]; then
      echo "Cannot split a pane while floating panes are visible" >&2; exit 2
    fi
    echo terminal_7 ;;
  'action move-pane'|'action focus-pane-id') echo "$@" >> place.log ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o755)).unwrap();
    panes(root, json!([]));
    dir
}

/// The agent's pane, a plugin that shares its number, and `others`.
fn panes(root: &Path, others: Value) {
    let mut all = vec![pane(3, 1, None), pane(3, 2, None)];
    all[0]["is_plugin"] = json!(true);
    all.extend(others.as_array().unwrap().iter().cloned());
    fs::write(root.join("panes"), json!(all).to_string()).unwrap();
}

fn pane(id: u32, tab: u32, command: Option<&str>) -> Value {
    json!({"id":id, "is_plugin":false, "exited":false, "tab_id":tab, "terminal_command":command, "pane_content_columns":200, "pane_content_rows":60})
}

fn command(program: impl AsRef<std::ffi::OsStr>, root: &Path) -> Command {
    let mut cmd = cli(program, root);
    cmd.env("PATH", root)
        .env("READBACK_DATA_DIR", root.join("data"))
        .env("ZELLIJ_PANE_ID", "3")
        .env("ZELLIJ_SESSION_NAME", "work");
    cmd
}

/// Run in a pane: its shell is the child of a process named zellij.
fn inside(root: &Path, args: &[&str]) -> Output {
    command(root.join("server/zellij"), root)
        .args(["-c", r#"/bin/sh -c '"$@"; exit $?' sh "$@"; exit $?"#, "sh"])
        .arg(env!("CARGO_BIN_EXE_readback"))
        .args(args)
        .output()
        .unwrap()
}

/// Run with the pane's variables but no Zellij among the ancestors.
fn outside(root: &Path, args: &[&str]) -> Output {
    command(env!("CARGO_BIN_EXE_readback"), root)
        .args(args)
        .output()
        .unwrap()
}

fn configure(root: &Path, text: &str) {
    fs::write(root.join(".config/readback/config.toml"), text).unwrap();
}

#[test]
fn a_new_pane_opens_on_the_chosen_side_of_the_agent() {
    let sides = [
        ("right", "right", None),
        ("left", "right", Some("left")),
        ("below", "down", None),
        ("above", "down", Some("up")),
    ];
    for (split, direction, moved) in sides {
        let dir = fixture();
        let root = fs::canonicalize(dir.path()).unwrap();
        let focus = split == "above";
        configure(
            &root,
            &format!("[terminal.zellij]\nenabled=true\nsplit='{split}'\nfocus={focus}"),
        );
        let result = value(&inside(
            &root,
            &["handoff", &format!("{NAME}#notes"), "--json"],
        ));
        assert_eq!(
            result,
            json!({
                "path":root.join(NAME), "viewer":"terminal", "outcome":"opened", "terminal":"zellij",
                "id":"terminal_7", "placement":"pane"
            })
        );
        let log = fs::read_to_string(root.join("run.log")).unwrap();
        let mut lines: Vec<_> = log.lines().collect();
        let title = lines.remove(7);
        assert!(title.starts_with("--name=") && title.ends_with(&format!("{NAME} · Readback")));
        let reader = lines.remove(9);
        let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
        let expected = [
            "--session=work",
            "3",
            "run",
            "--no-focus",
            "--close-on-exit",
            "--direction",
            direction,
            "--",
            "/usr/bin/env",
            &format!("READBACK_DATA_DIR={}", root.join("data").display()),
            bin.to_str().unwrap(),
            "read",
            &format!("{}#notes", root.join(NAME).display()),
        ];
        assert_eq!(lines, expected);
        let name = reader.strip_prefix("READBACK_READER=").unwrap();
        let saved = fs::read_to_string(root.join("data/terminal/zellij.json")).unwrap();
        assert!(saved.contains(&format!("zellij:work:7:{name}")), "{saved}");
        let place = fs::read_to_string(root.join("place.log")).unwrap_or_default();
        let mut expected = String::new();
        if let Some(side) = moved {
            expected += &format!("action move-pane {side} --pane-id terminal_7\n");
        }
        if focus {
            expected += "action focus-pane-id terminal_7\n";
        }
        assert_eq!(place, expected);
    }
}

#[test]
fn new_tab_uses_the_launched_pane_id_and_stack_targets_the_reader() {
    let dir = fixture();
    let root = fs::canonicalize(dir.path()).unwrap();
    let args = ["handoff", NAME, "--pane", "zellij:3", "--json"];
    let running = format!("/usr/bin/env READBACK_READER={READER} readback read old.md");
    let state = root.join("data/terminal/zellij.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let _socket = UnixListener::bind(root.join(format!("data/terminal/{READER}.sock"))).unwrap();
    let prepare = || {
        panes(&root, json!([pane(5, 2, Some(&running))]));
        fs::write(
            &state,
            json!([[format!("zellij:work:5:{READER}"), root.join("old.md")]]).to_string(),
        )
        .unwrap();
    };
    prepare();
    let tab = value(&outside(&root, &args));
    assert_eq!(tab["placement"], "tab", "{tab}");
    assert_eq!(tab["id"], "terminal_8");
    assert!(
        fs::read_to_string(root.join("tab.log"))
            .unwrap()
            .starts_with("action\nnew-tab\n--no-focus\n--close-on-exit\n")
    );
    assert!(!root.join("run.log").exists());
    prepare();
    configure(&root, "[terminal.zellij]\nadditional='stack'");
    let split = value(&outside(&root, &args));
    assert_eq!(split["id"], "terminal_7", "{split}");
    let log = fs::read_to_string(root.join("run.log")).unwrap();
    assert!(
        log.starts_with("--session=work\n5\nrun\n--no-focus\n--close-on-exit\n--direction\ndown\n")
    );
}

#[test]
fn no_pane_for_an_unverified_missing_or_blocked_target() {
    let dir = fixture();
    let root = dir.path();
    let show = |pane: &str| value(&inside(root, &["handoff", NAME, "--pane", pane, "--json"]));
    for pane in [
        "zellij:",
        "zellij:x",
        "zellij:+3",
        "zellij::3",
        "zellij:work:",
        "zellij:work/",
        "zellij:/3",
    ] {
        let out = inside(root, &["handoff", NAME, "--pane", pane]);
        assert_eq!(out.status.code(), Some(2), "{pane}");
    }
    // The variables alone neither opt in nor prove which pane this is.
    assert_eq!(
        value(&inside(root, &["handoff", NAME, "--json"]))["outcome"],
        "manual"
    );
    let args = ["handoff", NAME, "--pane", "zellij", "--json"];
    let unverified = value(&outside(root, &args));
    assert_eq!(unverified["outcome"], "manual");
    assert!(
        unverified["reason"]
            .as_str()
            .unwrap()
            .contains("Cannot verify")
    );
    assert_eq!(show("zellij:4")["outcome"], "manual");
    let mut closed = pane(4, 2, None);
    closed["exited"] = json!(true);
    panes(root, json!([closed]));
    assert_eq!(show("zellij:4")["outcome"], "manual");

    fs::write(root.join("denied"), "").unwrap();
    assert_eq!(show("zellij")["reasonCode"], "access-denied");
    // For another session, the same message can mean that it isn't running.
    assert!(show("zellij:other:3").get("reasonCode").is_none());
    fs::remove_file(root.join("denied")).unwrap();
    assert!(!root.join("run.log").exists());

    fs::write(root.join("floating"), "").unwrap();
    let refused = show("zellij");
    assert_eq!(refused["outcome"], "manual");
    assert!(
        refused["reason"]
            .as_str()
            .unwrap()
            .contains("floating panes")
    );
    assert!(!root.join("data/terminal/zellij.json").exists());
    fs::remove_file(root.join("floating")).unwrap();

    // An exact pane needs no ancestry and can be in another session.
    let args = [
        "handoff",
        NAME,
        "--pane",
        "zellij:other:terminal_3",
        "--json",
    ];
    assert_eq!(value(&outside(root, &args))["terminal"], "zellij");
    let run = root.join("run.log");
    let log = fs::read_to_string(&run).unwrap();
    assert!(log.contains("--session=other\n3\n"), "{log}");
    let _ = fs::remove_file(root.join("data/terminal/zellij.json"));
    fs::remove_file(&run).unwrap();
    let args = ["handoff", NAME, "--pane", "zellij:other/3", "--json"];
    assert_eq!(value(&outside(root, &args))["terminal"], "zellij");
    let log = fs::read_to_string(&run).unwrap();
    assert!(log.starts_with("--session=other\n3\n"), "{log}");
}

#[test]
fn reuse_needs_the_same_reader_in_the_same_tab() {
    let dir = fixture();
    let root = fs::canonicalize(dir.path()).unwrap();
    let state = root.join("data/terminal/zellij.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let running = format!("/usr/bin/env READBACK_READER={READER} readback read draft.md");
    let show = |others: Value| {
        let saved = json!([[format!("zellij:work:5:{READER}"), root.join(NAME)]]);
        fs::write(&state, saved.to_string()).unwrap();
        panes(&root, others);
        inside(&root, &["handoff", NAME, "--pane", "zellij", "--json"])
    };
    // A new session's pane 5, and a reader moved to another tab.
    for other in [
        pane(5, 2, None),
        pane(5, 2, Some("vim")),
        pane(5, 1, Some(&running)),
    ] {
        let created = value(&show(json!([other])));
        assert_eq!(created["id"], "terminal_7", "{created}");
        assert_eq!(created["outcome"], "opened");
    }
    let log = fs::read_to_string(root.join("run.log")).unwrap();
    // The pane is live, but no reader has answered from it.
    let unconfirmed = show(json!([pane(5, 2, Some(&running))]));
    assert_eq!(unconfirmed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unconfirmed.stderr).contains("Cannot confirm the Zellij"));

    let listener = UnixListener::bind(root.join(format!("data/terminal/{READER}.sock"))).unwrap();
    let handler = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        writeln!(stream, "ready").unwrap();
        let message = request(&stream);
        writeln!(stream, "\"Landed\"").unwrap();
        message
    });
    let reused = value(&show(json!([pane(5, 2, Some(&running))])));
    assert_eq!(reused["id"], "terminal_5");
    assert_eq!(reused["outcome"], "reused");
    assert_eq!(handler.join().unwrap()["block"], READER);
    assert_eq!(fs::read_to_string(root.join("run.log")).unwrap(), log);
}

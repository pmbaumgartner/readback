use super::*;
use std::os::unix::fs::PermissionsExt;

const WS: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const AGENT: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const READER: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const NAME: &str = "Jane's $(false) $draft.md";

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    fs::write(root.join(NAME), "# Draft\n\n## Notes").unwrap();
    fs::create_dir_all(root.join(".config/readback")).unwrap();
    let cli = root.join("cmux");
    fs::write(
        &cli,
        r#"#!/bin/sh
set -eu
[ "$1" = --json ] && [ "$2" = rpc ] && [ "$#" = 4 ] || exit 1
printf '%s\n' "$4" >> "$3.log"
case "$3" in
  system.top)
    if [ -e denied ]; then echo "Operation not permitted" >&2; exit 1; fi
    /bin/cat snapshot ;;
  pane.list) /bin/cat grids ;;
  surface.split|surface.create)
    if [ -e timeout ]; then echo "timeout: permission denied" >&2; exit 1; fi
    /bin/cat split ;;
  tab.action) echo '{}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(root.join("split"), json!({
        "workspace_id": WS.to_uppercase(), "surface_id": READER.to_uppercase(), "type":"terminal"
    }).to_string()).unwrap();
    fs::write(
        root.join("grids"),
        json!({"workspace_id":WS, "panes":[
            {"id":WS, "surface_ids":[AGENT], "selected_surface_id":AGENT, "columns":220, "rows":80}
        ]})
        .to_string(),
    )
    .unwrap();
    snapshot(root, vec![agent(std::process::id())]);
    dir
}

fn agent(pid: u32) -> Value {
    json!({"id":AGENT.to_uppercase(), "type":"terminal", "tty":"ttys003",
           "top_level_pids":[pid], "tty_process_pids":[pid]})
}

fn snapshot(root: &Path, tabs: Vec<Value>) {
    fs::write(
        root.join("snapshot"),
        json!({
            "windows":[{"workspaces":[{"id":WS, "panes":[{"surfaces":tabs}]}]}]
        })
        .to_string(),
    )
    .unwrap();
}

fn command(root: &Path) -> Command {
    let mut cmd = cli(env!("CARGO_BIN_EXE_readback"), root);
    cmd.env("PATH", root)
        .env("READBACK_DATA_DIR", root.join("data"))
        .env("CMUX_WORKSPACE_ID", WS)
        .env("CMUX_SURFACE_ID", AGENT);
    cmd
}

fn logged(root: &Path, method: &str) -> Value {
    // A second RPC would leave trailing JSON and fail the parse.
    serde_json::from_slice(&fs::read(root.join(format!("{method}.log"))).unwrap()).unwrap()
}

#[test]
fn setup_preserves_both_profiles_and_doctor_checks_ownership() {
    let dir = fixture();
    let root = dir.path();
    let config = root.join(".config/readback/config.toml");
    let old = "[terminal.rex]\nenabled=true\nratio=7\n[terminal.cmux]\nsplit='below' # keep\nratio=30\nfocus=true\n";
    fs::write(&config, old).unwrap();
    let setup = |flag, mode| {
        command(root)
            .args(["setup", "--agent", "other", flag, mode])
            .output()
            .unwrap()
    };
    assert!(setup("--cmux", "--dry-run").status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), old);
    assert!(setup("--cmux", "--yes").status.success());
    assert!(fs::read_to_string(&config).unwrap().contains("# keep"));
    let doctor = || value(&command(root).args(["doctor", "--json"]).output().unwrap());
    let report = doctor();
    assert_eq!(report["handoff"]["viewer"], "terminal");
    assert_eq!(report["terminals"]["rex"]["settings"]["ratio"], 7);
    assert_eq!(
        report["terminals"]["cmux"]["settings"],
        json!({
            "enabled": true, "ratio":30, "split":"below", "focus":true, "additional":"tab"
        })
    );
    assert_eq!(
        report["terminals"]["cmux"]["targetVerified"], true,
        "{report}"
    );
    assert!(!root.join("surface.split.log").exists());
    let out = command(root)
        .args(["handoff", NAME, "--json"])
        .output()
        .unwrap();
    assert_eq!(value(&out)["terminal"], "cmux");
    let params = logged(root, "surface.split");
    assert_eq!(params["direction"], "down");
    assert_eq!(params["initial_divider_position"], 0.7);
    assert_eq!(params["focus"], true);
    assert!(setup("--no-cmux", "--yes").status.success());
    assert_eq!(doctor()["terminals"]["cmux"]["settings"]["enabled"], false);
    assert_eq!(doctor()["terminals"]["rex"]["settings"]["enabled"], true);
    for setting in ["ratio=9", "ratio=91", "split='here'"] {
        fs::write(&config, format!("[terminal.cmux]\n{setting}")).unwrap();
        assert!(
            doctor()["configError"]
                .as_str()
                .unwrap()
                .contains("terminal.cmux")
        );
    }
}

#[test]
fn a_narrow_or_unmeasured_cmux_pane_gets_a_background_surface() {
    for width in [json!(140), Value::Null] {
        let dir = fixture();
        let root = dir.path();
        let pane = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
        fs::write(root.join("grids"),json!({"workspace_id":WS, "panes":[
            {"id":pane, "surface_ids":[AGENT], "selected_surface_id":AGENT, "columns":width,"rows":60}
        ]}).to_string()).unwrap();
        let out = command(root)
            .args(["handoff", NAME, "--cmux", "--json"])
            .output()
            .unwrap();
        let result = value(&out);
        assert_eq!(result["placement"], "tab", "{result}");
        assert_eq!(result["id"], READER);
        let created = logged(root, "surface.create");
        assert_eq!(created["pane_id"], pane);
        assert_eq!(created["focus"], false);
        assert!(
            created["initial_command"]
                .as_str()
                .unwrap()
                .starts_with("exec ")
        );
        assert!(created.get("initial_input").is_none());
        assert!(!root.join("surface.split.log").exists());
    }
}

#[test]
fn no_split_for_stale_ambiguous_or_unverified_targets() {
    let dir = fixture();
    let root = dir.path();
    let handoff = |flags: &[&str]| {
        command(root)
            .args(["handoff", NAME, "--json"])
            .args(flags)
            .output()
            .unwrap()
    };
    for flags in [
        &["--cmux", "--rex"][..],
        &["--cmux", "--no-cmux"],
        &["--cmux-workspace", WS],
        &["--cmux-surface", AGENT],
        &["--cmux", "--viewer", "desktop"],
        &["--pane", "cmux", "--no-pane"],
        &["--pane", "cmux:"],
        &["--pane", &format!("cmux:{WS}")],
    ] {
        assert_eq!(handoff(flags).status.code(), Some(2));
    }
    for flag in ["--no-pane", "--no-cmux"] {
        assert_eq!(value(&handoff(&[flag]))["outcome"], "manual");
    }
    assert!(!root.join("system.top.log").exists());
    for flags in [
        ["--cmux-workspace", READER, "--cmux-surface", AGENT],
        ["--cmux-workspace", WS, "--cmux-surface", "surface:1"],
        ["--cmux-workspace", WS, "--cmux-surface", READER],
    ] {
        assert_eq!(value(&handoff(&flags))["outcome"], "manual");
    }
    let pid = std::process::id();
    for tabs in [
        vec![agent(1)],
        vec![json!({"id":AGENT,"type":"terminal","tty":"ttys003",
                    "top_level_pids":[pid], "tty_process_pids":[1]})],
        vec![json!({"id":AGENT,"type":"browser","top_level_pids":[pid]})],
        vec![json!({"id":READER,"type":"terminal","top_level_pids":[pid],"focused":true})],
        vec![agent(pid), agent(pid)],
    ] {
        snapshot(root, tabs);
        assert_eq!(value(&handoff(&["--cmux"]))["outcome"], "manual");
    }
    let relay = command(root)
        .env("CMUX_SOCKET_PATH", "127.0.0.1:1234")
        .args(["handoff", NAME, "--cmux", "--json"])
        .output()
        .unwrap();
    assert!(value(&relay)["reason"].as_str().unwrap().contains("SSH"));
    fs::write(root.join("denied"), "").unwrap();
    let denied = value(&handoff(&["--cmux"]));
    assert_eq!(denied["reasonCode"], "access-denied");
    assert!(!root.join("surface.split.log").exists());
}

#[test]
fn process_discovery_without_environment_ids_requires_a_unique_match() {
    let dir = fixture();
    let root = dir.path();
    let invoke = || {
        command(root)
            .env_remove("CMUX_WORKSPACE_ID")
            .env_remove("CMUX_SURFACE_ID")
            .env("CMUX_BUNDLED_CLI_PATH", root.join("cmux"))
            .env("PATH", "/bin")
            .args(["handoff", NAME, "--cmux", "--json"])
            .output()
            .unwrap()
    };
    let pid = std::process::id();
    let mut other = agent(pid);
    other["id"] = json!(READER);
    snapshot(root, vec![agent(pid), other]);
    assert_eq!(value(&invoke())["outcome"], "manual");
    assert!(!root.join("surface.split.log").exists());
    snapshot(root, vec![agent(pid)]);
    fs::write(
        root.join(".config/readback/config.toml"),
        "[terminal.cmux]\nsplit='above'\nratio=35",
    )
    .unwrap();
    assert_eq!(value(&invoke())["terminal"], "cmux");
    let split = logged(root, "surface.split");
    assert_eq!(split["surface_id"], AGENT);
    assert_eq!(split["direction"], "up");
    assert_eq!(split["initial_divider_position"], 0.35);
}

#[test]
fn wrong_workspace_in_split_reply_never_labels_or_remembers_a_surface() {
    let dir = fixture();
    let root = dir.path();
    fs::write(
        root.join("split"),
        json!({
            "workspace_id":AGENT, "surface_id":READER, "type":"terminal"
        })
        .to_string(),
    )
    .unwrap();
    let out = command(root)
        .args(["handoff", NAME, "--cmux", "--json"])
        .output()
        .unwrap();
    assert_eq!(value(&out)["outcome"], "manual");
    assert_eq!(logged(root, "surface.split")["workspace_id"], WS);
    assert!(!root.join("tab.action.log").exists());
    assert!(!root.join("data/terminal/cmux.json").exists());
}

#[test]
fn uncertain_creation_cannot_be_retried_as_a_denied_probe() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("timeout"), "").unwrap();
    let out = command(root)
        .args(["handoff", NAME, "--cmux", "--json"])
        .output()
        .unwrap();
    let result = value(&out);
    assert_eq!(result["outcome"], "manual");
    assert!(result.get("reasonCode").is_none());
    assert!(
        result["reason"]
            .as_str()
            .unwrap()
            .contains("Check the layout")
    );
    assert_eq!(logged(root, "surface.split")["surface_id"], AGENT);
    assert!(!root.join("tab.action.log").exists());
    assert!(!root.join("data/terminal/cmux.json").exists());
}

#[test]
fn one_shot_reader_reuses_only_a_confirmed_document_and_never_types_into_a_tab() {
    let dir = fixture();
    let root = fs::canonicalize(dir.path()).unwrap();
    let anchored = format!("{NAME}#notes");
    let proposed = format!("{NAME}#pending");
    fs::write(root.join(NAME), "# Draft\n\n## Notes\n\n{++## Pending++}").unwrap();
    let handoff = |name: &str| {
        command(&root)
            .args(["handoff", name, "--cmux", "--json"])
            .output()
            .unwrap()
    };
    // A new pane opens on the original text, where this heading is hidden.
    let hidden = handoff(&proposed);
    assert_eq!(hidden.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&hidden.stderr).contains("No heading #pending"));
    assert!(!root.join("surface.split.log").exists());
    let out = handoff(&anchored);
    assert_eq!(
        value(&out),
        json!({
            "path":root.join(NAME), "viewer":"terminal", "outcome":"opened", "terminal":"cmux", "id":READER, "placement":"pane"
        })
    );
    let params = logged(&root, "surface.split");
    assert_eq!(params["workspace_id"], WS);
    assert_eq!(params["surface_id"], AGENT);
    assert_eq!(params["direction"], "right");
    assert_eq!(params["focus"], false);
    assert_eq!(params["initial_divider_position"], 0.5);
    assert!(params.get("initial_input").is_none());
    assert_eq!(
        params["startup_environment"],
        json!({
            "READBACK_TERMINAL":"cmux","READBACK_DATA_DIR":root.join("data")
        })
    );
    let launch = params["initial_command"]
        .as_str()
        .unwrap()
        .strip_prefix("exec ")
        .unwrap();
    let check = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            "set -- {launch}; test \"$#\" = 3 && test \"$2\" = read && printf %s \"$3\""
        ))
        .output()
        .unwrap();
    assert_eq!(
        check.stdout,
        root.join(&anchored).as_os_str().as_encoded_bytes()
    );
    let rename = logged(&root, "tab.action");
    assert_eq!(rename["surface_id"], READER);
    assert!(
        rename["title"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/{NAME} · Readback"))
    );

    snapshot(
        &root,
        vec![
            agent(1),
            json!({
                "id":READER, "type":"terminal", "title":"My tab", "top_level_pids":[1233],
                "cmux_process_pids":[1233,1234]
            }),
        ],
    );
    let explicit = |name: &str| {
        command(&root)
            .args([
                "handoff",
                name,
                "--pane",
                &format!("cmux:{WS}/{AGENT}"),
                "--json",
            ])
            .output()
            .unwrap()
    };
    // No reader is listening. A name or an old registry entry is insufficient.
    assert_eq!(explicit(&anchored).status.code(), Some(1));
    let listener = UnixListener::bind(root.join("data/terminal/1234.sock")).unwrap();
    let handler = thread::spawn(move || {
        for (slug, reply) in [
            ("", "Landed"),
            ("notes", "Landed"),
            ("pending", "Landed"),
            ("notes", "Busy"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            writeln!(stream, "ready").unwrap();
            let message = request(&stream);
            assert_eq!(message["block"], format!("cmux:{READER}"));
            assert_eq!(message["slug"], slug);
            assert!(message["path"].as_str().unwrap().ends_with(NAME));
            writeln!(stream, "\"{reply}\"").unwrap();
        }
    });
    // A live reader can be showing proposed text. Let it decide what is visible.
    for name in [NAME, &anchored, &proposed] {
        let out = explicit(name);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(value(&out)["outcome"], "reused");
    }
    let busy = explicit(&anchored);
    assert_eq!(busy.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("Reader busy"));
    handler.join().unwrap();
    assert_eq!(logged(&root, "surface.split"), params);
    assert_eq!(logged(&root, "tab.action"), rename);
}

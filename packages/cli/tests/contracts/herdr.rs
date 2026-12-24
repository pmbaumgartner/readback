use super::*;
use std::sync::{Arc, Mutex};

const NAME: &str = "Jane's $(false) draft.md";
const READER: &str = "0123456789ab";

type Reply = dyn Fn(&str, &Value) -> Option<Value> + Send + Sync;

/// A stand-in Herdr server. `reply` can replace the usual answer to a request.
struct Herdr {
    dir: tempfile::TempDir,
    log: Arc<Mutex<Vec<(String, Value)>>>,
}

fn pane(id: &str, terminal: &str) -> Value {
    json!({"pane_id":id, "terminal_id":terminal, "tab_id":"w1:t1", "workspace_id":"w1"})
}

fn usual(method: &str, params: &Value) -> Value {
    match method {
        "pane.process_info" => json!({"process_info":{"shell_pid":std::process::id()}}),
        "pane.get" | "pane.focus" if params["pane_id"] == "w1:p7" => {
            json!({"pane":pane("w1:p7", "term_7")})
        }
        "pane.get" => json!({"pane":pane("w1:p3", "term_3")}),
        "pane.layout" => json!({"layout":{"tab_id":"w1:t1","zoomed":false,
            "panes":[{"pane_id":params["pane_id"],"rect":{"width":250, "height":80}}]}}),
        "pane.list" => json!({"panes":[pane("w1:p3", "term_3")]}),
        "layout.apply" => json!({"layout":{"root":{"type":"pane", "pane_id":"w1:p7"}}}),
        "pane.move" => json!({"move_result":{"changed":true}}),
        "pane.swap" => json!({"swap":{"changed":true}}),
        "pane.zoom" => json!({"zoom":{"changed":true}}),
        _ => panic!("unexpected {method}"),
    }
}

impl Herdr {
    fn start(reply: Box<Reply>) -> Self {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let root = dir.path();
        fs::write(root.join(NAME), "# Draft\n\n## Notes").unwrap();
        fs::create_dir_all(root.join(".config/readback")).unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let listener = UnixListener::bind(root.join("herdr.sock")).unwrap();
        let calls = Arc::clone(&log);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let message = request(&stream);
                let method = message["method"].as_str().unwrap().to_owned();
                let params = message["params"].clone();
                let answer = reply(&method, &params).unwrap_or_else(
                    || json!({"id":message["id"], "result":usual(&method, &params)}),
                );
                calls.lock().unwrap().push((method, params));
                writeln!(stream, "{answer}").unwrap();
            }
        });
        Self { dir, log }
    }

    fn root(&self) -> PathBuf {
        fs::canonicalize(self.dir.path()).unwrap()
    }

    fn handoff(&self, target: &str, flags: &[&str]) -> Output {
        let root = self.root();
        cli(env!("CARGO_BIN_EXE_readback"), &root)
            .env("PATH", &root)
            .env("READBACK_DATA_DIR", root.join("data"))
            .env("HERDR_SOCKET_PATH", root.join("herdr.sock"))
            .env("HERDR_PANE_ID", "w1:p3")
            .args(["handoff", target, "--json"])
            .args(flags)
            .output()
            .unwrap()
    }

    /// The requests that change something, in order.
    fn changes(&self) -> Vec<(String, Value)> {
        let mut log = self.log.lock().unwrap();
        log.drain(..)
            .filter(|(m, _)| {
                !["pane.get", "pane.list", "pane.process_info", "pane.layout"].contains(&m.as_str())
            })
            .collect()
    }
}

#[test]
fn the_reader_starts_directly_and_moves_beside_the_agent() {
    let sides = [
        ("right", "right", 0.7, false),
        ("left", "right", 0.3, true),
        ("below", "down", 0.7, false),
        ("above", "down", 0.3, true),
    ];
    let herdr = Herdr::start(Box::new(|_, _| None));
    let root = herdr.root();
    for (split, direction, ratio, swapped) in sides {
        let _ = fs::remove_dir_all(root.join("data"));
        fs::write(
            root.join(".config/readback/config.toml"),
            format!("[terminal.herdr]\nenabled=true\nsplit='{split}'\nratio=30\nfocus={swapped}"),
        )
        .unwrap();
        let result = value(&herdr.handoff(&format!("{NAME}#notes"), &[]));
        assert_eq!(
            result,
            json!({
                "path":root.join(NAME), "viewer":"terminal", "outcome":"opened", "terminal":"herdr",
                "id":"w1:p7", "placement":"pane"
            })
        );
        let mut changes = herdr.changes().into_iter();
        let (method, open) = changes.next().unwrap();
        assert_eq!(method, "layout.apply");
        assert_eq!(open["workspace_id"], "w1");
        assert_eq!(open["focus"], false);
        let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
        let document = format!("{}#notes", root.join(NAME).display());
        assert_eq!(open["root"]["command"], json!([bin, "read", document]));
        let env = &open["root"]["env"];
        assert_eq!(env["READBACK_DATA_DIR"], json!(root.join("data")));
        let reader = env["READBACK_READER"].as_str().unwrap();
        let saved = fs::read_to_string(root.join("data/terminal/herdr.json")).unwrap();
        assert!(saved.contains(&format!("herdr:term_7:{reader}")), "{saved}");
        assert_eq!(
            changes.next().unwrap(),
            (
                "pane.move".into(),
                json!({"pane_id":"w1:p7", "focus":false, "destination":{
                    "type":"tab", "tab_id":"w1:t1", "target_pane_id":"w1:p3",
                    "split":direction, "ratio":ratio,
                }})
            )
        );
        let swap = json!({"source_pane_id":"w1:p3", "target_pane_id":"w1:p7"});
        assert_eq!(changes.next(), swapped.then(|| ("pane.swap".into(), swap)));
        let focus = json!({"pane_id":"w1:p7"});
        assert_eq!(
            changes.next(),
            swapped.then(|| ("pane.focus".into(), focus))
        );
        assert_eq!(changes.next(), None);
    }
}

#[test]
fn a_zoomed_tab_stays_zoomed_and_the_reader_keeps_its_own_tab() {
    let herdr = Herdr::start(Box::new(|method, _| {
        (method == "pane.layout")
            .then(|| json!({"result":{"layout":{"tab_id":"w1:t1","zoomed":true}}}))
    }));
    let result = value(&herdr.handoff(NAME, &["--pane", "herdr"]));
    assert_eq!(result["placement"], "tab");
    let methods: Vec<_> = herdr.changes().into_iter().map(|(m, _)| m).collect();
    assert_eq!(methods, ["layout.apply"]);
}

#[test]
fn stack_moves_the_new_herdr_pane_below_the_live_reader() {
    let herdr = Herdr::start(Box::new(|method, _| {
        (method == "pane.list").then(|| json!({"result":{"panes":[pane("w1:p5","term_5")]}}))
    }));
    let root = herdr.root();
    let state = root.join("data/terminal/herdr.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let _socket = UnixListener::bind(root.join(format!("data/terminal/{READER}.sock"))).unwrap();
    fs::write(
        state,
        json!([[format!("herdr:term_5:{READER}"), root.join("old.md")]]).to_string(),
    )
    .unwrap();
    fs::write(
        root.join(".config/readback/config.toml"),
        "[terminal.herdr]\nadditional='stack'",
    )
    .unwrap();
    let result = value(&herdr.handoff(NAME, &["--pane", "herdr"]));
    assert_eq!(result["id"], "w1:p7");
    let changes = herdr.changes();
    assert_eq!(changes[1].0, "pane.move");
    assert_eq!(changes[1].1["destination"]["target_pane_id"], "w1:p5");
    assert_eq!(changes[1].1["destination"]["split"], "down");
}

#[test]
fn no_pane_for_an_unverified_or_unreachable_target() {
    let herdr = Herdr::start(Box::new(|method, params| {
        if method != "pane.process_info" {
            return None;
        }
        Some(if params["pane_id"] == "w9:p9" {
            json!({"error":{"code":"pane_not_found", "message":"pane not found"}})
        } else {
            json!({"result":{"process_info":{"shell_pid":1}}})
        })
    }));
    let usage = herdr.handoff(NAME, &["--pane", "herdr:"]);
    assert_eq!(usage.status.code(), Some(2));
    // HERDR_PANE_ID alone neither opts in nor proves which pane this is.
    assert_eq!(value(&herdr.handoff(NAME, &[]))["outcome"], "manual");
    let unverified = value(&herdr.handoff(NAME, &["--pane", "herdr"]));
    assert!(
        unverified["reason"]
            .as_str()
            .unwrap()
            .contains("Cannot verify")
    );
    let missing = value(&herdr.handoff(NAME, &["--pane", "herdr:w9:p9"]));
    assert!(
        missing["reason"]
            .as_str()
            .unwrap()
            .contains("pane not found")
    );
    assert_eq!(herdr.changes(), []);
    let exact = value(&herdr.handoff(NAME, &["--pane", "herdr:w1:p3"]));
    assert_eq!(exact["terminal"], "herdr", "{exact}");

    let root = herdr.root();
    fs::remove_file(root.join("herdr.sock")).unwrap();
    let stopped = value(&herdr.handoff(NAME, &["--pane", "herdr"]));
    assert_eq!(stopped["outcome"], "manual");
    assert!(stopped.get("reasonCode").is_none(), "{stopped}");
}

#[test]
fn reuse_follows_a_live_reader_but_not_a_restored_shell() {
    let program = Arc::new(Mutex::new("/bin/bash".to_owned()));
    let running = Arc::clone(&program);
    let herdr = Herdr::start(Box::new(move |method, params| match method {
        "pane.list" => {
            let mut moved = pane("w1:p5", "term_5");
            moved["tab_id"] = json!("w1:t2");
            Some(json!({"result":{"panes":[pane("w1:p3", "term_3"), moved]}}))
        }
        "pane.process_info" if params["pane_id"] == "w1:p5" => {
            let argv = [running.lock().unwrap().clone()];
            Some(json!({"result":{"process_info":{
                "shell_pid":1234, "foreground_processes":[{"pid":1234, "argv":argv}]
            }}}))
        }
        _ => None,
    }));
    let root = herdr.root();
    let state = root.join("data/terminal/herdr.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    let show = || {
        let saved = json!([[format!("herdr:term_5:{READER}"), root.join(NAME)]]);
        fs::write(&state, saved.to_string()).unwrap();
        herdr.handoff(NAME, &["--pane", "herdr"])
    };
    // Herdr restored the pane after a restart, but not the reader.
    assert_eq!(value(&show())["outcome"], "opened");
    let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
    *program.lock().unwrap() = bin.to_str().unwrap().to_owned();
    herdr.changes();
    let unconfirmed = show();
    assert_eq!(unconfirmed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unconfirmed.stderr).contains("Cannot confirm the Herdr"));

    let listener = UnixListener::bind(root.join(format!("data/terminal/{READER}.sock"))).unwrap();
    let handler = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        writeln!(stream, "ready").unwrap();
        let message = request(&stream);
        writeln!(stream, "\"Landed\"").unwrap();
        message
    });
    let reused = value(&show());
    assert_eq!(
        (&reused["id"], &reused["outcome"]),
        (&json!("w1:p5"), &json!("reused"))
    );
    assert_eq!(handler.join().unwrap()["block"], READER);
    assert_eq!(herdr.changes(), []);
}

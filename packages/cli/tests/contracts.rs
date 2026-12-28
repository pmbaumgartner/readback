// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
#![expect(
    clippy::disallowed_methods,
    reason = "tests compare against canonical paths"
)]
#[path = "contracts/cmux.rs"]
mod cmux;
#[path = "contracts/herdr.rs"]
mod herdr;
#[cfg(target_os = "linux")]
#[path = "contracts/theme.rs"]
mod theme;
#[path = "contracts/tmux.rs"]
mod tmux;
// macOS reports /bin/sh by its real name, so the test can't pose as Zellij's server.
#[cfg(target_os = "linux")]
#[path = "contracts/zellij.rs"]
mod zellij;

use readback_backend::profile::{PACKAGED_CLI, RESOURCES, SKILL_IN_RESOURCES};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::symlink,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::Duration,
};
/// The CLI at `bin`, run in `root` with `root` as HOME and no profile overrides.
fn cli(bin: impl AsRef<OsStr>, root: &Path) -> Command {
    let mut command = Command::new(bin);
    command
        .current_dir(root)
        .env("HOME", root)
        .env_remove("XDG_DATA_HOME")
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("REX_BLOCK")
        .env_remove("CMUX_WORKSPACE_ID")
        .env_remove("CMUX_SURFACE_ID")
        .env_remove("CMUX_BUNDLED_CLI_PATH")
        .env_remove("CMUX_SOCKET")
        .env_remove("CMUX_SOCKET_PATH")
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .env_remove("ZELLIJ")
        .env_remove("ZELLIJ_PANE_ID")
        .env_remove("ZELLIJ_SESSION_NAME")
        .env_remove("HERDR_PANE_ID")
        .env_remove("HERDR_SOCKET_PATH")
        .env_remove("READBACK_READER")
        .env_remove("READBACK_TERMINAL")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CODEX_SESSION_ID")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("PI_SESSION_ID")
        .env_remove("PI_SESSION_FILE")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("READBACK_DATA_DIR");
    command
}
/// This build's CLI in `root`, isolated to `root/data`.
fn run(root: &Path, args: &[&str]) -> Output {
    cli(env!("CARGO_BIN_EXE_readback"), root)
        .env("READBACK_DATA_DIR", root.join("data"))
        .args(args)
        .output()
        .unwrap()
}
/// One request line from the stream.
fn request(stream: &UnixStream) -> Value {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
/// A stand-in app on `listener`: it answers status as a running Readback, then hands the
/// next request and its connection to `respond`.
fn serve_app<T: Send + 'static>(
    listener: UnixListener,
    respond: impl FnOnce(Value, UnixStream) -> T + Send + 'static,
) -> thread::JoinHandle<T> {
    thread::spawn(move || {
        let (mut status, _) = listener.accept().unwrap();
        assert_eq!(request(&status), json!({"operation":"status"}));
        writeln!(
            status,
            "{}",
            json!({"result":{"app":"readback","pid":42,"protocol":1,"version":"0.2.0"}})
        )
        .unwrap();
        drop(status);
        let (stream, _) = listener.accept().unwrap();
        respond(request(&stream), stream)
    })
}
fn value(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn projection_is_exact_read_only_and_usage_errors_have_no_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source =
        "# Draft\r\n{++added++} {--gone--} {~~old~>new~~}\r\n\n```md\n{--literal--}\n```\nend";
    fs::write(root.join("draft.md"), source).unwrap();
    let out = run(root, &["show", "draft.md"]);
    assert!(out.status.success(), "{:?}", out);
    assert_eq!(
        out.stdout,
        readback_core::project_markdown(source, readback_core::Projection::Proposed).as_bytes()
    );
    assert_eq!(
        run(root, &["show", "--original", "draft.md"]).stdout,
        readback_core::project_markdown(source, readback_core::Projection::Original).as_bytes()
    );
    assert_eq!(fs::read_to_string(root.join("draft.md")).unwrap(), source);
    for args in [
        vec!["show"],
        vec!["show", "missing.md"],
        vec!["show", "draft.md", "--json"],
    ] {
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
    // Argument errors honor --json wherever it appears.
    for args in [
        vec!["open", "--json"],
        vec!["frob", "--json"],
        vec!["--json", "frob"],
    ] {
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(failure["error"]["code"], "usage");
        let plain: Vec<&str> = args.into_iter().filter(|arg| *arg != "--json").collect();
        let plain = run(root, &plain);
        assert_eq!(plain.status.code(), Some(2));
        assert!(serde_json::from_slice::<Value>(&plain.stderr).is_err());
    }
    // The JSON message is the problem and its tip, without the usage printed for a terminal.
    for (args, expected) in [
        (
            &["handoff", "draft.md", "--tmux"][..],
            "unexpected argument '--tmux' found. tip: a similar argument exists: '--pane tmux'",
        ),
        (
            &["handoff", "draft.md", "--zellij"],
            "unexpected argument '--zellij' found. tip: a similar argument exists: '--pane zellij'",
        ),
        (
            &["handoff", "draft.md", "--cmux"],
            "unexpected argument '--cmux' found. tip: a similar argument exists: '--pane cmux'",
        ),
        (
            &["handoff", "draft.md", "--no-rex"],
            "unexpected argument '--no-rex' found. tip: a similar argument exists: '--no-pane'",
        ),
        (
            &["setup", "--rex"],
            "unexpected argument '--rex' found. tip: a similar argument exists: '--panes'",
        ),
        (
            &["setup", "--no-rex"],
            "unexpected argument '--no-rex' found. tip: a similar argument exists: '--panes'",
        ),
        (
            &["setup", "--pane", "tmux"],
            "unexpected argument '--pane' found. tip: a similar argument exists: '--panes'",
        ),
        (
            &["setup", "--no-pane"],
            "unexpected argument '--no-pane' found. tip: a similar argument exists: '--panes none'",
        ),
        (
            &["handoff"],
            "the following required arguments were not provided: <path>",
        ),
        (
            &["skill"],
            "'readback skill' requires a subcommand but one was not provided [subcommands: path, install]",
        ),
    ] {
        let out = run(root, &[args, &["--json"]].concat());
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(failure["error"]["message"], expected);
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn terminal_reader_requires_a_tty_and_never_launches_the_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = "# Draft\n\n{~~small~>tiny~~}{>>@ai:test<<}";
    fs::write(root.join("draft.md"), original).unwrap();
    let help = run(root, &["help", "read"]);
    assert!(help.status.success());
    assert!(
        String::from_utf8_lossy(&help.stdout)
            .contains("readback read <path> [--theme <light|dark|system>]")
    );
    assert!(String::from_utf8_lossy(&help.stdout).contains("Ctrl+S"));
    for theme in ["light", "dark", "system"] {
        let out = run(root, &["read", "draft.md", "--theme", theme]);
        assert!(String::from_utf8_lossy(&out.stderr).contains("interactive terminal"));
    }
    let invalid = run(root, &["read", "draft.md", "--theme", "pink"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("pink"));
    let out = run(root, &["read", "draft.md"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("interactive terminal"));
    let json = run(root, &["read", "draft.md", "--json"]);
    assert_eq!(json.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&json.stderr).unwrap();
    assert_eq!(error["error"]["code"], "usage");
    assert_eq!(fs::read_to_string(root.join("draft.md")).unwrap(), original);
    assert!(!root.join("data").exists());
    assert_eq!(run(root, &["read", "missing.md"]).status.code(), Some(2));
    fs::write(root.join("draft.md"), [0xff]).unwrap();
    assert_eq!(run(root, &["read", "draft.md"]).status.code(), Some(1));
}
#[test]
fn heading_targets_are_terminal_only_and_keep_literal_paths_and_quoting() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let name = "Jane's #1 $draft.md";
    let doc = "# Plan\n\n## Open questions\n\nFirst.\n\n### Open questions!\n\nSecond.";
    fs::write(root.join(name), doc).unwrap();
    let target = format!("{name}#open-questions-1");
    fs::write(root.join("draft.md"), doc).unwrap();
    let literal = run(root, &["handoff", name, "--no-pane", "--json"]);
    let anchored = run(root, &["handoff", &target, "--no-pane", "--json"]);
    assert!(anchored.status.success(), "{anchored:?}");
    let result = value(&anchored);
    assert_eq!(result["path"], value(&literal)["path"]);
    assert_eq!(result["outcome"], "manual");
    let check = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "set -- {}; printf %s \"$3\"",
            result["command"].as_str().unwrap()
        ))
        .output()
        .unwrap();
    assert_eq!(
        check.stdout,
        fs::canonicalize(root)
            .unwrap()
            .join(&target)
            .as_os_str()
            .as_encoded_bytes()
    );
    let direct = run(root, &["read", &target, "--theme", "light"]);
    assert!(String::from_utf8_lossy(&direct.stderr).contains("interactive terminal"));
    for args in [
        vec!["read", "draft.md#missing"],
        vec!["handoff", "draft.md#missing", "--no-pane"],
    ] {
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("No heading #missing"));
    }
    let desktop = run(root, &["handoff", &target, "--viewer", "desktop", "--json"]);
    assert_eq!(desktop.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&desktop.stderr).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--viewer terminal")
    );
    assert_eq!(run(root, &["show", &target]).status.code(), Some(2));
    assert_eq!(fs::read_to_string(root.join(name)).unwrap(), doc);
}

#[test]
fn commands_that_take_a_whole_file_say_so_when_given_a_heading() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("draft.md"), "# Plan").unwrap();
    for command in ["check", "feedback", "show", "open", "review"] {
        let out = run(root, &[command, "draft.md#plan"]);
        assert_eq!(out.status.code(), Some(2), "{command}: {out:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains(&format!("readback {command} takes the whole file"))
                && error.contains("#plan"),
            "{error}"
        );
    }
    // A file can really have # in its name.
    fs::write(root.join("draft#plan.md"), "# Literal").unwrap();
    assert!(run(root, &["show", "draft#plan.md"]).status.success());
}

#[test]
fn help_reaches_nested_commands_and_omits_removed_flags() {
    let dir = tempfile::tempdir().unwrap();
    let help = |args: &[&str]| {
        let out = run(dir.path(), args);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(help(&["help", "skill", "install"]).contains("readback skill install"));
    let handoff = help(&["help", "handoff"]);
    assert!(handoff.contains("--no-pane") && handoff.contains("--pane"));
    for old in ["--no-rex", "--rex-block", "--cmux-surface", "--cmux "] {
        assert!(!handoff.contains(old), "{old}: {handoff}");
    }
    let setup = help(&["help", "setup"]);
    assert!(setup.contains("--panes <terminal,...|none>") && setup.contains("[--json]"));
    for old in ["--no-rex", "--rex", "--tmux", "--pane "] {
        assert!(!setup.contains(old), "{old}: {setup}");
    }
    let unknown = run(dir.path(), &["help", "skill", "nothing"]);
    assert_eq!(unknown.status.code(), Some(2));
}

#[test]
fn a_heading_can_be_longer_than_a_filename() {
    let dir = tempfile::tempdir().unwrap();
    let id = "more-detail-".repeat(24);
    fs::write(dir.path().join("draft.md"), format!("## {id}")).unwrap();
    let target = format!("draft.md#{id}");
    let out = run(dir.path(), &["handoff", &target, "--no-pane", "--json"]);
    assert!(out.status.success(), "{out:?}");
    assert!(value(&out)["command"].as_str().unwrap().contains(&target));
}

#[test]
fn feedback_json_items_have_the_cli_shape() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = "```js\nif (ready) {\n  run();\n}\n```\n";
    let from = code.find("run()").unwrap();
    let code = readback_core::add_comment(
        code,
        readback_core::SourceRange { from, to: from + 5 },
        "Explain the call.",
    )
    .unwrap()
    .markdown()
    .to_owned();
    fs::write(
        root.join("draft.md"),
        format!(
            "{{==Claim==}}{{>>@human: Q: why?<<}}\n\n{{~~rough~>specific~~}}{{>>@ai:codex<<}}{{>>Why this?<<}}\n\n{code}"
        ),
    )
    .unwrap();
    let output = run(root, &["feedback", "draft.md", "--json"]);
    assert!(output.status.success(), "{output:?}");
    // No byte offsets and no `waitsOn`: every item listed waits on the agent.
    assert_eq!(
        value(&output)["items"],
        json!([
            {
                "line": 1, "column": 1, "kind": "comment", "anchorText": "Claim",
                "question": true,
                "thread": [{"author": "@human", "content": "Q: why?", "question": true}],
            },
            {
                "line": 3, "column": 1, "kind": "suggestion",
                "suggestionKind": "substitution", "originalText": "rough",
                "replacementText": "specific", "author": "@ai:codex",
                "question": false,
                "thread": [{"content": "Why this?", "question": false}],
            },
            {
                "line": 11, "column": 1, "kind": "comment",
                "blockAnchor": {
                    "kind": "code", "startLine": 5, "endLine": 9,
                    "excerpt": "```js if (ready) { run(); } ```",
                },
                "question": false,
                "thread": [{"content": "`run()`: Explain the call.", "question": false}],
            },
        ])
    );
    let output = run(root, &["feedback", "draft.md"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("\"`run()`: Explain the call.\""));
}

#[test]
fn feedback_pending_diagnostics_size_and_check_contracts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("draft.md"),
        "{>>Please explain.<<}\n{>>Question?<<}{>>@ai:codex: Answer.<<}\n",
    )
    .unwrap();
    let out = run(root, &["feedback", "draft.md", "--json"]);
    assert!(out.status.success());
    let feedback = value(&out);
    assert_eq!(feedback["items"].as_array().unwrap().len(), 1);
    assert_eq!(feedback["summary"]["waitingOnReviewer"], 1);
    // Warnings alone are not markup errors.
    fs::write(
        root.join("draft.md"),
        "| A | B |\n| - | - |\n| {==a==}{>>x | y<<} | b |\n",
    )
    .unwrap();
    for command in ["feedback", "check"] {
        let out = run(root, &[command, "draft.md", "--json"]);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert_eq!(value(&out)["diagnostics"][0]["severity"], "warning");
    }
    fs::write(root.join("draft.md"), "é {>>Unclosed comment\n").unwrap();
    // The text message says feedback could not all be read, and names each error once.
    let out = run(root, &["feedback", "draft.md"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("could not read all feedback"), "{text}");
    assert!(
        !text.contains("No items are waiting on the agent."),
        "{text}"
    );
    assert_eq!(text.matches("1:3  ").count(), 1, "{text}");
    for command in ["feedback", "check"] {
        let out = run(root, &[command, "draft.md", "--json"]);
        assert_eq!(out.status.code(), Some(3));
        // The CLI's shape: a character column and no byte offset.
        let mut diagnostic = value(&out)["diagnostics"][0].clone();
        assert!(diagnostic["message"].is_string(), "{diagnostic}");
        diagnostic.as_object_mut().unwrap().remove("message");
        assert_eq!(
            diagnostic,
            json!({"severity": "error", "code": "unclosed-comment", "line": 1, "column": 3})
        );
    }
    // Replacing an invalid byte would shift every later offset; refuse the file instead.
    fs::write(root.join("draft.md"), b"a\xffb{>>hi<<}").unwrap();
    for command in ["feedback", "check", "show"] {
        let json = command != "show";
        let args = if json {
            vec![command, "draft.md", "--json"]
        } else {
            vec![command, "draft.md"]
        };
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        if json {
            let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
            assert_eq!(failure["error"]["code"], "encoding");
        }
    }
    // A document the system will not let it read is an I/O failure, not a path one.
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |mode| fs::set_permissions(root.join("draft.md"), fs::Permissions::from_mode(mode));
        mode(0o000).unwrap();
        // Root reads it anyway, so there is nothing to refuse.
        if fs::read(root.join("draft.md")).is_err() {
            for command in ["feedback", "check"] {
                let out = run(root, &[command, "draft.md", "--json"]);
                assert_eq!(out.status.code(), Some(1), "{out:?}");
                let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
                assert_eq!(failure["error"]["code"], "io");
            }
        }
        mode(0o644).unwrap();
    }
    // Feedback reads a document of any size.
    fs::write(root.join("draft.md"), "x".repeat(4 * 1024 * 1024)).unwrap();
    let out = run(root, &["feedback", "draft.md", "--json"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(value(&out)["diagnostics"], json!([]));
}
#[test]
fn real_socket_framing_and_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("data")).unwrap();
    // Open must send the canonical target rather than its alias.
    fs::write(root.join("draft.md"), "# Draft\n").unwrap();
    symlink("draft.md", root.join("alias.md")).unwrap();
    let listener = UnixListener::bind(root.join("data/readback.sock")).unwrap();
    let expected = fs::canonicalize(root.join("draft.md")).unwrap();
    let handler = serve_app(listener, |request, mut stream| {
        // A reply split across writes is still one reply.
        let body = format!("{}\n", json!({"result":{"delivered":false}}));
        stream.write_all(&body.as_bytes()[..4]).unwrap();
        stream.flush().unwrap();
        thread::sleep(Duration::from_millis(50));
        stream.write_all(&body.as_bytes()[4..]).unwrap();
        request
    });
    let out = run(root, &["open", "alias.md", "--json"]);
    assert!(out.status.success(), "{:?}", out);
    assert_eq!(value(&out)["delivered"], false);
    assert_eq!(handler.join().unwrap()["path"], expected.to_str().unwrap());
    fs::remove_file(root.join("data/readback.sock")).unwrap();
    let out = run(root, &["open", "draft.md"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("refusing to launch")
    );
}
#[test]
fn document_commands_name_a_symlink_by_its_markdown_target() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    fs::write(root.join("draft.txt"), "# Draft\n").unwrap();
    symlink("draft.txt", root.join("alias.md")).unwrap();

    // A Markdown name is not enough: the target must be Markdown too.
    let out = run(&root, &["show", "alias.md"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        error.contains(root.join("draft.txt").to_str().unwrap()),
        "{error}"
    );
    for command in ["check", "open", "feedback"] {
        let out = run(&root, &[command, "alias.md", "--json"]);
        assert_eq!(out.status.code(), Some(2), "{command}: {out:?}");
        assert!(out.stdout.is_empty());
        let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(failure["error"]["code"], "path");
        let error = failure["error"]["message"].as_str().unwrap();
        assert!(
            error.contains(root.join("draft.txt").to_str().unwrap()),
            "{error}"
        );
    }

    // A link, with or without `.md`, to a Markdown file is read and named as its target.
    fs::rename(root.join("draft.txt"), root.join("draft.md")).unwrap();
    fs::remove_file(root.join("alias.md")).unwrap();
    symlink("draft.md", root.join("alias.md")).unwrap();
    symlink("draft.md", root.join("link")).unwrap();
    let target = root.join("draft.md");
    for alias in ["alias.md", "link"] {
        let out = run(&root, &["show", alias]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"# Draft\n");
        for command in ["check", "feedback"] {
            let out = run(&root, &[command, alias, "--json"]);
            assert!(out.status.success(), "{command} {alias}: {out:?}");
            assert_eq!(value(&out)["path"], target.to_str().unwrap());
        }
    }

    // `..` after a symlink names the target's parent, as the filesystem resolves it.
    fs::create_dir_all(root.join("a")).unwrap();
    fs::create_dir_all(root.join("b/real")).unwrap();
    fs::write(root.join("a/draft.md"), "lexical").unwrap();
    fs::write(root.join("b/draft.md"), "real").unwrap();
    symlink(root.join("b/real"), root.join("a/link")).unwrap();
    let out = run(&root, &["show", "a/link/../draft.md"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout, b"real");
    let out = run(&root, &["feedback", "a/link/../draft.md", "--json"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        value(&out)["path"],
        root.join("b/draft.md").to_str().unwrap()
    );
}

/// `tour` writes a fresh copy of the tour into the profile's data and prints its path. The
/// copy is valid markup with nothing waiting on the agent, so an agent handed it reads only
/// what the reviewer sends.
#[test]
fn tour_writes_a_fresh_copy_into_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = run(root, &["tour"]);
    assert!(out.status.success(), "{out:?}");
    let path = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim_end());
    assert!(path.starts_with(fs::canonicalize(root.join("data")).unwrap()));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        readback_backend::tour::TEXT
    );

    fs::write(&path, "Changed.\n").unwrap();
    let out = run(root, &["tour", "--json"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(value(&out)["path"], json!(path));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        readback_backend::tour::TEXT
    );

    let out = run(root, &["feedback", path.to_str().unwrap(), "--json"]);
    assert!(out.status.success(), "{out:?}");
    let feedback = value(&out);
    assert_eq!(feedback["diagnostics"], json!([]));
    assert_eq!(feedback["items"], json!([]));
}

#[test]
fn skill_install_defaults_to_agent_roots_and_updates_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let packaged =
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../skill/readback/SKILL.md")).unwrap();
    let current = || -> Vec<bool> {
        let doctor = value(&run(root, &["doctor", "--json"]));
        let skills = doctor["skills"].as_array().unwrap().clone();
        skills
            .iter()
            .map(|s| s["current"].as_bool().unwrap())
            .collect()
    };
    // `run` sets HOME to `root`, where Claude Code is set up.
    fs::create_dir(root.join(".claude")).unwrap();
    let shared = root.join(".agents/skills/readback");
    let claude = root.join(".claude/skills/readback");
    assert!(run(root, &["skill", "install"]).status.success());
    assert_eq!(fs::read(shared.join("SKILL.md")).unwrap(), packaged);
    assert_eq!(fs::read(claude.join("SKILL.md")).unwrap(), packaged);

    // Installing again updates the skill and keeps unrelated files.
    fs::write(shared.join("unrelated"), "keep").unwrap();
    fs::write(shared.join("SKILL.md"), "old").unwrap();
    assert_eq!(current(), [false, true]);
    assert!(run(root, &["skill", "install"]).status.success());
    assert_eq!(fs::read(shared.join("SKILL.md")).unwrap(), packaged);
    assert_eq!(
        fs::read_to_string(shared.join("unrelated")).unwrap(),
        "keep"
    );
    assert_eq!(current(), [true, true]);

    // A Claude Code root linked to the shared one is the same directory.
    fs::remove_dir_all(root.join(".claude/skills")).unwrap();
    symlink(root.join(".agents/skills"), root.join(".claude/skills")).unwrap();
    assert!(run(root, &["skill", "install"]).status.success());
    assert_eq!(current(), [true]);

    // A named root works too; a readback symlink in it is left alone.
    assert!(run(root, &["skill", "install", "custom"]).status.success());
    assert_eq!(
        fs::read(root.join("custom/readback/SKILL.md")).unwrap(),
        packaged
    );
    fs::create_dir_all(root.join("mine")).unwrap();
    fs::write(root.join("mine/SKILL.md"), "mine").unwrap();
    fs::create_dir(root.join("linked")).unwrap();
    symlink(root.join("mine"), root.join("linked/readback")).unwrap();
    assert!(run(root, &["skill", "install", "linked"]).status.success());
    assert_eq!(
        fs::read_to_string(root.join("mine/SKILL.md")).unwrap(),
        "mine"
    );

    // Refused destinations are path errors; a copy that fails is an I/O error.
    fs::remove_file(shared.join("SKILL.md")).unwrap();
    fs::write(root.join("outside"), "private").unwrap();
    symlink(root.join("outside"), shared.join("SKILL.md")).unwrap();
    assert_eq!(run(root, &["skill", "install"]).status.code(), Some(2));
    assert_eq!(fs::read_to_string(root.join("outside")).unwrap(), "private");
    let out = run(root, &["skill", "install", "outside", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = run(root, &["skill", "install", "outside"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    // Skill commands have no JSON output, so --json is a usage error.
    let out = run(root, &["skill", "path", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(failure["error"]["code"], "usage");

    // Doctor reports a readback symlink as a link, which install leaves alone.
    fs::remove_dir_all(&shared).unwrap();
    symlink(root.join("mine"), &shared).unwrap();
    let doctor = value(&run(root, &["doctor", "--json"]));
    assert_eq!(
        doctor["skills"],
        json!([{"path": shared, "current": false, "link": root.join("mine")}])
    );
    let doctor = String::from_utf8(run(root, &["doctor"]).stdout).unwrap();
    assert!(!doctor.contains("skill install"), "{doctor}");
}
fn package(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}-prefix"))
}
fn resources(root: &Path, name: &str) -> PathBuf {
    package(root, name).join(RESOURCES)
}
fn identity(root: &Path, name: &str) -> PathBuf {
    resources(root, name).join("identifier")
}
/// A packaged copy of the CLI with `identifier`; returns the CLI.
fn bundle(root: &Path, name: &str, identifier: &str) -> PathBuf {
    let bin = package(root, name).join(PACKAGED_CLI);
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_readback"), &bin).unwrap();
    let skill = resources(root, name).join(SKILL_IN_RESOURCES);
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# Bundled test skill\n").unwrap();
    fs::write(identity(root, name), format!("{identifier}\n")).unwrap();
    // A test thread that forked while the copy was open for writing holds it open until
    // its child execs, and running the copy then fails with "Text file busy".
    loop {
        match Command::new(&bin).arg("--version").output() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(10));
            }
            result => {
                result.unwrap();
                break;
            }
        }
    }
    bin
}
#[test]
fn bundled_identity_survives_symlink_and_never_falls_back_to_production() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // READBACK_DATA_DIR places the profile, and looking does not create it.
    let report = value(&run(root, &["doctor", "--json"]));
    assert_eq!(
        report["socketPath"],
        root.join("data/readback.sock").to_str().unwrap()
    );
    assert!(!root.join("data").exists());
    // Each profile has its own socket in the home directory.
    let mut sockets: Vec<String> = [
        ("Readback", "com.readback.app"),
        ("Readback Dev", "com.readback.app.dev"),
        ("Readback Test", "com.readback.app.test"),
    ]
    .into_iter()
    .map(|(name, id)| {
        let bin = bundle(root, name, id);
        let link = root.join(name);
        symlink(&bin, &link).unwrap();
        let out = cli(link, root).args(["doctor", "--json"]).output().unwrap();
        assert!(out.status.success(), "{:?}", out);
        let socket = value(&out)["socketPath"].as_str().unwrap().to_owned();
        assert!(Path::new(&socket).starts_with(root), "{socket}");
        socket
    })
    .collect();
    sockets.sort();
    sockets.dedup();
    assert_eq!(sockets.len(), 3);
    for id in ["com.readback.unknown", ""] {
        let bin = bundle(root, "Unknown", id);
        let out = cli(bin, root).args(["doctor", "--json"]).output().unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    let bin = bundle(root, "Unknown", "com.readback.app");
    fs::write(identity(root, "Unknown"), "broken").unwrap();
    let out = cli(bin, root).args(["doctor", "--json"]).output().unwrap();
    assert!(!out.status.success());
}
/// Run `review` against a stand-in app that answers status, then answers the review with
/// `reply` (or closes without one) after rewriting the document to `saved`.
fn review(
    root: &Path,
    args: &[&str],
    saved: impl Into<String>,
    reply: Option<Value>,
    delay: Duration,
) -> (Value, Output) {
    let saved = saved.into();
    let listener = UnixListener::bind(root.join("data/readback.sock")).unwrap();
    let draft = root.join("draft.md");
    let handler = serve_app(listener, move |request, mut stream| {
        thread::sleep(delay);
        fs::write(draft, saved).unwrap();
        if let Some(reply) = reply {
            writeln!(stream, "{}", json!({"result": reply})).unwrap();
        }
        request
    });
    let out = run(root, args);
    fs::remove_file(root.join("data/readback.sock")).unwrap();
    (handler.join().unwrap(), out)
}
#[test]
fn review_waits_for_the_outcome_then_reports_feedback_as_sent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("data")).unwrap();
    fs::write(root.join("draft.md"), "draft").unwrap();
    let canonical = fs::canonicalize(root.join("draft.md")).unwrap();
    let saved = "Intro {>>Please explain.<<}\n";

    // Sent: exactly what feedback prints for the file as the reviewer sent it.
    let (request, out) = review(
        root,
        &["review", "draft.md"],
        saved,
        Some(json!({"outcome":"sent"})),
        // Longer than any request deadline: the wait has none.
        Duration::from_secs(1),
    );
    assert_eq!(request, json!({"operation":"review","path":canonical}));
    let expected = run(root, &["feedback", "draft.md"]);
    assert_eq!(
        (out.status.code(), &out.stdout),
        (expected.status.code(), &expected.stdout)
    );
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("Please explain.")
    );
    assert!(!out.stderr.is_empty());
    let (_, out) = review(
        root,
        &["review", "draft.md", "--json"],
        saved,
        Some(json!({"outcome":"sent"})),
        Duration::ZERO,
    );
    let mut expected = value(&run(root, &["feedback", "draft.md", "--json"]));
    expected["outcome"] = json!("sent");
    assert_eq!(value(&out), expected);
    // The reviewer may have taken the document past any size.
    let (_, out) = review(
        root,
        &["review", "draft.md", "--json"],
        format!("{}\n\n{saved}", "x".repeat(4 * 1024 * 1024)),
        Some(json!({"outcome":"sent"})),
        Duration::ZERO,
    );
    assert!(out.status.success(), "{:?}", out.status);
    assert_eq!(value(&out)["items"].as_array().unwrap().len(), 1);
    // Unreadable feedback exits as feedback does.
    let (_, out) = review(
        root,
        &["review", "draft.md"],
        "é {>>Unclosed\n",
        Some(json!({"outcome":"sent"})),
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(3));
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("could not read all feedback")
    );

    // Closed: no items, even though feedback is saved.
    let (_, out) = review(
        root,
        &["review", "draft.md"],
        saved,
        Some(json!({"outcome":"closed"})),
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        !String::from_utf8(out.stdout)
            .unwrap()
            .contains("Please explain.")
    );
    let (_, out) = review(
        root,
        &["review", "draft.md", "--json"],
        saved,
        Some(json!({"outcome":"closed"})),
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(value(&out), json!({"path":canonical,"outcome":"closed"}));

    // Approved: no items, the outcome and the agent's questions left unanswered.
    let (_, out) = review(
        root,
        &["review", "draft.md"],
        saved,
        Some(json!({"outcome":"approved","unansweredQuestions":1})),
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("approved")
            && text.contains("1 of your questions")
            && !text.contains("Please explain."),
        "{text}"
    );
    let (_, out) = review(
        root,
        &["review", "draft.md", "--json"],
        saved,
        Some(json!({"outcome":"approved","unansweredQuestions":1})),
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        value(&out),
        json!({"path":canonical,"outcome":"approved","unansweredQuestions":1})
    );

    // The app going away without a reply is an app failure.
    let (_, out) = review(
        root,
        &["review", "draft.md", "--json"],
        saved,
        None,
        Duration::ZERO,
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let last = String::from_utf8(out.stderr).unwrap();
    let failure: Value = serde_json::from_str(last.lines().last().unwrap()).unwrap();
    assert_eq!(failure["error"]["code"], "app");

    // Usage and path errors come before the app is contacted (no socket here).
    for args in [vec!["review"], vec!["review", "missing.md"]] {
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty());
    }
}
#[test]
fn socket_replies_are_bounded_timed_and_do_not_disclose_backend_secrets() {
    for mode in ["oversize", "malformed", "secret", "timeout"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("data")).unwrap();
        fs::write(root.join("draft.md"), "draft").unwrap();
        let listener = UnixListener::bind(root.join("data/readback.sock")).unwrap();
        // The silent app holds its connection open until the CLI has given up.
        let (release, held) = std::sync::mpsc::channel::<()>();
        let handler = serve_app(listener, move |_, mut stream| match mode {
            "oversize" => {
                let _ = stream.write_all(&vec![b'x'; 1048577]);
            }
            "malformed" => {
                let _ = stream.write_all(b"not-json\n");
            }
            "secret" => {
                let _ = writeln!(stream, "{}", json!({"error":"secret-launch-token"}));
            }
            "timeout" => {
                let _ = held.recv_timeout(Duration::from_secs(5));
            }
            _ => unreachable!(),
        });
        let start = std::time::Instant::now();
        let out = run(root, &["open", "draft.md"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(
            !String::from_utf8(out.stderr)
                .unwrap()
                .contains("secret-launch-token")
        );
        assert!(start.elapsed() < Duration::from_secs(3));
        drop(release);
        handler.join().unwrap();
    }
}
#[test]
fn protocol_and_version_come_from_shared_sources() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        run(dir.path(), &["help", "criticmarkup"]).stdout,
        format!("{}\n", readback_core::AGENT_REVIEW_PROTOCOL).as_bytes()
    );
    assert_eq!(
        run(dir.path(), &["--version"]).stdout,
        format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    // Help lists each command with the flags it accepts, and one command's help gives its
    // usage.
    let overview = String::from_utf8(run(dir.path(), &["help"]).stdout).unwrap();
    for form in [
        "read <path> [--theme <light|dark|system>]",
        "show <path> [--original]",
        "doctor [--json]",
        "skill install [<skills-dir>...]",
    ] {
        assert!(
            overview.lines().any(|line| line.trim() == form),
            "{overview}"
        );
    }
    let order = ["read ", "open ", "handoff ", "setup ", "skill path"].map(|name| {
        overview
            .lines()
            .position(|line| line.trim_start().starts_with(name))
            .unwrap()
    });
    assert!(order.is_sorted(), "{overview}");
    let out = run(dir.path(), &["help", "review"]);
    assert!(out.status.success(), "{out:?}");
    let review = String::from_utf8(out.stdout).unwrap();
    assert!(
        review.contains("readback review <path> [--json]"),
        "{review}"
    );
    assert_eq!(run(dir.path(), &["help", "nope"]).status.code(), Some(2));
    // Flags may come before the command.
    fs::write(dir.path().join("draft.md"), "# Draft\n").unwrap();
    let out = run(dir.path(), &["--json", "check", "draft.md"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(value(&out)["diagnostics"], json!([]));
}

// Doctor alone cannot catch an open implementation that hardcodes production.
#[test]
fn bundled_test_cli_uses_test_socket_with_production_present() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    // The default macOS temporary directory plus the profile suffix exceeds sun_path.
    let dir = tempfile::Builder::new()
        .prefix("ib")
        .tempdir_in("/tmp")
        .unwrap();
    let root = dir.path();
    let link = root.join("readback");
    symlink(bundle(root, "Test", "com.readback.app.test"), &link).unwrap();
    let production = bundle(root, "Readback", "com.readback.app");
    let socket = |bin: &Path| {
        let report = value(&cli(bin, root).args(["doctor", "--json"]).output().unwrap());
        let socket = PathBuf::from(report["socketPath"].as_str().unwrap());
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        UnixListener::bind(socket).unwrap()
    };
    let file = root.join("draft.md");
    fs::write(&file, "# One\n\nfirst\n").unwrap();
    let expected = fs::canonicalize(&file).unwrap();

    // Production answers as a running app, so a request routed there cannot launch the
    // real one; it counts what reaches it.
    let reached = Arc::new(AtomicUsize::new(0));
    let trap = socket(&production);
    let count = Arc::clone(&reached);
    thread::spawn(move || {
        for stream in trap.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let reply = if request(&stream)["operation"] == "status" {
                json!({"result":{"app":"readback","pid":42,"protocol":1,"version":"0.2.0"}})
            } else {
                json!({"result":{"delivered":true}})
            };
            let _ = writeln!(stream, "{reply}");
        }
    });
    let test = serve_app(socket(&link), |request, mut stream| {
        writeln!(stream, "{}", json!({"result":{"delivered":true}})).unwrap();
        request
    });
    let opened = cli(&link, root)
        .args(["open", "draft.md", "--json"])
        .output()
        .unwrap();
    assert!(opened.status.success(), "{opened:?}");
    assert_eq!(reached.load(Ordering::SeqCst), 0, "production was asked");
    assert_eq!(value(&opened)["path"], expected.to_str().unwrap());
    let request = test.join().unwrap();
    assert_eq!(request["operation"], "open");
    assert_eq!(request["path"], expected.to_str().unwrap());
}

/// Install a stand-in for the app at `path` that records its arguments in `log` and quits.
#[cfg(not(target_os = "macos"))]
fn fake_app(path: &Path, log: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!(
            "#!/bin/sh\nprintf 'launched:%d\\n' \"$#\" > '{}'\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
#[cfg(not(target_os = "macos"))]
#[test]
fn open_launches_the_packaged_app_or_the_one_on_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("draft.md"), "# Draft\n").unwrap();
    let packaged = bundle(root, "Test", "com.readback.app.test");
    let (sibling, on_path) = (root.join("sibling"), root.join("on-path"));
    fake_app(&packaged.with_file_name("readback-gui"), &sibling);
    fake_app(&root.join("path/readback-gui"), &on_path);
    let open = |bin: &Path| {
        let out = cli(bin, root)
            .args(["open", "draft.md"])
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", root.join("path").display()),
            )
            .output()
            .unwrap();
        // The stand-in quits without serving the socket, and open says so.
        assert_eq!(out.status.code(), Some(1), "{out:?}");
    };
    // A packaged CLI starts the app beside it (with no argv path; open sends it on the socket).
    open(&packaged);
    assert_eq!(fs::read_to_string(&sibling).unwrap(), "launched:0\n");
    assert!(!on_path.exists());
    // An unpackaged CLI starts the app on PATH, not a checkout build beside it.
    fs::remove_file(&sibling).unwrap();
    open(Path::new(env!("CARGO_BIN_EXE_readback")));
    assert_eq!(fs::read_to_string(&on_path).unwrap(), "launched:0\n");
    assert!(!sibling.exists());
}
#[test]
fn an_outdated_packaged_skill_is_never_installed_or_called_current() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // This package's skill file doesn't match its program.
    let bin = bundle(root, "Test", "com.readback.app.test");
    let run = |args: &[&str]| cli(&bin, root).args(args).output().unwrap();
    let path = String::from_utf8(run(&["skill", "path"]).stdout).unwrap();
    let outdated = fs::read(Path::new(path.trim_end()).join("SKILL.md")).unwrap();
    let skill = root.join(".agents/skills/readback/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, &outdated).unwrap();
    let current = || value(&run(&["doctor", "--json"]))["skills"][0]["current"].clone();
    assert_eq!(current(), false);
    assert!(run(&["skill", "install"]).status.success());
    let expected = include_bytes!("../../skill/readback/SKILL.md");
    assert_eq!(fs::read(&skill).unwrap(), expected);
    assert_eq!(current(), true);
}

#[test]
fn doctor_distinguishes_stale_socket_from_running_app() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let address = root.join("data/readback.sock");
    fs::create_dir_all(address.parent().unwrap()).unwrap();
    drop(UnixListener::bind(&address).unwrap());
    let report = value(&run(root, &["doctor", "--json"]));
    assert_eq!(report["socketExists"], true);
    assert_eq!(report["appRunning"], false);
    let _server = readback_backend::socket::listen(
        &address,
        readback_backend::events::Registry::new().unwrap(),
        "0.2.0",
    )
    .unwrap();
    let report = value(&run(root, &["doctor", "--json"]));
    assert_eq!(report["appRunning"], true);
    assert_eq!(report["desktop"]["runningVersion"], "0.2.0");
    assert_eq!(report["desktop"]["protocol"], 1);
    assert_eq!(report["desktop"]["compatible"], true);
    assert_eq!(report["handoff"]["viewer"], "terminal");
}

#[test]
fn handoff_defaults_to_terminal_even_with_a_running_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("data")).unwrap();
    let name = "Jane's $draft.md";
    fs::write(root.join(name), "# One").unwrap();
    let path = fs::canonicalize(root.join(name)).unwrap();
    let listener = UnixListener::bind(root.join("data/readback.sock")).unwrap();
    let handler = serve_app(listener, |request, mut stream| {
        writeln!(stream, "{}", json!({"result":{"delivered":false}})).unwrap();
        request
    });
    assert_eq!(
        value(&run(root, &["handoff", name, "--json"]))["outcome"],
        "manual"
    );
    let config = root.join(".config/readback");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("config.toml"), "[handoff]\nviewer='desktop'").unwrap();
    assert_eq!(
        value(&run(
            root,
            &["handoff", name, "--viewer", "terminal", "--json"]
        ))["viewer"],
        "terminal"
    );
    let out = run(root, &["handoff", name, "--json"]);
    assert_eq!(
        value(&out),
        json!({"outcome":"queued","viewer":"desktop","delivered":false,"path":path})
    );
    assert_eq!(
        handler.join().unwrap(),
        json!({"operation":"open","path":path})
    );
    fs::write(config.join("config.toml"), "[handoff]\nviewer='terminal'").unwrap();
    let out = run(root, &["handoff", name, "--json"]);
    let result = value(&out);
    assert_eq!(result["outcome"], "manual");
    let check = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "set -- {}; printf %s \"$3\"",
            result["command"].as_str().unwrap()
        ))
        .output()
        .unwrap();
    assert_eq!(check.stdout, path.as_os_str().as_encoded_bytes());
    let out = run(root, &["handoff", name, "--viewer", "desktop"]);
    assert_eq!(out.status.code(), Some(1));
    fs::write(config.join("config.toml"), "[terminal.rex]\nratio=100").unwrap();
    let out = run(root, &["handoff", name, "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["code"], "config");
    assert!(error.to_string().contains("terminal.rex.ratio"), "{error}");
    assert_eq!(run(root, &["handoff", "missing.md"]).status.code(), Some(2));
}

#[test]
fn setup_previews_and_reverses_only_owned_content() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let codex = root.join("custom-codex");
    let claude = root.join("custom-claude");
    let xdg = root.join("config");
    let config = xdg.join("readback/config.toml");
    let agents = codex.join("AGENTS.md");
    let rule = claude.join("rules/readback.md");
    let skill = root.join(".agents/skills/readback/SKILL.md");
    for path in [
        &codex,
        &claude,
        &xdg.join("readback"),
        &root.join(".agents/skills"),
    ] {
        fs::create_dir_all(path).unwrap();
    }
    symlink(root.join(".agents/skills"), claude.join("skills")).unwrap();
    let original = "# Existing\r\n\r\nKeep me";
    fs::write(&agents, original).unwrap();
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o600)).unwrap();
    let original_config = "# keep\n[handoff]\nviewer='desktop' # choice\n[terminal]\ntheme='system'\n[terminal.rex]\nratio=34\nsplit='left'\nadditional='stack' # stack\n[extra]\nsetting=true\n";
    fs::write(&config, original_config).unwrap();
    let invoke = |args: &[&str]| {
        cli(env!("CARGO_BIN_EXE_readback"), root)
            .env("CODEX_HOME", &codex)
            .env("CLAUDE_CONFIG_DIR", &claude)
            .env("XDG_CONFIG_HOME", &xdg)
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(invoke(&["setup"]).status.code(), Some(2));
    let preview = invoke(&["setup", "--panes", "rex", "--dry-run"]);
    assert!(preview.status.success(), "{preview:?}");
    assert!(String::from_utf8_lossy(&preview.stdout).contains("Shared skill"));
    assert!(!skill.exists() && !rule.exists());
    assert_eq!(fs::read_to_string(&agents).unwrap(), original);
    assert_eq!(fs::read_to_string(&config).unwrap(), original_config);
    let setup = || invoke(&["setup", "--panes", "rex", "--yes"]);
    let installed = setup();
    assert!(installed.status.success(), "{installed:?}");
    let expected = fs::read_to_string(&agents).unwrap();
    assert!(expected.starts_with(original));
    assert!(expected.contains("readback handoff"));
    assert_eq!(
        fs::metadata(&agents).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        fs::read_to_string(&rule)
            .unwrap()
            .contains("readback handoff")
    );
    assert!(!claude.join("CLAUDE.md").exists());
    assert!(
        fs::read_to_string(&skill)
            .unwrap()
            .contains("readback handoff")
    );
    let updated = fs::read_to_string(&config).unwrap();
    for saved in [
        "# keep",
        "# choice",
        "theme='system'",
        "ratio=34",
        "additional='stack' # stack",
        "split='left'",
        "setting=true",
    ] {
        assert!(updated.contains(saved), "{updated}");
    }
    assert!(setup().status.success());
    assert_eq!(fs::read_to_string(&config).unwrap(), updated);
    assert_eq!(fs::read_to_string(&agents).unwrap(), expected);
    let report = value(&invoke(&["doctor", "--json"]));
    // The names that `setup --agent` takes.
    assert_eq!(report["instructions"][0]["agent"], "codex");
    assert_eq!(report["instructions"][1]["agent"], "claude");
    assert_eq!(report["configPath"], json!(config));
    assert_eq!(report["handoff"]["viewer"], "terminal");
    assert_eq!(report["terminals"]["rex"]["settings"]["ratio"], 34);
    assert_eq!(
        report["terminals"]["rex"]["settings"]["additional"],
        "stack"
    );
    assert_eq!(report["terminals"]["rex"]["settings"]["enabled"], true);
    assert_eq!(report["instructions"][0]["status"], "current");
    assert_eq!(report["instructions"][1]["status"], "current");
    assert_eq!(report["skills"].as_array().unwrap().len(), 1);
    fs::write(
        &rule,
        fs::read_to_string(&rule)
            .unwrap()
            .replace("Document review", "Mine"),
    )
    .unwrap();
    assert!(setup().status.success());
    let report = value(&invoke(&["doctor", "--json"]));
    assert_eq!(report["instructions"][1]["status"], "modified");
    assert!(invoke(&["setup", "--remove", "--yes"]).status.success());
    assert_eq!(fs::read_to_string(&agents).unwrap(), original);
    assert!(fs::read_to_string(&rule).unwrap().contains("Mine"));
    assert!(config.exists() && skill.exists());
}

#[test]
fn setup_clarifies_when_to_skip_readback_only_in_unedited_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let agents = root.join(".codex/AGENTS.md");
    fs::create_dir_all(agents.parent().unwrap()).unwrap();
    let old = "Skip ordinary repository edits and short conversational answers.";
    let new = "Do not use Readback for ordinary repository edits or short conversational answers.";
    let setup = |args: &[&str]| {
        let out = run(root, &[&["setup", "--agent", "codex"], args].concat());
        assert!(out.status.success(), "{out:?}");
        out
    };
    let manual = value(&run(
        root,
        &["setup", "--agent", "other", "--dry-run", "--json"],
    ));
    let guidance = manual["manualInstructions"].as_str().unwrap();
    assert!(guidance.contains(new));
    let section = format!("<!-- readback:start -->\n{guidance}\n<!-- readback:end -->\n");
    let previous = section.replace(new, old);
    let original = format!("{old}\n\n{previous}Keep this.\n").replace('\n', "\r\n");
    fs::write(&agents, &original).unwrap();
    let preview = setup(&["--dry-run"]);
    assert!(String::from_utf8_lossy(&preview.stdout).contains(new));
    assert_eq!(fs::read_to_string(&agents).unwrap(), original);
    setup(&["--yes"]);
    assert_eq!(
        fs::read_to_string(&agents).unwrap(),
        format!("{old}\n\n{section}Keep this.\n").replace('\n', "\r\n")
    );

    let custom = previous.replace("Document review", "My review");
    fs::write(&agents, &custom).unwrap();
    setup(&["--yes"]);
    setup(&["--remove", "--yes"]);
    assert_eq!(fs::read_to_string(&agents).unwrap(), custom);

    fs::write(&agents, previous).unwrap();
    setup(&["--remove", "--yes"]);
    assert!(!agents.exists());
}

#[test]
fn setup_respects_overrides_symlinks_conflicts_and_invalid_config() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let codex = root.join(".codex");
    let claude = root.join(".claude/rules");
    let config = root.join(".config/readback/config.toml");
    fs::create_dir_all(&codex).unwrap();
    fs::create_dir_all(&claude).unwrap();
    fs::write(codex.join("AGENTS.override.md"), "personal").unwrap();
    fs::write(claude.join("readback.md"), "unmanaged").unwrap();
    let setup = || {
        run(
            root,
            &["setup", "--yes", "--agent", "codex", "--agent", "claude"],
        )
    };
    let out = setup();
    assert!(out.status.success(), "{out:?}");
    let report = value(&run(root, &["doctor", "--json"]));
    assert_eq!(report["instructions"][0]["shadowed"], true);
    assert_eq!(report["instructions"][1]["status"], "conflict");
    assert!(!codex.join("AGENTS.md").exists());
    assert_eq!(
        fs::read_to_string(claude.join("readback.md")).unwrap(),
        "unmanaged"
    );
    fs::rename(codex.join("AGENTS.override.md"), root.join("personal")).unwrap();
    symlink(root.join("personal"), codex.join("AGENTS.md")).unwrap();
    assert!(setup().status.success());
    assert!(codex.join("AGENTS.md").is_symlink());
    assert_eq!(
        fs::read_to_string(root.join("personal")).unwrap(),
        "personal"
    );
    let skill = root.join(".agents/skills/readback/SKILL.md");
    fs::write(&skill, "custom skill").unwrap();
    assert!(!setup().status.success());
    assert_eq!(fs::read_to_string(skill).unwrap(), "custom skill");
    fs::write(&config, "[handoff]\nviewer='bad'").unwrap();
    assert!(!setup().status.success());
    // The whole report still prints, but a script can see that something is wrong.
    let out = run(root, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report["configError"].is_string());
    assert!(report["handoff"]["viewer"].is_null());
}

#[test]
fn setup_other_is_skill_only_and_uses_the_package_profile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bin = bundle(root, "Test", "com.readback.app.test");
    let install = cli(&bin, root)
        .env("XDG_CONFIG_HOME", "relative")
        .args(["setup", "--yes", "--agent", "other", "--viewer", "terminal"])
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    assert!(String::from_utf8_lossy(&install.stdout).contains("readback handoff"));
    assert!(root.join(".config/readback-test/config.toml").exists());
    assert!(root.join(".agents/skills/readback/SKILL.md").exists());
    assert!(!root.join(".config/readback").exists());
    assert!(!root.join(".codex").exists() && !root.join(".claude").exists());
}

#[test]
fn rex_requires_verified_ownership_and_reuses_a_live_reader_in_the_same_window() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let name = "plan '$(false).md";
    fs::write(root.join(name), "# Plan").unwrap();
    let rex = root.join("rex");
    fs::write(&rex,r#"#!/bin/sh
set -eu
[ "$1" = --autostart=false ]
shift 2
case "$1 $2" in
  'whoami --json') echo '{"session_id":"s","block_id":"agent","window_id":"w","host_id":"host"}' ;;
  'block call')
    if [ "$7" = size ]; then echo '{"columns":220,"rows":60}'; exit; fi
    [ "$4" = s ] && [ "$5" = -b ] && [ "$7" = process ]
    if [ "$6" = agent ]; then
        printf '{"child":{"pid":%s}}\n' "${REX_TEST_PARENT:-1}"
    else
        printf '{"child":{"path":"%s"}}\n' "$REX_TEST_BIN"
    fi ;;
  'block ls')
    if [ -e splits ]; then
      echo '{"blocks":[{"window_id":"w","host_id":"host","placement":"placed","block_id":"agent"},{"window_id":"w","host_id":"host","placement":"placed","block_id":"reader"}]}'
    else
      echo '{"blocks":[{"window_id":"w","host_id":"host","placement":"placed","block_id":"agent"}]}'
    fi ;;
  'window new')
    printf '%s\n' "$@" >> splits
    echo '{"window_id":"new","block_ids":["second"]}' ;;
  'split -s')
    printf '%s\n' "$@" >> splits
    echo '{"anchor_id":"agent","block_ids":["reader"]}' ;;
  *) exit 1 ;;
esac
"#).unwrap();
    fs::set_permissions(&rex, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(root.join(".config/readback")).unwrap();
    fs::write(
        root.join(".config/readback/config.toml"),
        "[handoff]\nviewer='terminal'\n[terminal.rex]\nenabled=true\nratio=38\nsplit='left'",
    )
    .unwrap();
    let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
    let invoke = |block: &str, args: &[&str], automatic: bool| {
        let mut cmd = cli(&bin, &root);
        cmd.env("PATH", &root)
            .env("REX_TEST_BIN", &bin)
            .env("REX_BLOCK", block);
        if automatic {
            cmd.env("REX_TEST_PARENT", std::process::id().to_string());
        } else {
            cmd.env_remove("REX_TEST_PARENT");
        }
        let out = cmd
            .args(["handoff", name, "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        value(&out)
    };
    for result in [
        invoke("stale", &[], true),
        invoke("agent", &[], false),
        invoke("agent", &["--pane", "rex:wrong/agent"], false),
        invoke("agent", &["--no-pane"], true),
    ] {
        assert_eq!(result["outcome"], "manual");
        assert!(result["reason"].is_string());
    }
    let log = root.join("splits");
    assert!(!log.exists());
    let created = invoke("agent", &[], true);
    assert_eq!(created["terminal"], "rex", "{created}");
    assert_eq!(created["id"], "reader");
    assert_eq!(created["outcome"], "opened");
    let reused = invoke("other", &["--pane", "rex:s/agent"], false);
    assert_eq!(reused["outcome"], "reused", "{reused}");
    for pane in ["rex:", "rex:s", "rex:s/", "rex:/agent", "rex:s/a/b"] {
        let out = run(&root, &["handoff", name, "--pane", pane]);
        assert_eq!(out.status.code(), Some(2), "{pane}: {out:?}");
    }
    let expected = format!(
        "split\n-s\ns\n-b\nagent\n--split\nleft\n--ratio\n38\n--label\n{}/{name} · Readback\n--focus=false\n--shell=none\n--json\n--\n{}\nread\n{}\n",
        root.file_name().unwrap().to_string_lossy(),
        bin.display(),
        root.join(name).display()
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), expected);

    let anchored = |target: &str| {
        cli(&bin, &root)
            .env("PATH", &root)
            .env("REX_TEST_BIN", &bin)
            .env("REX_TEST_PARENT", std::process::id().to_string())
            .env("REX_BLOCK", "agent")
            .args(["handoff", target, "--json"])
            .output()
            .unwrap()
    };
    // A reader that cannot acknowledge the jump must never be reported as
    // having moved, nor replaced with another split.
    let unconfirmed = anchored(&format!("{name}#plan"));
    assert_eq!(unconfirmed.status.code(), Some(1));
    assert!(unconfirmed.stdout.is_empty());
    fs::write(root.join("other.md"), "# Test\n\n### New section").unwrap();
    let missing = anchored("other.md#missing");
    assert_eq!(missing.status.code(), Some(2));
    assert_eq!(fs::read_to_string(&log).unwrap(), expected);
    let created = value(&anchored("other.md#new-section"));
    assert_eq!(created["path"], json!(root.join("other.md")));
    assert_eq!(created["outcome"], "opened");
    let splits = fs::read_to_string(log).unwrap();
    assert_eq!(created["placement"], "tab");
    assert!(splits.contains("/other.md\n--focus=false"));
    assert!(splits.ends_with("/other.md#new-section\n"));
}

#[test]
fn rex_measures_the_anchor_and_reuses_only_its_own_tabs() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let bin = fs::canonicalize(env!("CARGO_BIN_EXE_readback")).unwrap();
    let rex = root.join("rex");
    fs::write(&rex, r#"#!/bin/sh
set -eu
shift 2
case "$1 $2" in
  'whoami --json')
    printf '{"session_id":"s","block_id":"agent","window_id":"%s","host_id":"h"}\n' "$WINDOW" ;;
  'block ls')
    tab=''
    if [ -e created ]; then tab=',{"block_id":"tab","window_id":"t","host_id":"h","placement":"placed"}'; fi
    printf '{"blocks":[{"block_id":"agent","window_id":"%s","host_id":"h","placement":"placed"},{"block_id":"side","window_id":"w","host_id":"h","placement":"placed"}%s]}\n' "$WINDOW" "$tab" ;;
  'block call')
    if [ "$7" = size ]; then
        echo "$6" >> measured
        if [ "$6" = side ]; then echo '{"columns":86,"rows":58}'; else echo "$SIZE"; fi
    else
        printf '{"child":{"pid":1,"path":"%s"}}\n' "$BIN"
    fi ;;
  'window new')
    if [ -e created ]; then
        echo '{"window_id":"t2","block_ids":["tab2"]}'
    else
        echo '{"window_id":"t","block_ids":["tab"]}'
    fi
    echo "$@" >> created ;;
  'split -s')
    echo "$@" >> created
    printf '{"anchor_id":"%s","block_ids":["split"]}\n' "$5" ;;
  *) exit 1 ;;
esac
"#).unwrap();
    fs::set_permissions(rex, fs::Permissions::from_mode(0o755)).unwrap();
    let state = root.join("data/terminal/rex.json");
    let config = root.join(".config/readback/config.toml");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(root.join("draft.md"), "# Draft").unwrap();
    let ask = |window, columns| {
        let out = cli(&bin, &root)
            .env("PATH", &root)
            .env("BIN", &bin)
            .env("READBACK_DATA_DIR", root.join("data"))
            .env("SIZE", json!({"columns":columns,"rows":58}).to_string())
            .env("WINDOW", window)
            .args(["handoff", "draft.md", "--pane", "rex:s/agent", "--json"])
            .output()
            .unwrap();
        value(&out)
    };
    let created = root.join("created");
    let tab = ask("w", 120);
    assert_eq!(tab["placement"], "tab", "{tab}");
    assert_eq!(tab["id"], "tab");
    let log = fs::read_to_string(&created).unwrap();
    assert!(
        log.starts_with("window new -s s Readback · ")
            && log.contains("--focus=false --shell=none")
    );
    assert_eq!(ask("w", 240)["outcome"], "reused");
    assert_eq!(fs::read_to_string(&created).unwrap(), log);
    assert_eq!(ask("unrelated", 240)["id"], "split");
    let side = json!([["side", root.join("other.md")]]).to_string();
    fs::write(&state, &side).unwrap();
    assert_eq!(ask("w", 400)["placement"], "tab");
    fs::write(&state, &side).unwrap();
    fs::write(config, "[terminal.rex]\nadditional='stack'\nfocus=true").unwrap();
    assert_eq!(ask("w", 80)["id"], "split");
    let log = fs::read_to_string(created).unwrap();
    assert!(
        log.lines()
            .last()
            .unwrap()
            .starts_with("split -s s -b side --split below --ratio 50")
    );
    assert!(log.lines().last().unwrap().contains("--focus=true"));
    assert_eq!(
        fs::read_to_string(root.join("measured")).unwrap(),
        "agent\nagent\nside\n"
    );
}

#[test]
fn rex_lua_finds_only_a_unique_foreground_agent() {
    let lua = mlua::Lua::new();
    let lookup = lua
        .load(include_str!("../src/rex/agent.lua"))
        .set_name("agent.lua")
        .into_function()
        .unwrap();
    lua.load(include_str!("contracts/rex.lua"))
        .set_name("contracts/rex.lua")
        .call::<()>(lookup)
        .unwrap();
}

#[test]
fn detached_agent_handoffs_require_a_unique_live_session_and_never_retry_a_split() {
    for (key, agent) in [
        ("CODEX_THREAD_ID", "codex"),
        ("CLAUDE_CODE_SESSION_ID", "claude"),
        ("PI_SESSION_ID", "pi"),
    ] {
        detached_agent_handoff(key, agent);
    }
}

fn detached_agent_handoff(key: &str, agent: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let thread = "01234567-89ab-7cde-8012-3456789abcde";
    fs::write(root.join("draft.md"), "# Example").unwrap();
    let rex = root.join("rex");
    fs::write(&rex, r#"#!/bin/sh
set -eu
[ "$1" = --autostart=false ] && [ "$2" = --timeout=2s ]
shift 2
case "$1 $2" in
  'whoami --json')
    if [ "$SCENARIO" = denied ]; then
      echo 'connect: operation not permitted' >&2
      exit 4
    elif [ "$REX_BLOCK" = unrelated ]; then
      echo '{"host_id":"local","session_id":"other","window_id":"w2","block_id":"unrelated"}'
    else
      echo '{"host_id":"local"}'
    fi ;;
  'do -e')
    [ -z "$REX_BLOCK" ] && [ "$3" = "$LUA" ] && [ "$4" = --args ] && [ "$6" = --json ] || exit 1
    if [ "$5" = "$VERIFY" ]; then
        if [ "$SCENARIO" = switched ]; then echo '{"matches":false}'; else echo '{"matches":true}'; fi
        exit
    fi
    [ "$5" = "$LOOKUP" ] || exit 1
    echo scan >> calls
    case "$SCENARIO" in
      duplicate) echo '{"status":"ambiguous"}' ;;
      missing) echo '{"status":"missing"}' ;;
      incomplete) echo 'PRIVATE=secret' >&2; exit 1 ;;
      remote) echo '{"status":"found","agent":"pi","host_id":"remote","session_id":"one","window_id":"w","block_id":"agent"}' ;;
      *) printf '{"status":"found","agent":"%s","host_id":"local","session_id":"one","window_id":"w","block_id":"agent"}\n' "$AGENT" ;;
    esac ;;
  'block ls')
    if [ "$4" = other ]; then
      echo '{"blocks":[{"window_id":"w2","block_id":"unrelated","placement":"placed","host_id":"local"}]}'
      exit
    fi
    [ "$4" = one ] || exit 1
    echo '{"blocks":[{"window_id":"w","block_id":"agent","placement":"placed","host_id":"local"}]}' ;;
  'block call')
    if [ "$7" = size ]; then echo '{"columns":180,"rows":60}'; exit; fi
    [ "$6 $7" = "unrelated process" ] || exit 1
    printf '{"child":{"pid":%s}}\n' "$PANE_PID" ;;
  'split -s')
    printf '%s %s %s\n' "$3" "$5" "$REX_BLOCK" >> splits
    if [ "$SCENARIO" = split_failed ]; then echo 'permission denied' >&2; exit 1; fi
    printf '{"anchor_id":"%s","block_ids":["reader"]}\n' "$5" ;;
  *) exit 1 ;;
esac
"#).unwrap();
    fs::set_permissions(rex, fs::Permissions::from_mode(0o755)).unwrap();
    let mut lookup = json!({(agent):thread});
    if agent == "pi" {
        lookup["pi_file"] = json!("/tmp/a \"quoted\" session.jsonl");
    }
    let mut verify = lookup.clone();
    verify["verify"] = json!({"session_id":"one", "block_id":"agent"});
    // Codex's shared app server can be a real descendant of an unrelated
    // pane. Its process tree and REX_BLOCK agree, but the thread runs elsewhere.
    let pane_pid = if agent == "codex" {
        std::process::id()
    } else {
        1
    };
    let invoke = |scenario: &str, block: &str, args: &[&str]| {
        let mut cmd = cli(env!("CARGO_BIN_EXE_readback"), root);
        cmd.env("PATH", root)
            .env("SCENARIO", scenario)
            .env("AGENT", agent)
            .env("PANE_PID", pane_pid.to_string())
            .env("LUA", include_str!("../src/rex/agent.lua"))
            .env("LOOKUP", lookup.to_string())
            .env("VERIFY", verify.to_string())
            .env("PI_SESSION_FILE", "/tmp/a \"quoted\" session.jsonl")
            .env(
                key,
                if scenario == "invalid" {
                    "bad-id"
                } else {
                    thread
                },
            );
        if !block.is_empty() {
            cmd.env("REX_BLOCK", block);
        }
        let out = cmd.args(args).arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("secret"));
        assert!(out.stderr.is_empty());
        value(&out)
    };
    let handoff = ["handoff", "draft.md", "--pane", "rex"];
    let denied = invoke("denied", "gone", &handoff);
    assert_eq!(denied["outcome"], "manual");
    assert_eq!(denied["reasonCode"], "access-denied");
    assert_eq!(denied["terminal"], "rex");
    let explicit = invoke(
        "ok",
        "gone",
        &["handoff", "draft.md", "--pane", "rex:one/gone"],
    );
    assert_eq!(explicit["outcome"], "manual");
    assert_eq!(invoke("invalid", "", &handoff)["outcome"], "manual");
    assert!(!root.join("calls").exists());
    let splits = root.join("splits");
    for scenario in ["duplicate", "incomplete", "missing", "remote", "switched"] {
        let result = invoke(scenario, "unrelated", &handoff);
        assert_eq!(result["outcome"], "manual", "{scenario}: {result}");
        assert!(result.get("reasonCode").is_none());
    }
    assert!(!splits.exists());
    let report = invoke("ok", "", &["doctor"]);
    assert_eq!(
        report["terminals"]["rex"]["targetVerified"], true,
        "{report}"
    );
    let failed = invoke("split_failed", "gone", &handoff);
    assert_eq!(failed["outcome"], "manual");
    assert!(failed.get("reasonCode").is_none());
    assert!(
        failed["reason"]
            .as_str()
            .unwrap()
            .contains("Check the layout")
    );
    for block in ["gone", "unrelated"] {
        let result = invoke("ok", block, &handoff);
        assert_eq!(result["terminal"], "rex", "{result}");
    }
    assert_eq!(
        fs::read_to_string(splits).unwrap(),
        "one agent agent\n".repeat(3)
    );
    let exact = ["handoff", "draft.md", "--pane", "rex:other/unrelated"];
    assert_eq!(invoke("missing", "gone", &exact)["outcome"], "opened");
    assert!(
        fs::read_to_string(root.join("splits"))
            .unwrap()
            .ends_with("other unrelated unrelated\n")
    );
}

/// Until its first turn ends, a new Codex session is unknown to Rex. Only one
/// unreported pane can have started its turn after the session was created.
#[test]
fn a_new_codex_session_finds_its_pane_during_its_first_turn() {
    use std::os::unix::fs::PermissionsExt;
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    fs::write(root.join("draft.md"), "# Example").unwrap();
    let rex = root.join("rex");
    fs::write(
        &rex,
        r#"#!/bin/sh
set -eu
shift 2
case "$1 $2" in
  'whoami --json') echo '{"host_id":"local"}' ;;
  'block call') [ "$7" = size ] && echo '{"columns":180,"rows":60}' ;;
  'do -e')
    case "$5" in
      *'"verify"'*)
        case "$5" in *"\"pid\":$AGENT_PID"*) echo "{\"matches\":$VERIFIED}" ;; *) exit 1 ;; esac ;;
      *) printf '%s' "$REPLY_JSON" ;;
    esac ;;
  'block ls') echo '{"blocks":[{"window_id":"w","block_id":"agent","placement":"placed","host_id":"local"}]}' ;;
  'split -s')
    echo "$3 $5" >> splits
    echo '{"anchor_id":"agent","block_ids":["reader"]}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(rex, fs::Permissions::from_mode(0o755)).unwrap();
    let mut agent = Command::new("sleep").arg("60").spawn().unwrap();
    let pid = agent.id();
    let now = OffsetDateTime::now_utc();
    let at = |seconds: u64| now + Duration::from_secs(seconds);
    let id = |seconds: u64| {
        let hex = format!("{:012x}", at(seconds).unix_timestamp_nanos() / 1_000_000);
        format!("{}-{}-7cde-8012-3456789abcde", &hex[..8], &hex[8..])
    };
    let pane = |block: &str, state: &str, since: u64, cwd: &Path| {
        json!({"pid":pid, "session_id":"one", "window_id":"w", "block_id":block,
            "state":state, "since":at(since).format(&Rfc3339).unwrap(), "cwd":cwd})
    };
    let invoke = |panes: Value, thread: &str, session: &str, verified: bool| {
        let reply = json!({"status":"missing", "host_id":"local", "unreported":panes});
        let out = cli(env!("CARGO_BIN_EXE_readback"), &root)
            .env("PATH", &root)
            .env("REPLY_JSON", reply.to_string())
            .env("VERIFIED", verified.to_string())
            .env("AGENT_PID", pid.to_string())
            .env("CODEX_THREAD_ID", thread)
            .env("CODEX_SESSION_ID", session)
            .args(["handoff", "draft.md", "--pane", "rex", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        value(&out)
    };
    let elsewhere = Path::new("/elsewhere");
    let (launch, new) = (id(1), id(100));
    let mine = || pane("agent", "working", 110, &root);
    let rejected = [
        // Its turn was running before our session began, or it has none.
        invoke(
            json!([pane("agent", "working", 90, &root)]),
            &new,
            &new,
            true,
        ),
        invoke(json!([pane("agent", "idle", 110, &root)]), &new, &new, true),
        // A subagent, two equal candidates, and a pane that has since moved on.
        invoke(json!([mine()]), &new, &launch, true),
        invoke(json!([mine(), mine()]), &new, &new, true),
        invoke(json!([mine()]), &new, &new, false),
    ];
    let split_early = root.join("splits").exists();
    let found = [
        invoke(
            json!([pane("agent", "working", 5, elsewhere)]),
            &launch,
            &launch,
            true,
        ),
        invoke(json!([mine()]), &new, &new, true),
        invoke(
            json!([pane("other", "working", 120, elsewhere), mine()]),
            &new,
            &new,
            true,
        ),
    ];
    agent.kill().unwrap();
    agent.wait().unwrap();
    for (case, result) in rejected.iter().enumerate() {
        assert_eq!(result["outcome"], "manual", "{case}: {result}");
    }
    assert!(!split_early);
    // The registry only reuses a reader that is still in the window.
    for (case, result) in found.iter().enumerate() {
        assert_eq!(result["terminal"], "rex", "{case}: {result}");
    }
    assert_eq!(
        fs::read_to_string(root.join("splits")).unwrap(),
        "one agent\n".repeat(found.len())
    );
}

#[test]
fn setup_panes_replaces_the_set_of_terminals() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let setup = |args: &[&str]| {
        run(
            root,
            &[&["setup", "--yes", "--agent", "codex"], args].concat(),
        )
    };
    let enabled = || {
        let report = value(&run(root, &["doctor", "--json"]));
        let mut names: Vec<String> = report["terminals"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, terminal)| terminal["settings"]["enabled"] == true)
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        (report["handoff"]["viewer"].clone(), names.join(" "))
    };
    for (args, expected) in [
        (&["--panes", "tmux,rex"][..], "rex tmux"),
        (&["--panes", "zellij"], "zellij"),
        (&["--panes", "none"], ""),
    ] {
        let out = setup(args);
        assert!(out.status.success(), "{args:?} {out:?}");
        assert_eq!(enabled(), (json!("terminal"), expected.into()), "{args:?}");
    }
    for args in [
        &["--panes", "tmux", "--remove"][..],
        &["--panes", "tmux,none"],
        &["--panes", ""],
        &["--panes", "screen"],
    ] {
        assert_eq!(setup(args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn setup_json_reports_one_object_and_never_asks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let config = root.join(".config/readback/config.toml");
    let setup = |args: &[&str]| run(root, &[&["setup", "--json"], args].concat());
    let out = setup(&["--agent", "codex"]);
    assert_eq!(out.status.code(), Some(2));
    let failure: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(
        failure["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--dry-run")
    );

    let choices = ["--agent", "codex", "--agent", "other", "--panes", "tmux"];
    let preview = value(&setup(&[&choices[..], &["--dry-run"]].concat()));
    assert_eq!(preview["outcome"], "previewed");
    assert!(!config.exists());
    let applied = value(&setup(&[&choices[..], &["--yes"]].concat()));
    assert_eq!(applied["outcome"], "applied");
    assert_eq!(applied["changes"], preview["changes"]);
    assert_eq!(applied["viewer"], "terminal");
    assert_eq!(applied["panes"], json!(["tmux"]));
    let changes = applied["changes"].as_array().unwrap();
    assert!(changes.contains(&json!({"kind":"config","action":"create","path":config})));
    for kind in ["skill", "instructions"] {
        assert!(
            changes.iter().any(|change| change["kind"] == kind),
            "{applied}"
        );
    }
    assert!(
        applied["notes"][0]
            .as_str()
            .unwrap()
            .contains("--codex-rule")
    );
    assert!(
        applied["manualInstructions"]
            .as_str()
            .unwrap()
            .contains("readback handoff")
    );

    let removed = value(&setup(&["--remove", "--agent", "codex", "--yes"]));
    assert_eq!(removed["outcome"], "applied");
    assert_eq!(removed["changes"][0]["kind"], "instructions");
    assert_eq!(removed.get("viewer"), None);
}

#[test]
fn setup_adds_the_codex_rule_only_when_asked_and_removes_only_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rule = root.join(".codex/rules/readback.rules");
    let setup = |args: &[&str]| {
        let out = run(root, &[&["setup", "--agent", "codex"], args].concat());
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let hint = "Add --codex-rule";
    assert!(!setup(&["--yes", "--viewer", "desktop"]).contains(hint));
    assert!(setup(&["--yes", "--panes", "rex"]).contains(hint));
    assert!(!rule.exists());
    let preview = setup(&["--dry-run", "--codex-rule"]);
    assert!(preview.contains("prefix_rule(") && preview.contains("readback.rules"));
    assert!(!rule.exists());
    setup(&["--yes", "--codex-rule"]);
    let installed = fs::read_to_string(&rule).unwrap();
    assert!(
        installed
            .ends_with("prefix_rule(pattern=[\"readback\", \"handoff\"], decision=\"allow\")\n")
    );
    let again = setup(&["--yes"]);
    assert!(again.contains("(current)") && !again.contains(hint));
    setup(&["--yes", "--remove"]);
    assert!(!rule.exists());
    fs::write(&rule, "# mine\n").unwrap();
    assert!(setup(&["--yes", "--codex-rule"]).contains("(modified)"));
    setup(&["--yes", "--remove"]);
    assert_eq!(fs::read_to_string(&rule).unwrap(), "# mine\n");
    let other = run(
        root,
        &["setup", "--yes", "--agent", "claude", "--codex-rule"],
    );
    assert_eq!(other.status.code(), Some(2));
}

// Runs on a disposable Linux prefix. macOS uninstall interacts with the real Trash.
/// The shell installer writes the records and uninstall reads them, so run both.
#[test]
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn uninstall_removes_the_command_link_the_installer_made() {
    use readback_backend::profile::{InstallRecord, Product};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let version = env!("CARGO_PKG_VERSION");
    bundle(root, "release", "com.readback.app.test");
    let records = resources(root, "release");
    fs::write(records.join(InstallRecord::VERSION), format!("{version}\n")).unwrap();
    fs::create_dir(records.join("notices")).unwrap();
    let download = root.join(format!("releases/download/terminal-v{version}"));
    fs::create_dir_all(&download).unwrap();
    let arch = std::env::consts::ARCH;
    let asset = format!("readback-terminal-{version}-linux-{arch}.tar.gz");
    let packed = Command::new("tar")
        .arg("-czf")
        .arg(download.join(&asset))
        .arg("-C")
        .arg(root)
        .arg("release-prefix")
        .status()
        .unwrap();
    assert!(packed.success());
    let sums = Command::new("sha256sum")
        .arg(&asset)
        .current_dir(&download)
        .output()
        .unwrap();
    assert!(sums.status.success());
    fs::write(download.join("SHA256SUMS"), sums.stdout).unwrap();

    let prefix = root.join("installed");
    let links = root.join("links");
    let install = cli("/bin/sh", root)
        .env(
            "READBACK_RELEASES_URL",
            format!("file://{}", root.join("releases").display()),
        )
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh"))
        .args(["--no-setup", "--terminal-version", version])
        .arg("--prefix")
        .arg(&prefix)
        .arg("--bin-dir")
        .arg(&links)
        .output()
        .unwrap();
    assert!(install.status.success(), "{install:?}");
    let command = links.join("readback");
    assert_eq!(
        fs::read_link(&command).unwrap(),
        prefix.join(Product::Terminal.executable())
    );

    let out = cli(&command, root)
        .args(["uninstall", "--yes"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        fs::symlink_metadata(&command).is_err(),
        "left a dangling command link"
    );
    assert!(!prefix.join(Product::Terminal.executable()).exists());
    assert!(!prefix.join(Product::Terminal.resources()).exists());
}
#[test]
fn uninstall_keeps_modified_instructions_and_unrelated_skill_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bin = bundle(root, "Test", "com.readback.app.test");
    let agents = root.join(".codex/AGENTS.md");
    fs::create_dir(root.join(".codex")).unwrap();
    fs::write(&agents, "").unwrap();
    let setup = cli(&bin, root)
        .args([
            "setup",
            "--agent",
            "codex",
            "--agent",
            "claude",
            "--codex-rule",
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(setup.status.success(), "{setup:?}");
    let codex_rule = root.join(".codex/rules/readback.rules");
    assert!(codex_rule.exists());
    let rule = root.join(".claude/rules/readback.md");
    let edited = fs::read_to_string(&rule)
        .unwrap()
        .replace("Document review", "My instructions");
    fs::write(&rule, &edited).unwrap();
    let shared = root.join(".agents/skills/readback");
    fs::write(shared.join("mine"), "keep").unwrap();
    let custom = root.join(".claude/skills/readback/SKILL.md");
    fs::write(&custom, "---\nname: readback\n---\nCustom skill").unwrap();
    let uninstall = |mode: &[&str]| {
        cli(&bin, root)
            .args(["uninstall", "--data"])
            .args(mode)
            .output()
            .unwrap()
    };
    // Without a terminal to ask in, removal has to be requested outright.
    let refused = uninstall(&[]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--yes"));
    let preview = uninstall(&["--dry-run"]);
    assert!(preview.status.success(), "{preview:?}");
    let preview = String::from_utf8(preview.stdout).unwrap();
    assert!(
        preview.contains("Remove ") && preview.contains("Keep "),
        "{preview}"
    );
    assert!(preview.contains("Nothing was removed."), "{preview}");
    assert!(codex_rule.exists() && shared.join("SKILL.md").exists());
    let out = uninstall(&["--yes"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read_to_string(agents).unwrap(), "");
    assert!(!codex_rule.exists());
    assert_eq!(fs::read_to_string(rule).unwrap(), edited);
    assert!(!shared.join("SKILL.md").exists());
    assert!(custom.exists());
    assert!(shared.join("mine").exists());
    assert!(root.join(".config/readback-test/config.toml").exists());
}
/// util-linux's `script` supplies the terminal; macOS ships a different one.
#[cfg(target_os = "linux")]
#[test]
fn a_stopped_reader_gives_the_terminal_back() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("draft.md"), "# Draft\n\nText.").unwrap();
    for (signal, code) in [("HUP", 129), ("INT", 130), ("TERM", 143)] {
        let theme = if signal == "TERM" {
            "--theme system"
        } else {
            ""
        };
        let command = format!(
            "timeout --foreground --preserve-status -k 5 -s {signal} 1 '{}' read draft.md {theme}",
            env!("CARGO_BIN_EXE_readback")
        );
        let out = cli("script", dir.path())
            .env_remove("NO_COLOR")
            .env("READBACK_DATA_DIR", dir.path().join("data"))
            .env("SHELL", "/bin/sh")
            .args(["-qec", &command, "/dev/null"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{signal}: {out:?}");
        let screen = String::from_utf8_lossy(&out.stdout);
        let after = screen.split_once("\x1b[?1049h").unwrap().1;
        assert_eq!(after.contains("\x1b[?2031l"), signal == "TERM");
        for restored in ["\x1b[?1000l", "\x1b[?2004l", "\x1b[?1049l", "\x1b[?25h"] {
            assert!(after.contains(restored), "{signal}: {screen:?}");
        }
    }
}

#[test]
fn incompatible_desktop_gets_no_document() {
    for protocol in [Value::Null, json!(99)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("data")).unwrap();
        fs::write(root.join("draft.md"), "draft").unwrap();
        let listener = UnixListener::bind(root.join("data/readback.sock")).unwrap();
        let handler = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(request(&stream), json!({"operation":"status"}));
            writeln!(
                stream,
                "{}",
                json!({"result":{"app":"readback","pid":42,"protocol":protocol}})
            )
            .unwrap();
        });
        let out = run(root, &["review", "draft.md"]);
        handler.join().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("Incompatible"));
        assert!(run(root, &["check", "draft.md"]).status.success());
    }
}

#[test]
fn missing_desktop_never_redirects_an_explicit_request() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("draft.md"), "Draft").unwrap();
    let config = root.join(".config/readback");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("config.toml"), "[handoff]\nviewer='desktop'").unwrap();
    for command in ["open", "review", "handoff"] {
        let out = run(root, &[command, "draft.md", "--json"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["code"], "app");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("--viewer terminal")
        );
    }
    let out = run(
        root,
        &["handoff", "draft.md", "--viewer", "terminal", "--json"],
    );
    assert_eq!(value(&out)["outcome"], "manual");
}

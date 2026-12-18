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
use readback_backend::profile::{PACKAGED_CLI, PackageLayout, RESOURCES, SKILL_IN_RESOURCES};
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
        writeln!(status, "{}", json!({"result":{"app":"readback","pid":42}})).unwrap();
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
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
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
    .into_markdown();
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
                "thread": [{"handle": "@human", "content": "Q: why?", "question": true}],
            },
            {
                "line": 3, "column": 1, "kind": "suggestion",
                "suggestionKind": "substitution", "originalText": "rough",
                "replacementText": "specific", "suggestionAuthor": "@ai:codex",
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
/// A package named `name` in `root`: a `.app` on macOS, an install prefix elsewhere.
fn package(root: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        root.join(format!("{name}.app"))
    } else {
        root.join(format!("{name}-prefix"))
    }
}
/// Where a package keeps its resources.
fn resources(root: &Path, name: &str) -> PathBuf {
    package(root, name).join(RESOURCES)
}
/// The file that names a package's identifier.
fn identity(root: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        package(root, name).join("Contents/Info.plist")
    } else {
        package(root, name).join(PackageLayout::IDENTIFIER)
    }
}
/// A packaged copy of the CLI with `identifier`; returns the CLI.
fn bundle(root: &Path, name: &str, identifier: &str) -> PathBuf {
    let bin = package(root, name).join(PACKAGED_CLI);
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_readback"), &bin).unwrap();
    let skill = resources(root, name).join(SKILL_IN_RESOURCES);
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# Bundled test skill\n").unwrap();
    #[cfg(target_os = "macos")]
    {
        let mut dict = plist::Dictionary::new();
        dict.insert(
            "CFBundleIdentifier".into(),
            plist::Value::String(identifier.into()),
        );
        plist::Value::Dictionary(dict)
            .to_file_xml(identity(root, name))
            .unwrap();
    }
    #[cfg(not(target_os = "macos"))]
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
        "show <path> [--original]",
        "doctor [--json]",
        "skill install [<skills-dir>...]",
    ] {
        assert!(
            overview.lines().any(|line| line.trim() == form),
            "{overview}"
        );
    }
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
                json!({"result":{"app":"readback","pid":42}})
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
fn bundled_skill_install_refuses_nested_source_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bin = bundle(root, "Test", "com.readback.app.test");
    let source = resources(root, "Test").join(SKILL_IN_RESOURCES);
    let before = fs::read(source.join("SKILL.md")).unwrap();
    let nested = source.join("nested");
    let out = cli(bin, root)
        .args(["skill", "install", nested.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
    assert!(!source.join("nested").exists());
    assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), before);
    assert_eq!(fs::read_dir(source).unwrap().count(), 1);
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
    )
    .unwrap();
    let report = value(&run(root, &["doctor", "--json"]));
    assert_eq!(report["appRunning"], true);
}

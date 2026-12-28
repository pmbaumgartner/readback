//! Exercise the binary through a real tty with a simulated terminal at the other end.
use super::cli;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    pty::{OpenptFlags, ioctl_tiocgptpeer, openpt, unlockpt},
    termios::{Winsize, tcsetwinsize},
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    process::{Child, Command},
    time::{Duration, Instant},
};

struct Pane {
    child: Child,
    tty: File,
    home: tempfile::TempDir,
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Pane {
    fn open(config: &str, flags: &[&str], no_color: bool) -> Self {
        Self::start(config, flags, no_color, |root| {
            fs::write(
                root.join("draft.md"),
                "Hello.\n\nOpen [link](https://example.org) or [details](#details).\n",
            )
            .unwrap();
        })
    }

    fn start(
        config: &str,
        flags: &[&str],
        no_color: bool,
        setup: impl FnOnce(&std::path::Path),
    ) -> Self {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        setup(root);
        let settings = root.join(".config/readback");
        fs::create_dir_all(&settings).unwrap();
        fs::write(settings.join("config.toml"), config).unwrap();
        let mut command = cli(env!("CARGO_BIN_EXE_readback"), root);
        command
            .env("COLORTERM", "truecolor")
            .env("COLORFGBG", "15;0")
            .env("NO_COLOR", if no_color { "1" } else { "" })
            .args(["read", "draft.md"])
            .args(flags);
        Self::spawn(home, command)
    }

    fn spawn(home: tempfile::TempDir, mut command: Command) -> Self {
        let flags_tty = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let tty = openpt(flags_tty).unwrap();
        unlockpt(&tty).unwrap();
        let peer = ioctl_tiocgptpeer(&tty, flags_tty).unwrap();
        tcsetwinsize(
            &peer,
            Winsize {
                ws_row: 20,
                ws_col: 85,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        let child = command
            .stdin(peer.try_clone().unwrap())
            .stdout(peer)
            .spawn()
            .unwrap();
        Self {
            child,
            tty: File::from(tty),
            home,
        }
    }

    fn until(&mut self, sequence: &str) -> String {
        let mut captured = Vec::new();
        let end = Instant::now() + Duration::from_secs(4);
        let mut buf = [0; 4096];
        while !captured
            .windows(sequence.len())
            .any(|s| s == sequence.as_bytes())
        {
            let wait = Timespec::try_from(end.saturating_duration_since(Instant::now())).unwrap();
            let mut fds = [PollFd::new(&self.tty, PollFlags::IN)];
            assert_ne!(
                poll(&mut fds, Some(&wait)).unwrap(),
                0,
                "waiting for {sequence:?}"
            );
            let n = self.tty.read(&mut buf).unwrap();
            assert!(n > 0);
            captured.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&captured).into_owned()
    }

    fn send(&mut self, text: &str) {
        self.tty.write_all(text.as_bytes()).unwrap();
    }

    fn copy(&mut self) -> String {
        use base64::{Engine, engine::general_purpose::STANDARD};

        self.send("y");
        let output = self.until(FRAME);
        let (_, start) = output
            .split_once("\x1b]52;c;")
            .expect("OSC 52 clipboard write");
        let (payload, _) = start.split_once("\x1b\\").expect("OSC 52 terminator");
        String::from_utf8(STANDARD.decode(payload).unwrap()).unwrap()
    }
}

#[test]
fn setup_groups_questions_then_previews_all_files_before_confirmation() {
    for (term, no_color, styled) in [
        ("xterm-256color", "", true),
        ("xterm-256color", "1", false),
        ("dumb", "", false),
    ] {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".codex")).unwrap();
        std::os::unix::fs::symlink("/bin/true", home.path().join("rex")).unwrap();
        let mut command = cli(env!("CARGO_BIN_EXE_readback"), home.path());
        command
            .env("PATH", home.path())
            .env("TERM", term)
            .env("NO_COLOR", no_color)
            .arg("setup");
        let mut pane = Pane::spawn(home, command);
        // Accept the detected defaults, opt in to the rule, then decline all writes.
        pane.send("\n\n\n\n\ny\n\n");
        let output = pane.until("No files changed.");
        assert!(pane.child.wait().unwrap().success());
        assert!(!pane.home.path().join(".config").exists());
        assert!(!pane.home.path().join(".agents").exists());
        assert!(!pane.home.path().join(".codex/AGENTS.md").exists());
        assert!(!pane.home.path().join(".codex/rules").exists());
        if styled {
            assert!(output.contains("\x1b[1mAgents\x1b[0m"));
            assert!(output.contains("Set up Codex? \x1b[36m[Y/n]\x1b[0m "));
            assert!(output.contains("Apply these changes? \x1b[36m[y/N]\x1b[0m "));
        } else {
            assert!(!output.contains('\x1b'));
            assert!(output.contains("Set up Codex? [Y/n]"));
            assert!(output.contains("Apply these changes? [y/N]"));
        }
        let mut rest = output.as_str();
        for part in [
            "Agents",
            "Handoffs",
            "Open beside your agent in Rex?",
            "Codex permission",
            "outside the sandbox without asking",
            "Add the rule?",
            "Agent instructions",
            "Codex rule",
            "Review changes",
            "Viewer   Terminal",
            "Rex      Right pane (50%)",
            "Install  ",
            "SKILL.md",
            "config.toml",
            "AGENTS.md",
            "readback.rules",
            "Apply these changes?",
        ] {
            rest = rest
                .split_once(part)
                .unwrap_or_else(|| panic!("missing {part} in {rest}"))
                .1;
        }
    }
}

const SYSTEM: &str = "[terminal]\ntheme='system'";
const ATTRIBUTES: &str = "\x1b[?62;22c";
const FRAME: &str = "\x1b[?2026l";

#[test]
fn the_cli_reads_a_comment_saved_in_the_terminal_tour() {
    let mut pane = Pane::start("", &[], false, |root| {
        fs::write(root.join("draft.md"), readback_backend::tour::TEXT).unwrap();
    });
    pane.until(FRAME);
    pane.send("jcWhich birds did you hear?\rq");
    pane.until("\x1b[?1049l");
    assert!(pane.child.wait().unwrap().success());

    let feedback = super::run(pane.home.path(), &["feedback", "draft.md", "--json"]);
    assert!(feedback.status.success(), "{feedback:?}");
    let feedback = super::value(&feedback);
    assert_eq!(
        feedback["items"][0]["thread"][0]["content"],
        "Which birds did you hear?"
    );
}

#[test]
fn a_held_key_decides_one_suggestion() {
    let source = "{~~red~>blue~~}{>>@ai:test<<}\n\n{~~small~>big~~}{>>@ai:test<<}\n\n{~~wet~>dry~~}{>>@ai:test<<}\n";
    let mut pane = Pane::start("", &[], false, |root| {
        fs::write(root.join("draft.md"), source).unwrap();
    });
    pane.until(FRAME);
    pane.send(".");
    pane.until(FRAME);
    // Most terminals send a held key as separate presses, after a longer first wait.
    for wait in [500, 30, 30, 30, 30] {
        pane.send("a");
        std::thread::sleep(Duration::from_millis(wait));
    }
    pane.send("\x03");
    pane.until("\x1b[?1049l");
    assert!(pane.child.wait().unwrap().success());
    let saved = fs::read_to_string(pane.home.path().join("draft.md")).unwrap();
    assert_eq!(
        saved,
        source.replace("{~~red~>blue~~}{>>@ai:test<<}", "blue")
    );
}

#[test]
fn graphics_toggle_overrides_terminal_detection() {
    let mut pane = Pane::start("", &[], false, |root| {
        fs::write(root.join("draft.md"), "![Dawn](dawn.png)\n").unwrap();
        image::RgbImage::new(60, 20)
            .save(root.join("dawn.png"))
            .unwrap();
    });
    pane.until("\x1b[c");
    pane.send(&format!("\x1b_Gi=1;OK\x1b\\{ATTRIBUTES}"));
    assert!(pane.until(FRAME).contains("a=p,"));
    pane.send("v");
    pane.until(FRAME);
    pane.send("g");
    assert!(pane.until(FRAME).contains("a=d,d=i,"));
    pane.send("g");
    assert!(pane.until(FRAME).contains("a=p,"));
}

#[test]
fn early_input_survives_missing_split_and_late_device_replies() {
    for (before, after) in [
        ("", ""),
        ("\x1b[?62;", "22c"),
        ("", "\x1b_Gi=1;OK\x1b\\\x1b[?62;22c"),
    ] {
        let mut pane = Pane::open("", &[], false);
        pane.until("\x1b[c");
        pane.send(&format!("e雪\x1b[D!{before}"));
        pane.until(FRAME);
        pane.send(&format!("{after}\x13q"));
        pane.until("\x1b[?1049l");
        assert!(pane.child.wait().unwrap().success());
        let saved = fs::read_to_string(pane.home.path().join("draft.md")).unwrap();
        assert!(saved.starts_with("!雪Hello."), "{saved}");
    }
}

#[test]
fn an_arrow_can_span_the_startup_timeout() {
    let mut pane = Pane::open("", &["--theme", "light"], true);
    pane.until("\x1b[c");
    pane.send("\x1b[");
    pane.until(FRAME);
    // Complete Right after the probe times out, then edit the second block.
    pane.send("CeNow \x13q");
    pane.until("\x1b[?1049l");
    assert!(pane.child.wait().unwrap().success());
    let saved = fs::read_to_string(pane.home.path().join("draft.md")).unwrap();
    assert!(saved.starts_with("Hello.\n\nNow Open "), "{saved}");
}

#[test]
fn copying_links_sends_the_addresses_in_reading_order() {
    let mut pane = Pane::open("", &[], false);
    pane.until("\x1b[c");
    pane.send(ATTRIBUTES);
    pane.until(FRAME);
    pane.send("l");
    pane.until(FRAME);
    assert_eq!(pane.copy(), "https://example.org\n#details");
}

#[test]
fn copying_scrolled_feedback_sends_the_whole_message() {
    let body = format!("BEGIN_NOTE {}END_NOTE", "More detail. ".repeat(160));
    let mut pane = Pane::start("", &[], false, |root| {
        fs::write(
            root.join("draft.md"),
            format!("{{==Text.==}}{{>>{body}<<}}\n"),
        )
        .unwrap();
    });
    pane.until("\x1b[c");
    pane.send(ATTRIBUTES);
    pane.until(FRAME);
    pane.send("s");
    let top = pane.until(FRAME);
    assert!(top.contains("BEGIN_NOTE") && !top.contains("END_NOTE"));
    pane.send("G");
    assert!(pane.until(FRAME).contains("END_NOTE"));
    let copied = pane.copy();
    assert!(copied.contains(&body));
    let feedback = super::run(pane.home.path(), &["feedback", "draft.md"]);
    assert!(feedback.status.success());
    assert_eq!(
        copied,
        String::from_utf8(feedback.stdout).unwrap().trim_end()
    );
}

#[test]
fn colors_are_opt_in_and_respect_overrides() {
    for (config, flags, no_color) in [
        ("", &[][..], false),
        ("bad config", &[], false),
        (SYSTEM, &["--theme", "light"], false),
        (SYSTEM, &["--theme", "dark"], false),
        (SYSTEM, &["--theme", "system"], true),
    ] {
        let mut pane = Pane::open(config, flags, no_color);
        let requests = pane.until("\x1b[c");
        assert!(!requests.contains("\x1b]") && !requests.contains("2031"));
        pane.send(ATTRIBUTES);
        let screen = pane.until(FRAME);
        if flags.last() == Some(&"light") {
            assert!(screen.contains("48;2;251;250;246"));
        } else if !no_color {
            assert!(screen.contains("48;2;23;23;20"));
        }
        pane.send("q");
        assert!(!pane.until("\x1b[?1049l").contains("2031"));
    }
}

#[test]
fn live_palette_replies_do_not_type_into_a_draft() {
    let mut pane = Pane::open(SYSTEM, &[], false);
    let requests = pane.until("\x1b[c");
    assert_eq!(requests.matches("\x1b]4;").count(), 16);
    assert!(requests.contains("\x1b[?2031h"));
    pane.send("\x1b]10;rgb:ee/ee/ee\x07\x1b]11;rgb:1010/1a1a/3333\x1b\\\x1b]4;4;rgb:99/f1/d9\x07");
    pane.send(ATTRIBUTES);
    let page = pane.until(FRAME);
    assert!(page.contains("48;2;16;26;51") && page.contains("38;2;153;241;217"));
    pane.send("e");
    pane.until(FRAME);
    pane.send("j\x1b[?997;2n\x1b[?997;2n");
    assert_eq!(pane.until("\x1b]4;15;?").matches("\x1b]11;?").count(), 1);
    pane.send("\x1b]11;rgb:ff/f7/e6\x1b\\k");
    pane.until("48;2;255;247;230");
    pane.send("\x13q");
    assert!(pane.until("\x1b[?1049l").contains("\x1b[?2031l"));
    assert!(pane.child.wait().unwrap().success());
    let saved = fs::read_to_string(pane.home.path().join("draft.md")).unwrap();
    assert!(saved.starts_with("jkHello."), "{saved}");
}

#[test]
fn system_accepts_late_replies_until_a_manual_override() {
    let mut pane = Pane::open("", &["--theme", "system"], false);
    let first = pane.until(FRAME);
    assert!(first.contains("48;2;23;23;20"));
    pane.send("\x1b[?2031;1$y\x1b]11;rgb:10/1a/33\x07");
    pane.until("48;2;16;26;51");
    pane.send("\rt");
    pane.until("48;2;251;250;246");
    pane.send("\x1b[?997;1n\x1b]11;rgb:00/00/00\x07");
    std::thread::sleep(Duration::from_millis(80));
    pane.send("q");
    let rest = pane.until("\x1b[?1049l");
    assert!(!rest.contains("48;2;0;0;0") && !rest.contains("\x1b]11;?"));
    assert!(!rest.contains("\x1b[?2031l"), "mode was already enabled");
}

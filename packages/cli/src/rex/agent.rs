//! Detached tools can inherit the wrong REX_BLOCK. Ask Rex which foreground
//! agent reported our session, keeping resume commands inside Rex's Lua client.
use super::{Target, call, field};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const LOOKUP: &str = include_str!("agent.lua");

/// A launch creates its session just after the process starts, usually within two seconds.
const LAUNCH: Duration = Duration::from_secs(5);

pub(super) struct Session {
    program: &'static str,
    id: String,
    /// The Codex process we chose before it reported a session.
    unreported: Option<u64>,
}

impl Session {
    pub(super) fn is_codex(&self) -> bool {
        self.program == "codex"
    }
}

/// A nested agent can inherit another harness's session ID. Search for all
/// candidates together so two different matches remain ambiguous.
pub(super) fn sessions() -> Vec<Session> {
    [
        ("CODEX_THREAD_ID", "codex"),
        ("CLAUDE_CODE_SESSION_ID", "claude"),
        ("PI_SESSION_ID", "pi"),
    ]
    .into_iter()
    .filter_map(|(key, program)| {
        let id = env::var(key).ok()?;
        (uuid::Uuid::try_parse(&id).ok()?.to_string() == id).then_some(Session {
            program,
            id,
            unreported: None,
        })
    })
    .collect()
}

fn lookup(cli: &Path, sessions: &[Session], verify: Option<&Target>) -> Result<Value> {
    let mut args = Map::new();
    for session in sessions {
        args.insert(session.program.into(), json!(session.id));
        if session.program == "pi"
            && let Ok(file) = env::var("PI_SESSION_FILE")
            && Path::new(&file).is_absolute()
        {
            args.insert("pi_file".into(), Value::String(file));
        }
    }
    if let Some(target) = verify {
        let mut pane = json!({"session_id":target.session, "block_id":target.block});
        if let Some(pid) = sessions.iter().find_map(|s| s.unreported) {
            pane["pid"] = json!(pid);
        }
        args.insert("verify".into(), pane);
    }
    // An empty REX_BLOCK makes the script independent of the inherited pane.
    // Only the static script is code. Pass all user data as typed arguments.
    call(
        cli,
        "",
        &[
            "do",
            "-e",
            LOOKUP,
            "--args",
            &serde_json::to_string(&args)?,
            "--json",
        ],
    )
    .context("Cannot verify the agent session in Rex")
}

pub(super) fn verify(target: &Target, session: &Session) -> Result<()> {
    let reply = lookup(&target.cli, std::slice::from_ref(session), Some(target))?;
    ensure!(
        reply["matches"] == true,
        "The Rex pane changed agent sessions"
    );
    Ok(())
}

/// When Codex created this session. A subagent's thread has its own ID, and Codex
/// never reports it, so it cannot identify a pane.
fn created(session: &Session) -> Option<Duration> {
    if !session.is_codex() || env::var("CODEX_SESSION_ID").ok()? != session.id {
        return None;
    }
    let id = uuid::Uuid::try_parse(&session.id).ok()?;
    if id.get_version_num() != 7 {
        return None;
    }
    let (seconds, nanos) = id.get_timestamp()?.to_unix();
    Some(Duration::new(seconds, nanos))
}

/// Seconds from ps's `[[days-]hours:]minutes:seconds`.
fn elapsed(text: &str) -> Option<u64> {
    let (days, clock) = match text.trim().split_once('-') {
        Some((days, clock)) => (days.parse().ok()?, clock),
        None => (0, text.trim()),
    };
    let parts: Vec<u64> = clock
        .split(':')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    Some(days * 86_400 + parts.iter().fold(0, |total, n| total * 60 + n))
}

/// When a process started. ps drops the fraction of a second, so this can be up
/// to a second late.
fn started(pid: u64) -> Option<Duration> {
    let output = Command::new("/bin/ps")
        .args(["-o", "etime=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let age = elapsed(std::str::from_utf8(&output.stdout).ok()?)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    now.checked_sub(Duration::from_secs(age))
}

/// A pane where Codex has not reported a session.
#[derive(Deserialize)]
struct Pane {
    pid: u64,
    cwd: Option<PathBuf>,
    state: Option<String>,
    since: Option<String>,
}

impl Pane {
    /// Whether this process launched with the session, or `None` if the session
    /// cannot be the one it is working on.
    fn owns(&self, started: Duration, created: Duration) -> Option<bool> {
        if created + Duration::from_secs(1) < started {
            return None;
        }
        let launched = created <= started + LAUNCH;
        match (self.state.as_deref(), self.since.as_deref()) {
            // Our command is running, so our pane is in a turn. That turn started
            // after the session did.
            (Some("idle" | "done"), _) => None,
            (Some(_), Some(since)) => {
                let since = OffsetDateTime::parse(since, &Rfc3339).ok()?;
                let since = u64::try_from(since.unix_timestamp_nanos() / 1_000_000).ok()?;
                (Duration::from_millis(since) >= created).then_some(launched)
            }
            // Without a status, only a launch is evidence.
            _ => launched.then_some(true),
        }
    }
}

/// Codex's shared server runs our commands, so they have no link to its pane,
/// and Codex reports a new session to Rex only when its first turn ends. Until
/// then, find the one unreported Codex that can be running it.
fn unreported(cli: &Path, host: &str, reply: &Value, sessions: Vec<Session>) -> Result<Target> {
    const MISSING: &str = "No live Rex pane reported this agent session";
    let (mut session, created) = sessions
        .into_iter()
        .find_map(|s| created(&s).map(|at| (s, at)))
        .context(MISSING)?;
    let mut panes = Vec::new();
    for value in reply["unreported"].as_array().into_iter().flatten() {
        let pane = Pane::deserialize(value).context("Invalid Rex agent lookup result")?;
        if let Some(launched) = started(pane.pid).and_then(|at| pane.owns(at, created)) {
            panes.push((pane, launched, value));
        }
    }
    ensure!(!panes.is_empty(), MISSING);
    // Several new sessions can be in their first turn. Prefer a launch at that
    // moment, then a pane in our directory.
    let cwd = env::current_dir().ok();
    let here = |pane: &Pane| {
        let (Some(cwd), Some(root)) = (&cwd, &pane.cwd) else {
            return false;
        };
        cwd.starts_with(root)
    };
    if panes.len() > 1 && panes.iter().any(|(_, launched, _)| *launched) {
        panes.retain(|(_, launched, _)| *launched);
    }
    if panes.len() > 1 {
        panes.retain(|(pane, ..)| here(pane));
    }
    let [(pane, _, value)] = panes.as_slice() else {
        bail!("Several Rex panes could be running this new Codex session");
    };
    session.unreported = Some(pane.pid);
    target(cli, host, value, session)
}

fn target(cli: &Path, host: &str, pane: &Value, agent: Session) -> Result<Target> {
    Ok(Target {
        cli: cli.into(),
        session: field(pane, "session_id")?.into(),
        block: field(pane, "block_id")?.into(),
        window: field(pane, "window_id")?.into(),
        host: host.into(),
        agent: Some(agent),
        depth: None,
    })
}

pub(super) fn find(cli: &Path, host: &str, sessions: Vec<Session>) -> Result<Target> {
    let reply = lookup(cli, &sessions, None)?;
    let status = field(&reply, "status")?;
    match status {
        "ambiguous" => bail!("Multiple Rex panes are running this agent session"),
        "found" | "missing" => {}
        _ => bail!("Invalid Rex agent lookup result"),
    }
    ensure!(
        reply["host_id"] == host,
        "The Rex host changed during lookup"
    );
    if status == "missing" {
        return unreported(cli, host, &reply, sessions);
    }
    let agent = sessions
        .into_iter()
        .find(|s| reply["agent"] == s.program)
        .context("Unexpected Rex agent")?;
    target(cli, host, &reply, agent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_elapsed_time_ps_prints() {
        for (text, seconds) in [
            ("      00:07\n", 7),
            ("12:34", 754),
            ("01:00:01", 3601),
            ("2-03:04:05", 183_845),
        ] {
            assert_eq!(elapsed(text), Some(seconds), "{text}");
        }
        for text in ["", "7", "x:01", "1:2:3:4"] {
            assert_eq!(elapsed(text), None, "{text}");
        }
    }

    #[test]
    fn a_new_session_needs_a_turn_that_started_after_it() {
        let at = |seconds| Duration::from_secs(1_798_000_000 + seconds);
        let pane = |state: Option<&str>, since: Option<u64>| Pane {
            pid: 1,
            cwd: None,
            state: state.map(str::to_owned),
            since: since.map(|s| {
                let at = i64::try_from(at(s).as_secs()).unwrap();
                let offset = time::UtcOffset::from_hms(-5, 0, 0).unwrap();
                let at = OffsetDateTime::from_unix_timestamp(at).unwrap();
                at.to_offset(offset).format(&Rfc3339).unwrap()
            }),
        };
        let owns = |state, since, created| pane(state, since).owns(at(100), at(created));
        let working = Some("working");
        // A launch, including one held up by a prompt, and a later /new.
        assert_eq!(owns(working, Some(110), 102), Some(true));
        assert_eq!(owns(working, Some(140), 130), Some(false));
        assert_eq!(owns(working, Some(9_010), 9_000), Some(false));
        // ps can round the start up to a second past the session.
        assert_eq!(owns(working, Some(110), 99), Some(true));
        assert_eq!(owns(working, Some(110), 98), None);
        // This turn was already running when our session began.
        assert_eq!(owns(working, Some(110), 120), None);
        assert_eq!(owns(Some("idle"), Some(110), 102), None);
        assert_eq!(owns(Some("done"), Some(110), 102), None);
        assert_eq!(owns(None, None, 105), Some(true));
        assert_eq!(owns(None, None, 106), None);
        let mut broken = pane(working, Some(110));
        broken.since = Some("yesterday".into());
        assert_eq!(broken.owns(at(100), at(102)), None);
    }
}

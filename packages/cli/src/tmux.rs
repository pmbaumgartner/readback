//! tmux through its CLI. Pass the reader as separate arguments so tmux runs it
//! directly. A single command string would go through a shell.
use crate::{
    config::Split,
    failure::{Failure, Kind},
    paths,
    placement::{Layout, Shown, Size},
    target,
    terminal::{
        self, AccessDenied, Backend, Readers, jump,
        tmux::{Tmux, saved_id},
    },
};
use anyhow::{Context, Result, bail, ensure};
use readback_backend::profile::Profile;
use std::path::Path;

// The socket path comes last because it can contain spaces.
const FORMAT: &str = "#{pane_id} #{pane_pid} #{pane_dead} #{window_id} #{session_id} #{pane_width} #{pane_height} #{window_zoomed_flag} #{pid} #{socket_path}";

struct Pane {
    id: String,
    pid: u32,
    dead: bool,
    window: String,
    session: String,
    size: Option<Size>,
}

pub(crate) struct Target {
    tmux: Tmux,
    server: String,
    panes: Vec<Pane>,
    agent: usize,
    /// How far up the caller's ancestry the pane's process is. Explicit panes have none.
    pub depth: Option<usize>,
}

fn is_pane_id(id: &str) -> bool {
    id.strip_prefix('%')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Accept a pane as tmux prints it.
pub(crate) fn pane_id(id: &str) -> Result<String, String> {
    is_pane_id(id)
        .then(|| id.to_owned())
        .ok_or_else(|| "Give a tmux pane ID, for example tmux:%3".to_owned())
}

fn parse(line: &str) -> Option<(Pane, String)> {
    let mut fields = line.splitn(10, ' ');
    let pane = Pane {
        id: fields.next().filter(|id| is_pane_id(id))?.into(),
        pid: fields.next()?.parse().ok()?,
        dead: fields.next()? == "1",
        window: fields.next()?.into(),
        session: fields
            .next()?
            .strip_prefix('$')?
            .parse::<u32>()
            .ok()
            .map(|id| format!("${id}"))?,
        size: {
            let columns = fields.next()?.parse().ok()?;
            let rows = fields.next()?.parse().ok()?;
            (fields.next()? == "0").then_some(Size { columns, rows })
        },
    };
    let process: u32 = fields.next()?.parse().ok()?;
    let socket = fields.next().filter(|s| !s.is_empty())?;
    Some((pane, format!("{socket},{process}")))
}

impl Target {
    pub(crate) fn resolve(explicit: Option<&str>) -> Result<Self> {
        let tmux = Tmux::find()?;
        let out = tmux
            .command()
            .args(["list-panes", "-a", "-F", FORMAT])
            .output()
            .context("Cannot run tmux")?;
        if !out.status.success() {
            if terminal::denied(&out.stderr) {
                return Err(AccessDenied(Backend::Tmux).into());
            }
            bail!("Cannot reach a tmux server");
        }
        let mut server = String::new();
        let mut panes: Vec<Pane> = Vec::new();
        let inherited_session = std::env::var("TMUX")
            .ok()
            .and_then(|v| Some(format!("${}", v.rsplit_once(',')?.1)));
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let (pane, owner) = parse(line).context("Invalid reply from tmux")?;
            server = owner;
            // Grouped sessions and linked windows list the same pane again.
            if let Some(old) = panes.iter_mut().find(|p| p.id == pane.id) {
                if inherited_session.as_ref() == Some(&pane.session) {
                    *old = pane;
                }
            } else {
                panes.push(pane);
            }
        }
        // TMUX_PANE can be stale in a detached process. Trust the process tree.
        let (agent, depth) = if let Some(id) = explicit {
            let pane = panes.iter().position(|p| p.id == id && !p.dead);
            (
                pane.with_context(|| format!("No live tmux pane {id}"))?,
                None,
            )
        } else {
            let ancestors = terminal::ancestors()?;
            let (depth, pane) = panes
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.dead)
                .filter_map(|(i, p)| Some((ancestors.iter().position(|pid| *pid == p.pid)?, i)))
                .min_by_key(|(depth, _)| *depth)
                .context(
                    "Cannot verify the tmux pane. Specify --pane tmux:%ID to target a known pane",
                )?;
            (pane, Some(depth))
        };
        Ok(Self {
            agent,
            tmux,
            server,
            panes,
            depth,
        })
    }
}

pub(crate) fn present(
    explicit: Option<&str>,
    prefs: &Split,
    profile: &Profile,
    exe: &Path,
    document: &target::Target,
) -> Result<Shown> {
    let readers = Readers::lock(profile, Backend::Tmux.key())?;
    let target = Target::resolve(explicit)?;
    let path = document.snapshot.path.as_path();
    let agent = &target.panes[target.agent];
    for (recent, origin) in readers.for_file(path) {
        let Some(pane) = target.panes.iter().find(|p| {
            // With remain-on-exit, a pane outlives its reader.
            (p.window == agent.window
                || (origin == Some(&agent.window) && p.session == agent.session))
                && !p.dead
                && saved_id(&target.server, &p.id) == recent
        }) else {
            continue;
        };
        if !jump::listening(&readers.directory, &pane.pid) {
            return Err(Failure::new(
                Kind::App,
                "Cannot confirm the tmux reader. Check the pane before retrying.",
            )
            .into());
        }
        jump::send(
            &readers.directory,
            &pane.pid,
            recent,
            path,
            document.slug.as_deref().unwrap_or_default(),
        )?;
        return Ok(Shown::Reused(pane.id.clone()));
    }
    let argument = crate::reader::launch_argument(document)?;
    let other = readers.others(path).find_map(|(saved, origin)| {
        target.panes.iter().find(|p| {
            (p.window == agent.window
                || (p.session == agent.session && prefs.linked_tab(origin, &agent.window)))
                && !p.dead
                && saved_id(&target.server, &p.id) == saved
                && jump::listening(&readers.directory, &p.pid)
        })
    });
    let layout = Layout::choose(Backend::Tmux, prefs, agent, other, |p| p.size);
    // tmux expands title formats. Escape #(...) in user-supplied file names.
    let title = format!("{} · Readback", crate::reader::short_path(path)).replace('#', "##");
    let mut split = target.tmux.command();
    match layout {
        Layout::Tab => {
            split.args([
                "new-window",
                "-t",
                &format!("{}:", agent.session),
                "-n",
                &title,
            ]);
        }
        Layout::Pane {
            anchor,
            side,
            ratio,
        } => {
            split.args(["split-window", "-t", &anchor.id, "-l", &format!("{ratio}%")]);
            split.args(match side {
                "above" => &["-v", "-b"][..],
                "below" => &["-v"],
                "left" => &["-h", "-b"],
                _ => &["-h"],
            });
        }
    }
    if !prefs.focus {
        split.arg("-d");
    }
    split.args(["-e", "READBACK_TERMINAL=tmux"]);
    if profile.isolated {
        let data = paths::absolute(&profile.data_dir)?;
        let data = data.to_str().context("Invalid profile path")?;
        split.args(["-e", &format!("READBACK_DATA_DIR={data}")]);
    }
    let out = split
        .args(["-P", "-F", "#{pane_id}", "--"])
        .arg(exe)
        .arg("read")
        .arg(&argument)
        .output()
        .context("Cannot run tmux")?;
    if !out.status.success() {
        bail!(
            "tmux could not open a reader: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let created = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    ensure!(
        is_pane_id(&created) && !target.panes.iter().any(|p| p.id == created),
        "Unexpected tmux reader. Check the layout before retrying"
    );
    // A missing title cannot undo a confirmed launch.
    let _ = target
        .tmux
        .command()
        .args(["select-pane", "-t", &created, "-T", &title])
        .output();
    readers.remember(
        saved_id(&target.server, &created),
        path,
        layout.origin(&agent.window),
    )?;
    Ok(layout.created(created))
}

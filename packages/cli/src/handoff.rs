use crate::{
    config::{Config, Viewer},
    desktop::DesktopApp,
    failure::{Failure, usage},
    installation,
    output::emit,
    panes::{self, Choice},
    paths::{Doc, quote},
    placement::Shown,
    terminal::AccessDenied,
    tmux, zellij,
};
use anyhow::Result;
use serde_json::json;

#[derive(clap::Args)]
pub(super) struct Args {
    #[command(flatten)]
    doc: Doc,
    /// Override your configured viewer for this handoff.
    #[arg(long, value_enum, value_name = "desktop|terminal")]
    viewer: Option<Viewer>,
    /// Open beside your pane in this terminal: tmux, zellij, herdr, cmux or rex.
    ///
    /// Add an ID for an exact pane, even from a background session. Use tmux:%3,
    /// zellij:4, zellij:SESSION/4, herdr:w1:p2, cmux:WORKSPACE/SURFACE or
    /// rex:SESSION/BLOCK.
    #[arg(
        long,
        value_name = "terminal[:pane-id]",
        value_parser = pane,
        conflicts_with = "manual"
    )]
    pane: Option<Pane>,
    /// Give the reviewer a terminal command without opening a pane in any terminal.
    #[arg(long = "no-pane", aliases = ["no-rex", "no-cmux", "no-tmux", "no-zellij", "no-herdr"])]
    manual: bool,
    #[command(flatten)]
    earlier: Earlier,
}

/// How Rex and cmux panes were chosen before `--pane` took them. These still work, but
/// help leaves them out.
#[derive(clap::Args)]
struct Earlier {
    #[arg(
        long,
        hide = true,
        requires = "rex_session",
        value_name = "block-id",
        conflicts_with_all = ["manual", "pane", "cmux", "cmux_surface"]
    )]
    rex_block: Option<String>,
    #[arg(long, hide = true, requires = "rex_block", value_name = "session-id")]
    rex_session: Option<String>,
    #[arg(long, hide = true, conflicts_with_all = ["manual", "pane", "cmux", "cmux_surface"])]
    rex: bool,
    #[arg(long, hide = true, conflicts_with_all = ["manual", "pane"])]
    cmux: bool,
    #[arg(
        long,
        hide = true,
        requires = "cmux_workspace",
        value_name = "surface-id",
        conflicts_with_all = ["manual", "pane"]
    )]
    cmux_surface: Option<String>,
    #[arg(
        long,
        hide = true,
        requires = "cmux_surface",
        value_name = "workspace-id"
    )]
    cmux_workspace: Option<String>,
}

/// A terminal, and an exact pane unless the caller means its own.
#[derive(Clone)]
enum Pane {
    Tmux(Option<String>),
    Zellij(Option<(Option<String>, u32)>),
    Herdr(Option<String>),
    /// The workspace and its surface.
    Cmux(Option<(String, String)>),
    /// The session and its block.
    Rex(Option<(String, String)>),
}

/// The two IDs in `CONTAINER/PANE`. Rex IDs contain colons, so only a slash separates them.
fn pair(id: &str, example: &str) -> Result<(String, String), String> {
    id.split_once('/')
        .filter(|(container, pane)| {
            !container.is_empty() && !pane.is_empty() && !pane.contains('/')
        })
        .map(|(container, pane)| (container.to_owned(), pane.to_owned()))
        .ok_or_else(|| format!("Give both IDs, as {example}"))
}

fn pane(value: &str) -> Result<Pane, String> {
    let (terminal, id) = match value.split_once(':') {
        Some((terminal, id)) => (terminal, Some(id)),
        None => (value, None),
    };
    match terminal {
        "tmux" => Ok(Pane::Tmux(id.map(tmux::pane_id).transpose()?)),
        "zellij" => {
            let exact = id.map(|id| {
                // A colon worked here before the other terminals needed a slash.
                let (session, id) = match id.rsplit_once(['/', ':']) {
                    Some((session, id)) => (Some(session.to_owned()), id),
                    None => (None, id),
                };
                zellij::pane_id(id)
                    .filter(|_| session.as_deref() != Some(""))
                    .map(|id| (session, id))
                    .ok_or("Give a Zellij pane ID, for example zellij:4")
            });
            Ok(Pane::Zellij(exact.transpose()?))
        }
        "herdr" if id == Some("") => Err("Give a Herdr pane ID, for example herdr:w1:p2".into()),
        "herdr" => Ok(Pane::Herdr(id.map(str::to_owned))),
        "cmux" => {
            let exact = id.map(|id| pair(id, "cmux:WORKSPACE/SURFACE"));
            Ok(Pane::Cmux(exact.transpose()?))
        }
        "rex" => {
            let exact = id.map(|id| pair(id, "rex:SESSION/BLOCK"));
            Ok(Pane::Rex(exact.transpose()?))
        }
        _ => Err("Use tmux, zellij, herdr, cmux or rex, with a pane ID if you need one".into()),
    }
}

impl Args {
    /// The terminal the caller asked for, overriding the configuration.
    fn choice(&self) -> Option<Choice<'_>> {
        fn ids(pair: Option<&(String, String)>) -> Option<(&str, &str)> {
            pair.map(|(container, pane)| (container.as_str(), pane.as_str()))
        }
        if let Some(pane) = &self.pane {
            return Some(match pane {
                Pane::Tmux(id) => Choice::Tmux(id.as_deref()),
                Pane::Zellij(id) => {
                    Choice::Zellij(id.as_ref().map(|(session, id)| (session.as_deref(), *id)))
                }
                Pane::Herdr(id) => Choice::Herdr(id.as_deref()),
                Pane::Cmux(id) => Choice::Cmux(ids(id.as_ref())),
                Pane::Rex(id) => Choice::Rex(ids(id.as_ref())),
            });
        }
        let old = &self.earlier;
        let rex = old.rex_session.as_deref().zip(old.rex_block.as_deref());
        if old.rex || rex.is_some() {
            return Some(Choice::Rex(rex));
        }
        let surface = old.cmux_surface.as_deref();
        let cmux = old.cmux_workspace.as_deref().zip(surface);
        (old.cmux || cmux.is_some()).then_some(Choice::Cmux(cmux))
    }
}

pub(super) fn run(args: Args, json: bool) -> Result<i32> {
    let document = crate::target::Target::resolve(&args.doc.path, "handoff")?;
    let path = document.snapshot.path.as_path();
    let (exe, package) = installation::locate()?;
    let profile = installation::user_profile(package.as_ref())?;
    let config = Config::load(&profile)?;
    let requested = args.choice();
    let viewer = if requested.is_some() || args.manual {
        if args.viewer == Some(Viewer::Desktop) {
            return Err(usage("Pane options require the terminal viewer").into());
        }
        Viewer::Terminal
    } else {
        args.viewer.unwrap_or(config.handoff.viewer)
    };
    match viewer {
        Viewer::Desktop => {
            if document.slug.is_some() {
                return Err(usage("Heading anchors require --viewer terminal.").into());
            }
            let delivered = DesktopApp::new(package.as_ref())?.open(path)?;
            if json {
                emit(
                    // Desktop keeps an undelivered document until a window is ready.
                    json!({
                        "path": path,
                        "viewer": "desktop",
                        "outcome": if delivered { "opened" } else { "queued" },
                        "delivered": delivered,
                    }),
                );
            } else if delivered {
                println!("Opened in Readback Desktop: {}", path.display());
            } else {
                println!(
                    "Sent to Readback Desktop for the next available window: {}",
                    path.display()
                );
            }
        }
        Viewer::Terminal => {
            // Select one backend before calling it. An uncertain split must
            // never trigger a second attempt in a different terminal.
            let choice = if args.manual {
                None
            } else {
                requested.or_else(|| panes::innermost(&config.terminal).map(Choice::from))
            };
            let pane = choice.map(|choice| {
                let shown = choice.present(&config.terminal, &profile, &exe, &document);
                (choice.backend(), shown)
            });
            let (reason, backend, denied) = match pane {
                Some((backend, Ok(shown))) => {
                    // A reused reader stays wherever it was opened.
                    let (id, placement) = match shown {
                        Shown::Tab(id) => (id, Some("tab")),
                        Shown::Pane(id) => (id, Some("pane")),
                        Shown::Reused(id) => (id, None),
                    };
                    let reused = placement.is_none();
                    let name = backend.name();
                    if json {
                        let mut result = json!({
                            "path": path,
                            "viewer": "terminal",
                            "outcome": if reused { "reused" } else { "opened" },
                            "terminal": backend.key(),
                            "id": id,
                        });
                        if let Some(placement) = placement {
                            result["placement"] = json!(placement);
                        }
                        emit(result);
                    } else if placement == Some("tab") {
                        let heading = document
                            .slug
                            .as_ref()
                            .map(|s| format!("#{s}"))
                            .unwrap_or_default();
                        println!(
                            "Opened {}{heading} in a new {name} tab (pane {id}).",
                            path.display()
                        );
                    } else if let Some(slug) = &document.slug {
                        let action = if reused { "Jumped to" } else { "Opening" };
                        println!(
                            "{action} #{slug} in {name} pane {id} for {}",
                            path.display()
                        );
                    } else {
                        let action = if reused { "Already open in" } else { "Created" };
                        println!("{action} {name} pane {id} for {}", path.display());
                    }
                    return Ok(0);
                }
                // A busy reader or missing heading is a definite answer.
                // A manual fallback would encourage a second reader.
                Some((_, Err(error))) if error.is::<Failure>() => return Err(error),
                Some((backend, Err(error))) => {
                    let denied = error.is::<AccessDenied>();
                    (format!("{error:#}"), Some(backend), denied)
                }
                None => ("Terminal splitting is disabled.".to_owned(), None, false),
            };
            let command = format!(
                "{} read {}",
                quote(&exe),
                quote(&crate::reader::launch_argument(&document)?)
            );
            if json {
                let mut result = json!({"path":path,"viewer":"terminal","outcome":"manual","reason":reason,"command":command});
                if let Some(backend) = backend {
                    result["terminal"] = json!(backend.key());
                }
                if denied {
                    result["reasonCode"] = json!("access-denied");
                }
                emit(result);
            } else {
                println!("{reason} Run in an interactive terminal:\n{command}");
            }
        }
    }
    Ok(0)
}

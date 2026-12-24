//! Interactive onboarding and its non-interactive equivalent.
use crate::{
    agents::{self, Agent, CodexRule, Edit},
    config::{self, Config, Viewer},
    confirm::{Confirmation, ask},
    failure::usage,
    installation,
    output::emit,
    panes, skill,
    terminal::Backend,
};
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use std::{fmt::Display, path::Path};

#[derive(clap::Args)]
pub(super) struct Args {
    /// Select a personal agent. Other installs just the shared skill and prints guidance.
    #[arg(long, value_enum, value_name = "codex|claude|other")]
    agent: Vec<Agent>,
    /// Preferred viewer for handoffs.
    #[arg(
        long,
        value_enum,
        value_name = "desktop|terminal",
        conflicts_with = "remove"
    )]
    viewer: Option<Viewer>,
    /// Open terminal handoffs beside your agent in these terminals and no others.
    ///
    /// Separate names with commas: tmux, zellij, herdr, cmux or rex. Use none to print a
    /// command instead.
    #[arg(
        long,
        value_name = "terminal,...|none",
        value_parser = parse_panes,
        conflicts_with_all = ["Enable", "Disable", "remove"]
    )]
    panes: Option<Panes>,
    #[command(flatten)]
    enable: Enable,
    #[command(flatten)]
    disable: Disable,
    /// Let Codex run `readback handoff` outside its sandbox without asking, so it can open panes.
    #[arg(long, conflicts_with = "remove")]
    codex_rule: bool,
    #[command(flatten)]
    confirmation: Confirmation,
    /// Remove the selected managed instructions. Keep the skills and preferences.
    #[arg(long)]
    remove: bool,
}

/// The terminals that open panes.
#[derive(Clone)]
struct Panes(Vec<Backend>);

fn parse_panes(value: &str) -> Result<Panes, String> {
    if value == "none" {
        return Ok(Panes(Vec::new()));
    }
    value
        .split(',')
        .map(|name| Backend::from_key(name.trim()))
        .collect::<Option<_>>()
        .map(Panes)
        .ok_or_else(|| "Use tmux, zellij, herdr, cmux or rex, separated by commas, or none".into())
}

/// How each terminal was turned on or off before `--panes` took them. These still work, and
/// leave the other terminals as they were, but help leaves them out.
#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each terminal has its own flag on the command line"
)]
struct Enable {
    /// Open terminal handoffs beside your agent inside Rex.
    #[arg(long, hide = true, conflicts_with_all = ["no_rex", "remove"])]
    rex: bool,
    /// Open terminal handoffs beside your agent inside cmux.
    #[arg(long, hide = true, conflicts_with_all = ["no_cmux", "remove"])]
    cmux: bool,
    /// Open terminal handoffs beside your agent inside tmux.
    #[arg(long, hide = true, conflicts_with_all = ["no_tmux", "remove"])]
    tmux: bool,
    /// Open terminal handoffs beside your agent inside Zellij.
    #[arg(long, hide = true, conflicts_with_all = ["no_zellij", "remove"])]
    zellij: bool,
    /// Open terminal handoffs beside your agent inside Herdr.
    #[arg(long, hide = true, conflicts_with_all = ["no_herdr", "remove"])]
    herdr: bool,
}

#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each terminal has its own flag on the command line"
)]
struct Disable {
    /// Disable automatic Rex splits.
    #[arg(long, hide = true, conflicts_with = "remove")]
    no_rex: bool,
    /// Disable automatic cmux splits.
    #[arg(long, hide = true, conflicts_with = "remove")]
    no_cmux: bool,
    /// Disable automatic tmux splits.
    #[arg(long, hide = true, conflicts_with = "remove")]
    no_tmux: bool,
    /// Disable automatic Zellij splits.
    #[arg(long, hide = true, conflicts_with = "remove")]
    no_zellij: bool,
    /// Disable automatic Herdr splits.
    #[arg(long, hide = true, conflicts_with = "remove")]
    no_herdr: bool,
}

impl Args {
    /// Whether the flags turn this terminal's splits on or off.
    fn splits(&self, backend: Backend) -> Option<bool> {
        if let Some(Panes(terminals)) = &self.panes {
            return Some(terminals.contains(&backend));
        }
        let (on, off) = match backend {
            Backend::Tmux => (self.enable.tmux, self.disable.no_tmux),
            Backend::Zellij => (self.enable.zellij, self.disable.no_zellij),
            Backend::Herdr => (self.enable.herdr, self.disable.no_herdr),
            Backend::Cmux => (self.enable.cmux, self.disable.no_cmux),
            Backend::Rex => (self.enable.rex, self.disable.no_rex),
        };
        (on || off).then_some(on)
    }
}

/// What setup did or would do: lines for a person, or one JSON object for a script.
struct Report {
    json: bool,
    fields: Map<String, Value>,
    changes: Vec<Value>,
    notes: Vec<String>,
}

impl Report {
    fn say(&self, line: impl Display) {
        if !self.json {
            println!("{line}");
        }
    }

    /// Something the user should know about, but that setup doesn't change.
    fn note(&mut self, line: impl Display) {
        self.say(&line);
        self.notes.push(line.to_string());
    }

    fn change(&mut self, kind: &str, action: &str, path: &Path) {
        self.changes
            .push(json!({"kind": kind, "action": action, "path": path}));
    }

    /// A file left alone, and why.
    fn keep(&mut self, kind: &str, path: &Path, status: &str) {
        self.say(format_args!("Keep {} ({status})", path.display()));
        self.changes
            .push(json!({"kind": kind, "action": "keep", "path": path, "status": status}));
    }

    fn finish(mut self, outcome: &str) {
        if self.json {
            self.fields.insert("outcome".into(), json!(outcome));
            self.fields.insert("changes".into(), json!(self.changes));
            self.fields.insert("notes".into(), json!(self.notes));
            emit(self.fields.into());
        }
    }
}

fn select(args: &Args, interactive: bool) -> Result<Vec<Agent>> {
    let mut selected = Vec::new();
    for agent in [Agent::Codex, Agent::Claude, Agent::Other] {
        let include = if !args.agent.is_empty() {
            args.agent.contains(&agent)
        } else if args.remove {
            agent != Agent::Other
        } else if interactive {
            ask(&format!("Set up {}?", agent.name()), agent.detected())?
        } else {
            agent.detected()
        };
        if include {
            selected.push(agent);
        }
    }
    if selected.is_empty() && !interactive {
        selected.push(Agent::Other);
    }
    Ok(selected)
}

/// The new configuration, and whether handoffs open panes with it.
fn preferences(args: &Args, interactive: bool, report: &mut Report) -> Result<(Edit, bool)> {
    let path = config::path(&installation::current_profile()?)?;
    let old = agents::read(&path)?;
    let text = old.as_deref().unwrap_or_default();
    let config = Config::parse(text).with_context(|| config::unusable(&path))?;
    let flags = Backend::ALL.map(|b| args.splits(b));
    let split = flags.contains(&Some(true));
    let viewer = match args.viewer {
        Some(Viewer::Desktop) if split => {
            return Err(usage("Pane splitting needs the terminal viewer").into());
        }
        Some(v) => v,
        None if split => Viewer::Terminal,
        None if interactive => {
            if ask(
                "Open handoffs in the terminal? (Choose no for Readback Desktop.)",
                config.handoff.viewer == Viewer::Terminal,
            )? {
                Viewer::Terminal
            } else {
                Viewer::Desktop
            }
        }
        None => config.handoff.viewer,
    };
    let mut prefs = config.terminal;
    let prompt = interactive && viewer == Viewer::Terminal && flags.iter().all(Option::is_none);
    for (backend, flag) in Backend::ALL.into_iter().zip(flags) {
        let pane = prefs.split_mut(backend);
        if let Some(enabled) = flag {
            pane.enabled = enabled;
        } else if prompt && panes::binary(backend).is_some() {
            pane.enabled = ask(
                &format!("{} detected. Open beside your agent?", backend.name()),
                old.is_none() || pane.enabled,
            )?;
        }
    }
    report.say(format_args!("Preferred viewer: {}", viewer.name()));
    let enabled: Vec<Backend> = Backend::ALL
        .into_iter()
        .filter(|b| viewer == Viewer::Terminal && prefs.split(*b).enabled)
        .collect();
    let keys: Vec<_> = enabled.iter().map(|b| b.key()).collect();
    report.fields.insert("viewer".into(), json!(viewer.name()));
    report.fields.insert("panes".into(), json!(keys));
    if viewer == Viewer::Terminal {
        if enabled.is_empty() {
            report.say("Print a command to run in your terminal.");
        }
        for &backend in &enabled {
            let pane = prefs.split(backend);
            // Zellij chooses the size of a new pane.
            let size = if backend == Backend::Zellij {
                String::new()
            } else {
                format!(" ({}%)", pane.ratio)
            };
            report.say(format_args!(
                "{} opens {}{size} when there is room. Additional documents use {}.",
                backend.name(),
                pane.split,
                match pane.additional {
                    config::Additional::Tab => "new tabs",
                    config::Additional::Stack => "a vertical stack when it fits",
                }
            ));
        }
    }
    let new = Some(config::update(text, viewer, &prefs)?);
    Ok((Edit { path, old, new }, !enabled.is_empty()))
}

/// Codex's sandbox blocks terminal sockets. An exception widens what Codex can
/// do without asking, so add it only on an explicit yes.
fn codex_rule(
    args: &Args,
    interactive: bool,
    panes: bool,
    report: &mut Report,
) -> Result<Option<Edit>> {
    let rule = CodexRule::find()?;
    let Some(edit) = rule.plan(args.remove) else {
        if rule.status != "missing" {
            report.keep("codex-rule", &rule.path, rule.status);
        }
        return Ok(None);
    };
    if args.remove || args.codex_rule {
        return Ok(Some(edit));
    }
    if !panes {
        return Ok(None);
    }
    if interactive {
        println!(
            "Codex's sandbox blocks the connection that opens a pane. A Codex rule can let\n`readback handoff` run outside the sandbox without asking. Other commands stay sandboxed."
        );
        return Ok(ask("Add the rule?", false)?.then_some(edit));
    }
    report.note(
        "Codex's sandbox can block panes. Add --codex-rule to let `readback handoff` run outside it.",
    );
    Ok(None)
}

pub(super) fn run(args: Args, json: bool) -> Result<i32> {
    let confirmation = &args.confirmation;
    if json && !confirmation.dry_run && !confirmation.yes {
        return Err(usage(
            "setup --json can't ask questions. Use --dry-run to preview or --yes to apply.",
        )
        .into());
    }
    let interactive = confirmation.interactive("setup")?;
    let mut report = Report {
        json,
        fields: Map::new(),
        changes: Vec::new(),
        notes: Vec::new(),
    };
    let selected = select(&args, interactive)?;
    if selected.is_empty() {
        report.say("No agents selected. Nothing changed.");
        return Ok(0);
    }
    let mut edits = Vec::new();
    let mut snippet = selected.contains(&Agent::Other);
    let codex = selected.contains(&Agent::Codex);
    if args.codex_rule && !codex {
        return Err(usage("--codex-rule needs Codex. Add --agent codex").into());
    }
    let mut panes = false;
    let skills = if args.remove {
        None
    } else {
        let (edit, enabled) = preferences(&args, interactive, &mut report)?;
        edits.push(("config", edit));
        panes = enabled;
        let roots = selected
            .iter()
            .map(|a| a.skills())
            .collect::<Result<Vec<_>>>()?;
        let plan = skill::plan(&roots)?;
        plan.check()?;
        for (path, outcome) in &plan.targets {
            let (label, action) = match outcome {
                skill::Installed::Copied => ("Install or update", "install"),
                skill::Installed::Same(_) => ("Shared", "shared"),
                skill::Installed::Link(_) => ("Keep linked", "linked"),
            };
            let path = path.join("SKILL.md");
            report.say(format_args!("{label} skill: {}", path.display()));
            report.change("skill", action, &path);
        }
        Some(plan)
    };
    for agent in selected.into_iter().filter(|a| *a != Agent::Other) {
        let instruction = agent.instruction()?;
        if instruction.shadowed {
            report.note("Codex uses AGENTS.override.md. The override will be left alone.");
            snippet = true;
        }
        if let Some(edit) = instruction.plan(args.remove) {
            edits.push(("instructions", edit));
        } else {
            report.keep("instructions", &instruction.path, instruction.status);
            snippet |= instruction.status != "current";
        }
    }
    if !args.remove && (snippet || edits.len() > 1) {
        report.say(format_args!(
            "Agent instructions:\n\n{}\n",
            agents::GUIDANCE
        ));
        if snippet {
            report.say("Copy the instructions above for agents you manage manually.");
            report
                .fields
                .insert("manualInstructions".into(), json!(agents::GUIDANCE));
        }
    }
    if codex && let Some(edit) = codex_rule(&args, interactive, panes, &mut report)? {
        if !args.remove {
            report.say(format_args!("Codex rule:\n\n{}", agents::CODEX_RULE));
        }
        edits.push(("codex-rule", edit));
    }
    for (kind, edit) in &edits {
        let (label, action) = if edit.old == edit.new {
            ("Keep", "keep")
        } else if edit.new.is_none() {
            ("Remove", "remove")
        } else if args.remove {
            ("Remove Readback instructions from", "update")
        } else if edit.old.is_some() {
            ("Update", "update")
        } else {
            ("Create", "create")
        };
        report.say(format_args!("{label} {}", edit.path.display()));
        report.change(kind, action, &edit.path);
    }
    if args.confirmation.dry_run || (interactive && !ask("Apply these changes?", false)?) {
        report.say("No files changed.");
        report.finish("previewed");
        return Ok(0);
    }
    for (_, edit) in &edits {
        edit.check()?;
    }
    if let Some(plan) = skills {
        plan.check()?;
        plan.apply()?;
    }
    for (_, edit) in &edits {
        edit.apply()?;
    }
    report.say("Done. Restart your agents to reload their instructions.");
    report.finish("applied");
    Ok(0)
}

//! Interactive onboarding and its non-interactive equivalent.
use crate::{
    agents::{self, Agent, CodexRule, Edit},
    config::{self, Config, Viewer},
    confirm::{Confirmation, Prompt},
    failure::usage,
    installation,
    output::emit,
    panes, reader, skill,
    terminal::Backend,
};
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use std::{fmt::Display, path::Path};
use unicode_width::UnicodeWidthStr;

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
        conflicts_with = "remove"
    )]
    panes: Option<Panes>,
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

fn columns() -> usize {
    crossterm::terminal::size()
        .ok()
        .map(|(cols, _)| usize::from(cols))
        .filter(|&cols| cols > 0)
        .unwrap_or(80)
}

/// Wrap prose under its label. Leave paths and snippets for copying intact.
fn paragraph(prefix: &str, text: &str) {
    let indent = prefix.width();
    let width = columns().saturating_sub(indent).max(1);
    print!("{prefix}");
    for (i, line) in reader::wrap(text, width).into_iter().enumerate() {
        if i > 0 {
            print!("{:indent$}", "");
        }
        println!("{}", &text[line]);
    }
}

/// What setup did or would do: lines for a person, or one JSON object for a script.
#[derive(Default)]
struct Report {
    json: bool,
    prompt: Option<Prompt>,
    // In a terminal, save the summary for the final question.
    settings: Vec<(&'static str, String)>,
    files: Vec<(&'static str, String)>,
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

    fn file(&mut self, label: &'static str, detail: impl Display) {
        if self.prompt.is_some() {
            self.files.push((label, detail.to_string()));
        } else {
            self.say(format_args!("{label} {detail}"));
        }
    }

    fn change(&mut self, kind: &str, action: &str, path: &Path) {
        self.changes
            .push(json!({"kind": kind, "action": action, "path": path}));
    }

    fn skill(&mut self, target: &Path, outcome: &skill::Installed) {
        let path = target.join("SKILL.md");
        let (label, action) = match outcome {
            skill::Installed::Copied if self.prompt.is_none() => ("Install or update", "install"),
            skill::Installed::Copied if skill::current(target) => ("Keep", "keep"),
            skill::Installed::Copied if path.exists() => ("Update", "update"),
            skill::Installed::Copied => ("Install", "install"),
            skill::Installed::Same(_) => ("Shared", "shared"),
            skill::Installed::Link(_) => ("Keep linked", "linked"),
        };
        if self.prompt.is_some() {
            self.file(label, path.display());
        } else {
            self.say(format_args!("{label} skill: {}", path.display()));
        }
        self.change("skill", action, &path);
    }

    /// A file left alone, and why.
    fn keep(&mut self, kind: &str, path: &Path, status: &str) {
        self.file("Keep", format_args!("{} ({status})", path.display()));
        self.changes
            .push(json!({"kind": kind, "action": "keep", "path": path, "status": status}));
    }

    fn handoffs(&mut self, viewer: Viewer, prefs: &config::Terminal, enabled: &[Backend]) {
        if self.prompt.is_some() {
            self.settings.push((
                "Viewer",
                match viewer {
                    Viewer::Terminal => "Terminal",
                    Viewer::Desktop => "Desktop",
                }
                .into(),
            ));
        } else {
            self.say(format_args!("Preferred viewer: {}", viewer.name()));
        }
        let keys: Vec<_> = enabled.iter().map(|b| b.key()).collect();
        self.fields.insert("viewer".into(), json!(viewer.name()));
        self.fields.insert("panes".into(), json!(keys));
        if viewer == Viewer::Terminal {
            if enabled.is_empty() {
                const MANUAL: &str = "Print a command to run in your terminal.";
                if self.prompt.is_some() {
                    self.settings.push(("Handoff", MANUAL.into()));
                } else {
                    self.say(MANUAL);
                }
            }
            for &backend in enabled {
                let pane = prefs.split(backend);
                // Zellij chooses the size of a new pane.
                let size = if backend == Backend::Zellij {
                    String::new()
                } else {
                    format!(" ({}%)", pane.ratio)
                };
                if self.prompt.is_some() {
                    let position = match pane.split.as_str() {
                        "left" => "Left",
                        "above" => "Top",
                        "below" => "Bottom",
                        _ => "Right",
                    };
                    let more = match pane.additional {
                        config::Additional::Tab => "More documents open in new tabs.",
                        config::Additional::Stack => {
                            "More documents stack vertically when space allows."
                        }
                    };
                    self.settings.push((
                        backend.name(),
                        format!("{position} pane{size} if it fits. {more}"),
                    ));
                } else {
                    self.say(format_args!(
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
        }
    }

    fn instructions(&mut self, manual: bool) {
        if let Some(prompt) = self.prompt {
            prompt.heading("Agent instructions");
            if manual {
                println!("{}\n", agents::GUIDANCE);
            } else {
                paragraph("", agents::GUIDANCE);
            }
        } else {
            self.say(format_args!(
                "Agent instructions:\n\n{}\n",
                agents::GUIDANCE
            ));
        }
        if manual {
            self.say("Copy the instructions above for agents you manage manually.");
            self.fields
                .insert("manualInstructions".into(), json!(agents::GUIDANCE));
        }
    }

    fn confirm(&self) -> Result<bool> {
        let Some(prompt) = self.prompt else {
            return Ok(true);
        };
        prompt.heading("Review changes");
        for (label, value) in &self.settings {
            paragraph(&format!("  {label:<7}  "), value);
        }
        if !self.settings.is_empty() && !self.files.is_empty() {
            println!();
        }
        let width = columns();
        let stacked = self
            .files
            .iter()
            .any(|(label, path)| 4 + label.len().max(7) + path.width() > width);
        for (label, path) in &self.files {
            if stacked {
                let indent = if path.width() + 4 <= width {
                    "    "
                } else {
                    ""
                };
                println!("  {label}\n{indent}{path}");
            } else {
                println!("  {label:<7}  {path}");
            }
        }
        prompt.ask("\nApply these changes?", false)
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

fn select(args: &Args, prompt: Option<Prompt>) -> Result<Vec<Agent>> {
    let mut selected = Vec::new();
    if let Some(prompt) = prompt
        && args.agent.is_empty()
        && !args.remove
    {
        prompt.heading("Agents");
    }
    for agent in [Agent::Codex, Agent::Claude, Agent::Other] {
        let include = if !args.agent.is_empty() {
            args.agent.contains(&agent)
        } else if args.remove {
            agent != Agent::Other
        } else if let Some(prompt) = prompt {
            let question = match agent {
                Agent::Other => "  Other agents (shared skill only)?".to_owned(),
                _ => format!("  Set up {}?", agent.name()),
            };
            prompt.ask(&question, agent.detected())?
        } else {
            agent.detected()
        };
        if include {
            selected.push(agent);
        }
    }
    if selected.is_empty() && prompt.is_none() {
        selected.push(Agent::Other);
    }
    Ok(selected)
}

/// The new configuration, and whether handoffs open panes with it.
fn preferences(args: &Args, report: &mut Report) -> Result<(Edit, bool)> {
    let path = config::path(&installation::current_profile()?)?;
    let old = agents::read(&path)?;
    let text = old.as_deref().unwrap_or_default();
    let config = Config::parse(text).with_context(|| config::unusable(&path))?;
    let chosen = args.panes.as_ref().map(|Panes(terminals)| terminals);
    let split = chosen.is_some_and(|terminals| !terminals.is_empty());
    let mut heading = Some("Handoffs");
    let mut ask = |prompt: Prompt, question: &str, default| {
        if let Some(title) = heading.take() {
            prompt.heading(title);
        }
        prompt.ask(question, default)
    };
    let viewer = match args.viewer {
        Some(Viewer::Desktop) if split => {
            return Err(usage("Pane splitting needs the terminal viewer").into());
        }
        Some(v) => v,
        None if split => Viewer::Terminal,
        None if let Some(prompt) = report.prompt => {
            if ask(
                prompt,
                "  Use the terminal (n for Desktop)?",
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
    for backend in Backend::ALL {
        let pane = prefs.split_mut(backend);
        if let Some(terminals) = chosen {
            pane.enabled = terminals.contains(&backend);
        } else if let Some(prompt) = report.prompt
            && viewer == Viewer::Terminal
            && panes::binary(backend).is_some()
        {
            pane.enabled = ask(
                prompt,
                &format!("  Open beside your agent in {}?", backend.name()),
                old.is_none() || pane.enabled,
            )?;
        }
    }
    let enabled: Vec<Backend> = Backend::ALL
        .into_iter()
        .filter(|b| viewer == Viewer::Terminal && prefs.split(*b).enabled)
        .collect();
    report.handoffs(viewer, &prefs, &enabled);
    let new = Some(config::update(text, viewer, &prefs)?);
    Ok((Edit { path, old, new }, !enabled.is_empty()))
}

/// Codex's sandbox blocks terminal sockets. An exception widens what Codex can
/// do without asking, so add it only on an explicit yes.
fn codex_rule(args: &Args, panes: bool, report: &mut Report) -> Result<Option<Edit>> {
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
    if let Some(prompt) = report.prompt {
        prompt.heading("Codex permission");
        paragraph(
            "  ",
            "Codex's sandbox blocks the connection that opens a pane.\nThis rule lets `readback handoff` run outside the sandbox without asking.\nOther commands stay sandboxed.",
        );
        return Ok(prompt.ask("  Add the rule?", false)?.then_some(edit));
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
        prompt: interactive.then(Prompt::terminal),
        ..Report::default()
    };
    let selected = select(&args, report.prompt)?;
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
        let (edit, enabled) = preferences(&args, &mut report)?;
        edits.push(("config", edit));
        panes = enabled;
        let roots = selected
            .iter()
            .map(|a| a.skills())
            .collect::<Result<Vec<_>>>()?;
        let plan = skill::plan(&roots)?;
        plan.check()?;
        for (path, outcome) in &plan.targets {
            report.skill(path, outcome);
        }
        Some(plan)
    };
    for agent in selected.iter().copied().filter(|&a| a != Agent::Other) {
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
    let instructions = !args.remove && (snippet || edits.len() > 1);
    // Keep scripted output in its original order. In a terminal, ask all questions first.
    if instructions && !interactive {
        report.instructions(snippet);
    }
    let rule = if codex {
        codex_rule(&args, panes, &mut report)?
    } else {
        None
    };
    if instructions && interactive {
        report.instructions(snippet);
    }
    if let Some(edit) = rule {
        if !args.remove {
            if let Some(prompt) = report.prompt {
                prompt.heading("Codex rule");
                print!("{}", agents::CODEX_RULE);
            } else {
                report.say(format_args!("Codex rule:\n\n{}", agents::CODEX_RULE));
            }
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
        report.file(label, edit.path.display());
        report.change(kind, action, &edit.path);
    }
    if args.confirmation.dry_run || !report.confirm()? {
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
    if interactive && !args.remove {
        let who = match selected.as_slice() {
            [Agent::Other] => "your agent",
            [agent] => agent.name(),
            _ => "your agents",
        };
        println!("Done. Restart {who} to load the skill.");
    } else {
        report.say("Done. Restart your agents to reload their instructions.");
    }
    report.finish("applied");
    Ok(0)
}

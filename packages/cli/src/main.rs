mod agents;
mod cmux;
mod config;
mod confirm;
mod desktop;
mod failure;
mod handoff;
mod herdr;
mod installation;
mod output;
mod panes;
mod paths;
mod placement;
mod reader;
mod rex;
mod setup;
mod skill;
mod target;
mod terminal;
mod tmux;
mod uninstall;
mod zellij;
use anyhow::{Context, Result};
use clap::{
    Arg, ArgAction, CommandFactory, FromArgMatches, Parser, Subcommand,
    builder::UnknownArgumentValueParser, error::ErrorKind,
};
use desktop::DesktopApp;
use failure::{Kind, usage};
use installation::{current_profile, locate};
use output::emit;
use paths::{Doc, whole_document};
use readback_backend::{files, reviews::ReviewOutcome};
use readback_core::*;
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The exit code of `check`, `feedback` and a sent `review` when the document has
/// error-level diagnostics, so a caller can tell them from a failed command.
const MARKUP_ERRORS: i32 = 3;

/// Readback's command line. Help lists each command's forms as `usage` writes them.
#[derive(Parser)]
#[command(name = "readback", version, disable_help_subcommand = true)]
struct Cli {
    /// Print JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}
#[derive(Subcommand)]
enum Cmd {
    /// Read, edit and review a Markdown file in this terminal. No desktop app is needed.
    ///
    /// Append a heading ID to start there, as in 'plan.md#open-questions'.
    /// Backspace returns to your previous passage.
    ///
    /// Scroll with Up/Down or move between blocks with Left/Right. Press Enter
    /// for actions. Press t in that menu to switch themes. Press e to edit a
    /// paragraph or c to comment. Enter or Ctrl+S saves, Alt+Enter starts a new
    /// line and Esc cancels. Press ? for keys or q to quit. Comments,
    /// replies and decisions save to the file as you review. Opening or
    /// closing a document never sends feedback or approves it.
    Read {
        #[command(flatten)]
        doc: Doc,
        /// Override the terminal theme for this session. System follows the terminal's colors.
        #[arg(long, value_enum, value_name = "light|dark|system")]
        theme: Option<config::ThemeChoice>,
    },
    /// Prints the Proposed result (default) or Original Markdown exactly, without adding a newline.
    Show {
        /// A Markdown (.md) file.
        #[arg(value_name = "path")]
        path: PathBuf,
        /// Print the Original Markdown, before suggestions.
        #[arg(long)]
        original: bool,
    },
    /// Opens one Markdown file in Readback Desktop, launching the installed app if needed.
    ///
    /// Reports whether a window received it; an undelivered document opens when a window is ready.
    Open(Doc),
    /// Present a document for review using your configured viewer, without waiting.
    ///
    /// Defaults to the terminal. For terminal handoffs, give the reviewer the printed
    /// command if no reader can be opened in tmux, Zellij, Herdr, Rex or cmux.
    /// Small panes and additional documents use tabs by default.
    /// A handoff never signals approval.
    /// Use 'plan.md#open-questions' with --viewer terminal to jump to a heading
    /// in a new or existing reader. An active edit stays put.
    Handoff(handoff::Args),
    /// Choose a viewer and set up personal agent instructions and the review skill.
    ///
    /// Review the files before confirming. Repeat --agent to select multiple agents.
    /// Without a terminal, use --dry-run to preview or --yes to apply.
    Setup(setup::Args),
    /// Opens one Markdown file in Readback Desktop and waits for the review.
    ///
    /// Launches the installed app if needed and waits with no time limit until the reviewer
    /// sends the review, approves the document or closes it.
    /// Sent: prints what feedback prints for the file then, and exits as feedback does (3 on
    /// markup errors).
    /// Approved: says the reviewer approved the document, and how many of the agent's questions
    /// went unanswered, and exits 0. Approval is offered only when nothing waits on the agent
    /// and no suggestion is undecided.
    /// Closed: prints no review items and exits 0; saved feedback is not a sent review.
    /// While waiting, nothing goes to stdout and one line goes to stderr.
    Review(Doc),
    /// Reads pending feedback (the items waiting on the agent) from disk without launching the app.
    ///
    /// Error-level diagnostics exit 3.
    Feedback(Doc),
    /// Validates one Markdown file's review markup. Error-level diagnostics exit 3.
    Check(Doc),
    /// Diagnoses the local Readback setup.
    ///
    /// Shows the active configuration, viewer, terminal targets, personal
    /// instructions and whether the installed skill matches this version.
    /// Exits 1 if the configuration can't be loaded, after printing the report.
    Doctor {},
    /// Writes a fresh copy of the Readback tour and prints its path.
    ///
    /// Open the copy in a terminal with `readback read <path>`.
    Tour {},
    /// Remove the terminal command and its managed agent integration.
    ///
    /// Lists what it will remove and asks first. Without a terminal, use --dry-run to
    /// preview or --yes to apply. Keeps Desktop, configuration and data by default.
    /// For native packages use apt or dnf.
    Uninstall(uninstall::Args),
    /// Prints or installs the agent skill.
    #[command(disable_help_subcommand = true)]
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Prints the overview, the CriticMarkup review protocol, or one command's usage.
    Help {
        /// `criticmarkup` or a command, such as `handoff` or `skill install`.
        #[arg(value_name = "topic")]
        topic: Vec<String>,
    },
}
#[derive(Subcommand)]
enum SkillAction {
    /// Prints the directory of the packaged skill.
    Path,
    /// Copies the skill to <skills-dir>/readback.
    ///
    /// With no directory it uses ~/.agents/skills (Codex, Pi and other agents that read it)
    /// and ~/.claude/skills when ~/.claude exists.
    /// Installing again updates the skill and keeps unrelated files. A readback symlink is
    /// left alone.
    /// An unusable destination is a path error (exit 2); a failed copy is an I/O error (exit 1).
    Install {
        /// Agent skills directories.
        #[arg(value_name = "skills-dir")]
        roots: Vec<PathBuf>,
    },
}

/// `command` with each of its forms, named `name`, as its usage; and those forms, as
/// `show <path> [--original]`.
fn with_forms(mut command: clap::Command, name: &str) -> (clap::Command, Vec<String>) {
    let mut forms = Vec::new();
    let subcommands: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .collect();
    for sub in subcommands {
        command = command.mut_subcommand(&sub, |sub_command| {
            let (sub_command, sub_forms) = with_forms(sub_command, &format!("{name} {sub}"));
            forms.extend(sub_forms);
            sub_command
        });
    }
    if forms.is_empty() {
        let arguments = || command.get_arguments();
        let positionals = arguments().filter(|a| a.is_positional()).map(|a| {
            let value = a.get_value_names().map_or("", |names| names[0].as_str());
            if a.is_required_set() {
                format!("<{value}>")
            } else if matches!(a.get_action(), clap::ArgAction::Append) {
                format!("[<{value}>...]")
            } else {
                format!("[{value}]")
            }
        });
        // The global --json and the help flag reach every command; only `supports_json`
        // says where --json works. Hidden flags are earlier spellings.
        let flags = arguments()
            .filter(|a| !a.is_global_set() && !a.is_hide_set() && a.get_id() != "help")
            .filter_map(|a| {
                let long = a.get_long()?;
                Some(match a.get_value_names().and_then(|names| names.first()) {
                    Some(value) if a.get_action().takes_values() => format!("[--{long} <{value}>]"),
                    _ => format!("[--{long}]"),
                })
            })
            .chain(supports_json(name).then(|| "[--json]".to_owned()));
        let parts: Vec<String> = [name.to_owned()]
            .into_iter()
            .chain(positionals)
            .chain(flags)
            .collect();
        forms.push(parts.join(" "));
    }
    let usage: Vec<String> = forms
        .iter()
        .map(|form| format!("readback {form}"))
        .collect();
    let json = supports_json(name);
    let command = command.mut_args(|a| {
        if a.get_id() == "json" {
            a.hide(!json)
        } else {
            a
        }
    });
    (command.override_usage(usage.join("\n       ")), forms)
}
/// Whether the command named `name`, as `skill install`, prints JSON with --json.
fn supports_json(name: &str) -> bool {
    matches!(
        name,
        "open" | "handoff" | "setup" | "review" | "feedback" | "check" | "doctor" | "tour"
    )
}
/// `handoff` and `setup` name terminals differently, and earlier releases had a flag for each
/// one. Without these, clap answers with the closest spelling, such as `--tmux` for `--cmux`.
fn tip(flag: &'static str, suggestion: &'static str) -> Arg {
    Arg::new(flag)
        .long(flag)
        .hide(true)
        .action(ArgAction::SetTrue)
        .value_parser(UnknownArgumentValueParser::suggest_arg(suggestion))
}
/// The parser, with the overview listing every command's forms.
fn cli() -> clap::Command {
    let terminals = ["tmux", "zellij", "herdr", "cmux", "rex"];
    let disabled = ["no-tmux", "no-zellij", "no-herdr", "no-cmux", "no-rex"];
    let mut cli = Cli::command();
    // Editing in place keeps the overview's order, which mut_subcommand doesn't.
    for command in cli.get_subcommands_mut() {
        let (tips, disable) = match command.get_name() {
            "handoff" => (
                vec![
                    tip("tmux", "--pane tmux"),
                    tip("zellij", "--pane zellij"),
                    tip("herdr", "--pane herdr"),
                    tip("cmux", "--pane cmux"),
                    tip("rex", "--pane rex"),
                    tip("panes", "--pane"),
                ],
                "--no-pane",
            ),
            "setup" => {
                let mut tips = vec![tip("pane", "--panes"), tip("no-pane", "--panes none")];
                tips.extend(terminals.map(|flag| tip(flag, "--panes")));
                (tips, "--panes")
            }
            _ => continue,
        };
        *command = std::mem::take(command)
            .args(tips)
            .args(disabled.map(|flag| tip(flag, disable)));
    }
    cli.build();
    let mut list = String::new();
    let names: Vec<String> = cli
        .get_subcommands()
        .map(|command| command.get_name().to_owned())
        .collect();
    for name in names {
        cli = cli.mut_subcommand(&name, |command| {
            let (command, forms) = with_forms(command, &name);
            list.extend(forms.iter().map(|form| format!("  {form}\n")));
            command
        });
    }
    cli.override_usage("readback [flags] <command> [args]")
        .help_template(format!(
            "Read, edit and review Markdown in your terminal.\nTry readback read draft.md. The optional Desktop app adds open and review.\n\nUsage:\n  {{usage}}\n\nCommands:\n{list}\nFlags: -h, --help, --version, --json{{after-help}}"
        ))
        .after_help(format!(
            "With --json, failures print {{\"error\":{{\"code\",\"message\"}}}} to stderr.\nUsage and path errors exit 2; config, app, io, encoding and internal errors exit 1;\nerror-level diagnostics (markup errors) exit 3 from check, feedback and a sent review.\nDocuments must be UTF-8.\n\nApp socket: readback.sock in READBACK_DATA_DIR, or {DATA_HOME}"
        ))
}
/// Where the app keeps its data and socket, as help names it.
const DATA_HOME: &str = if cfg!(target_os = "macos") {
    "~/Library/Application Support/<app identifier>"
} else {
    "$XDG_DATA_HOME/readback (by default ~/.local/share/readback)"
};

/// A document named by its real target, which must be Markdown, as every document command
/// names it.
fn read_target(path: &Path, command: &str) -> Result<(PathBuf, String)> {
    let target = resolve_target(path, command)?;
    let source = files::read_text(&target)?;
    Ok((target, source))
}
fn resolve_target(path: &Path, command: &str) -> Result<PathBuf> {
    Ok(whole_document(path, command)?.as_path().to_owned())
}
/// Print diagnostics grouped by severity, as `check` reports them.
fn print_diagnostics(diagnostics: &[Diagnostic]) {
    for (label, severity) in [("Errors", Severity::Error), ("Warnings", Severity::Warning)] {
        let group: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.severity == severity)
            .collect();
        if !group.is_empty() {
            println!("\n{label}:");
            for d in group {
                println!("  {}:{}  {}", d.line, d.column, d.message);
            }
        }
    }
}
/// A review item as `feedback --json` prints it. The CLI spells out every field of its JSON,
/// items, diagnostics and summary alike, so a change to core's types cannot change it by
/// accident.
fn item_json(item: &ReviewItem) -> serde_json::Value {
    let thread: Vec<_> = item
        .thread
        .iter()
        .map(|comment| {
            let mut value = json!({"content": comment.content, "question": comment.question});
            if let Some(author) = &comment.handle {
                value["author"] = json!(author);
            }
            value
        })
        .collect();
    let mut value = json!({
        "line": item.line,
        "column": item.column,
        "question": item.is_question(),
        "thread": thread,
    });
    match &item.markup {
        Markup::Comment { anchor_text } => {
            value["kind"] = json!("comment");
            if let Some(text) = anchor_text {
                value["anchorText"] = json!(text);
            }
        }
        Markup::Suggestion {
            change,
            suggestion_author,
        } => {
            value["kind"] = json!("suggestion");
            match change {
                SuggestionKind::Addition { text } => {
                    value["suggestionKind"] = json!("addition");
                    value["text"] = json!(text);
                }
                SuggestionKind::Deletion { text } => {
                    value["suggestionKind"] = json!("deletion");
                    value["text"] = json!(text);
                }
                SuggestionKind::Substitution {
                    original_text,
                    replacement_text,
                } => {
                    value["suggestionKind"] = json!("substitution");
                    value["originalText"] = json!(original_text);
                    value["replacementText"] = json!(replacement_text);
                }
            }
            if let Some(author) = suggestion_author {
                value["author"] = json!(author);
            }
        }
    }
    if let Some(anchor) = &item.block_anchor {
        value["blockAnchor"] = json!({
            "kind": anchor.kind.to_string(),
            "startLine": anchor.start_line,
            "endLine": anchor.end_line,
            "excerpt": anchor.excerpt,
        });
    }
    value
}
/// A diagnostic as `--json` prints it: where it is by line and character column, not bytes.
fn diagnostic_json(diagnostic: &Diagnostic) -> serde_json::Value {
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let code = match diagnostic.code {
        DiagnosticCode::UnclosedComment => "unclosed-comment",
        DiagnosticCode::UnclosedHighlight => "unclosed-highlight",
        DiagnosticCode::UnclosedAddition => "unclosed-addition",
        DiagnosticCode::UnclosedDeletion => "unclosed-deletion",
        DiagnosticCode::UnclosedSubstitution => "unclosed-substitution",
        DiagnosticCode::NestedReview => "nested-review",
        DiagnosticCode::UnsafeTableRowThread => "unsafe-table-row-thread",
        DiagnosticCode::UnparsedMarkdown => "unparsed-markdown",
    };
    json!({
        "severity": severity,
        "code": code,
        "message": diagnostic.message,
        "line": diagnostic.line,
        "column": diagnostic.column,
    })
}
/// The document's diagnostics and review counts, as `check` and `feedback` print them in JSON.
fn report_json(path: &Path, document: &ReviewDocument) -> serde_json::Value {
    let summary = document.summary();
    json!({
        "path": path,
        "diagnostics": document.diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>(),
        "summary": {
            "commentThreads": summary.comment_threads,
            "suggestions": summary.suggestions,
            "waitingOnAgent": summary.waiting_on_agent,
            "waitingOnReviewer": summary.waiting_on_reviewer,
        },
    })
}
/// Print the document's pending feedback, with a review's outcome in JSON; the exit code.
fn feedback(path: &Path, source: &str, json_output: bool, sent: bool) -> i32 {
    let document = review_document(source);
    if json_output {
        let items: Vec<_> = document
            .items
            .iter()
            .filter(|i| i.waits_on == WaitsOn::Agent)
            .map(item_json)
            .collect();
        let mut value = report_json(path, &document);
        value["items"] = json!(items);
        if sent {
            value["outcome"] = json!("sent");
        }
        emit(value);
    } else {
        // The message names any diagnostics itself, as the app's feedback message does.
        println!("{}", feedback_message(&document, path));
    }
    if document.has_errors() {
        MARKUP_ERRORS
    } else {
        0
    }
}
/// What clap refused and its tip, without the usage and layout it prints for a terminal.
fn refusal(error: &clap::Error) -> String {
    let text = error.to_string();
    let parts: Vec<String> = text
        .split("\n\n")
        .take_while(|part| !part.starts_with("Usage:") && !part.starts_with("For more information"))
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let message = parts.join(". ");
    message
        .strip_prefix("error: ")
        .unwrap_or(&message)
        .to_owned()
}
/// Parse the command line and run its command.
fn run(json_output: &mut bool) -> Result<i32> {
    let mut json_supported = false;
    let args: Vec<_> = env::args_os().collect();
    let parsed = cli().try_get_matches_from(&args).and_then(|matches| {
        *json_output = matches.get_flag("json");
        json_supported = matches.subcommand_name().is_some_and(supports_json);
        Cli::from_arg_matches(&matches)
    });
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) if error.kind() == ErrorKind::DisplayVersion => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        Err(error) if !error.use_stderr() => {
            print!("{error}");
            return Ok(0);
        }
        Err(error) => {
            // Clap refused the arguments, so `--json` is read from them as written.
            *json_output = args
                .iter()
                .skip(1)
                .take_while(|arg| *arg != "--")
                .any(|arg| arg == "--json");
            let message = if *json_output {
                refusal(&error)
            } else {
                error.to_string().trim_end().to_owned()
            };
            return Err(usage(message).into());
        }
    };
    if cli.json && !json_supported {
        return Err(usage("--json is not supported by this command").into());
    }
    match cli.command.unwrap_or(Cmd::Help { topic: Vec::new() }) {
        Cmd::Read { doc, theme } => reader::run(target::Target::resolve(&doc.path, "read")?, theme),
        Cmd::Show { path, original } => show(&path, original),
        Cmd::Open(doc) => open(&doc, cli.json),
        Cmd::Handoff(args) => handoff::run(args, cli.json),
        Cmd::Setup(args) => setup::run(args, cli.json),
        Cmd::Review(doc) => review(&doc, cli.json),
        Cmd::Feedback(doc) => pending_feedback(&doc, cli.json),
        Cmd::Check(doc) => check(&doc, cli.json),
        Cmd::Doctor {} => doctor(cli.json),
        Cmd::Tour {} => tour(cli.json),
        Cmd::Uninstall(args) => uninstall::run(locate()?.1.as_ref(), &args),
        Cmd::Skill { action } => skill_command(action),
        Cmd::Help { topic } => help(&topic),
    }
}

/// Help for `topic`, a command's path such as `skill install`.
fn help(topic: &[String]) -> Result<i32> {
    if topic == ["criticmarkup"] {
        println!("{AGENT_REVIEW_PROTOCOL}");
        return Ok(0);
    }
    let mut cli = cli();
    cli.build();
    let mut command = &mut cli;
    for name in topic {
        command = command
            .find_subcommand_mut(name)
            .ok_or_else(|| usage(format!("Unknown help topic: {}", topic.join(" "))))?;
    }
    if topic.is_empty() {
        command.print_help()
    } else {
        command.print_long_help()
    }
    .context("Could not write output")?;
    Ok(0)
}

fn desktop() -> Result<DesktopApp> {
    Ok(locate_desktop()?.1)
}

fn locate_desktop() -> Result<(PathBuf, DesktopApp)> {
    let (exe, package) = locate()?;
    let app = DesktopApp::new(package.as_ref())?;
    Ok((exe, app))
}

fn tour(json: bool) -> Result<i32> {
    let path = readback_backend::tour::write(&current_profile()?.data_dir)
        .context("Could not write the tour")?;
    if json {
        emit(json!({"path": path}));
    } else {
        println!("{}", path.display());
    }
    Ok(0)
}

fn skill_command(action: SkillAction) -> Result<i32> {
    match action {
        SkillAction::Path => println!("{}", skill::source(locate()?.1.as_ref()).display()),
        SkillAction::Install { roots } => {
            let roots = if roots.is_empty() {
                skill::default_roots()?
            } else {
                roots
            };
            for (target, outcome) in skill::install(&roots)? {
                let target = target.display();
                match outcome {
                    skill::Installed::Copied => println!("Installed Readback skill: {target}"),
                    skill::Installed::Same(first) => println!(
                        "Installed Readback skill: {target} (the same directory as {})",
                        first.display()
                    ),
                    skill::Installed::Link(link) => {
                        println!("Left {target} alone: it links to {}", link.display());
                    }
                }
            }
        }
    }
    Ok(0)
}

fn doctor(json: bool) -> Result<i32> {
    let (exe, app) = locate_desktop()?;
    let cwd = env::current_dir().context("Cannot read current directory")?;
    let socket = app.profile.socket();
    let socket_exists = socket.exists();
    let status = app.status().ok();
    let app_running = status.is_some();
    let installed = app.installed_version();
    let running = status.as_ref().and_then(|s| s.version.as_deref());
    let protocol = status.as_ref().and_then(|s| s.protocol);
    let compatible = status
        .as_ref()
        .map(readback_backend::socket::Status::compatible);
    let cwd_readable = fs::read_dir(&cwd).is_ok();
    let skills = skill::installed();
    let config_path = config::path(&app.profile)?;
    let config = config::Config::load(&app.profile);
    let viewer = config.as_ref().ok().map(|c| c.handoff.viewer.name());
    let targets = terminal::Backend::ALL
        .map(|b| (b, panes::check(b).err().map(|error| format!("{error:#}"))));
    let instructions = agents::SUPPORTED.map(|agent| (agent, agent.instruction()));
    if json {
        let instructions = instructions.map(|(agent, instruction)| match instruction {
            Ok(i) => json!({
                "agent": agent.key(), "path": i.path, "status": i.status, "shadowed": i.shadowed
            }),
            Err(e) => {
                json!({"agent": agent.key(), "status": "error", "error": format!("{e:#}")})
            }
        });
        let terminals: serde_json::Map<String, serde_json::Value> = targets
            .into_iter()
            .map(|(backend, error)| {
                let terminal = json!({
                    "settings": config.as_ref().ok().map(|c| c.terminal.split(backend)),
                    "executable": panes::binary(backend),
                    "targetVerified": error.is_none(),
                    "reason": error,
                });
                (backend.key().to_owned(), terminal)
            })
            .collect();
        emit(json!({
            "packageVersion": env!("CARGO_PKG_VERSION"),
            "commandPath": exe,
            "socketPath": socket,
            "socketExists": socket_exists,
            "appRunning": app_running,
            "desktop": {"installedVersion":installed, "runningVersion":running,
                "protocol":protocol, "compatible":compatible},
            "cwd": cwd,
            "cwdReadable": cwd_readable,
            "appIdentifier": app.profile.kind.identifier(),
            "configPath": config_path,
            "configExists": config_path.exists(),
            "configError": config.as_ref().err().map(|e|format!("{e:#}")),
            "handoff": {"viewer":viewer},
            "terminals": terminals,
            "instructions": instructions,
            "skills": skills
                .iter()
                .map(|copy| json!({"path": copy.path, "current": copy.current, "link": copy.link}))
                .collect::<Vec<_>>(),
        }));
    } else {
        let yes_no = |b: bool| if b { "yes" } else { "no" };
        println!("Readback version: {}", env!("CARGO_PKG_VERSION"));
        println!(
            "Readback Desktop (optional): {}",
            installed.as_deref().unwrap_or("not detected")
        );
        if let Some(ok) = compatible {
            println!(
                "Running Desktop: {} (protocol {}, compatible: {})",
                running.unwrap_or("unknown"),
                protocol.map_or_else(|| "legacy".into(), |n| n.to_string()),
                yes_no(ok)
            );
        }
        println!("Command path: {}", exe.display());
        println!("App socket: {}", socket.display());
        println!("App socket exists: {}", yes_no(socket_exists));
        println!("App running: {}", yes_no(app_running));
        println!("Current directory readable: {}", yes_no(cwd_readable));
        println!(
            "Configuration: {}{}",
            config_path.display(),
            if config_path.exists() {
                ""
            } else {
                " (defaults)"
            }
        );
        match &config {
            Ok(c) => {
                println!("Handoff viewer: {}", c.handoff.viewer.name());
                for backend in terminal::Backend::ALL {
                    println!(
                        "{} splitting enabled: {}",
                        backend.name(),
                        yes_no(c.terminal.split(backend).enabled)
                    );
                }
            }
            Err(error) => println!("Configuration error: {error:#}"),
        }
        for (backend, error) in targets {
            println!(
                "{} target: {}",
                backend.name(),
                error.as_deref().unwrap_or("verified")
            );
        }
        for (agent, instruction) in instructions {
            let name = agent.name();
            match instruction {
                Ok(i) => {
                    let note = if i.shadowed {
                        " (shadowed by AGENTS.override.md)"
                    } else {
                        ""
                    };
                    println!(
                        "{name} instructions: {} {}{note}",
                        i.status,
                        i.path.display()
                    );
                }
                Err(e) => println!("{name} instructions: {e:#}"),
            }
        }
        if skills.is_empty() {
            println!("Agent skill: not installed (run readback setup)");
        }
        for copy in &skills {
            let note = match (&copy.link, copy.current) {
                // `skill install` leaves a link alone, so it is the link's to update.
                (Some(link), true) => format!(" (links to {})", link.display()),
                (Some(link), false) => format!(" (links to {}; outdated)", link.display()),
                (None, true) => String::new(),
                (None, false) => " (outdated; run readback skill install)".to_owned(),
            };
            println!("Agent skill: {}{note}", copy.path.display());
        }
    }
    // The report still helps, so print it before failing.
    Ok(if config.is_ok() {
        0
    } else {
        Kind::Config.exit_code()
    })
}

fn show(path: &Path, original: bool) -> Result<i32> {
    let projection = if original {
        Projection::Original
    } else {
        Projection::Proposed
    };
    let (_, source) = read_target(path, "show")?;
    io::stdout()
        .write_all(project_markdown(&source, projection).as_bytes())
        .context("Could not write output")?;
    Ok(0)
}

fn open(doc: &Doc, json: bool) -> Result<i32> {
    let path = resolve_target(&doc.path, "open")?;
    let delivered = desktop()?.open(&path)?;
    if json {
        emit(json!({"path":path,"delivered":delivered}));
    } else if delivered {
        println!("Opened in Readback Desktop: {}", path.display());
    } else {
        println!(
            "Sent to Readback Desktop; it opens when a window is ready: {}",
            path.display()
        );
    }
    Ok(0)
}

fn review(doc: &Doc, json: bool) -> Result<i32> {
    let path = resolve_target(&doc.path, "review")?;
    let app = desktop()?;
    app.start()?;
    eprintln!("Waiting for the review in Readback: {}", path.display());
    match app.review(&path)? {
        ReviewOutcome::Sent => {
            // What feedback prints for the file as the reviewer sent it.
            let (path, source) = read_target(&path, "review")?;
            Ok(feedback(&path, &source, json, true))
        }
        ReviewOutcome::Approved {
            unanswered_questions: unanswered,
        } => {
            // The agent's questions the reviewer approved without answering.
            if json {
                emit(json!({
                    "path": path,
                    "outcome": "approved",
                    "unansweredQuestions": unanswered,
                }));
            } else {
                println!(
                    "The reviewer approved the document; proceed: {}",
                    path.display()
                );
                if unanswered > 0 {
                    println!(
                        "{unanswered} of your questions went unanswered: go on with the option you recommended in each, and say which you assumed."
                    );
                }
            }
            Ok(0)
        }
        ReviewOutcome::Closed => {
            if json {
                emit(json!({"path":path,"outcome":"closed"}));
            } else {
                println!(
                    "The review ended without sending feedback. Read pending feedback with: readback feedback {}",
                    path.display()
                );
            }
            Ok(0)
        }
    }
}

fn pending_feedback(doc: &Doc, json: bool) -> Result<i32> {
    let (path, source) = read_target(&doc.path, "feedback")?;
    Ok(feedback(&path, &source, json, false))
}

fn check(doc: &Doc, json: bool) -> Result<i32> {
    let (path, source) = read_target(&doc.path, "check")?;
    let document = review_document(&source);
    let ok = !document.has_errors();
    if json {
        emit(report_json(&path, &document));
    } else {
        println!(
            "Readback check: {}\nStatus: {}",
            path.display(),
            if ok { "passed" } else { "failed" }
        );
        print_diagnostics(&document.diagnostics);
        if document.diagnostics.is_empty() {
            let summary = document.summary();
            println!(
                "\nFound {} comment thread(s) and {} suggestion(s).",
                summary.comment_threads, summary.suggestions
            );
        }
    }
    Ok(if ok { 0 } else { MARKUP_ERRORS })
}

fn main() {
    let mut json_output = false;
    let code = match run(&mut json_output) {
        Ok(code) => code,
        Err(error) => {
            let kind = failure::kind(&error);
            let message = format!("{error:#}");
            if json_output {
                eprintln!(
                    "{}",
                    json!({"error":{"code":kind.code(),"message":message}})
                );
            } else {
                eprintln!("{message}");
            }
            kind.exit_code()
        }
    };
    std::process::exit(code);
}

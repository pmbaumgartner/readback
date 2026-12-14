mod desktop;
mod skill;
mod uninstall;
use anyhow::{Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, error::ErrorKind};
use desktop::DesktopApp;
use readback_backend::{
    files::{self, NotUtf8},
    paths::{DocumentPath, PathError},
    profile::{self, Package},
    reviews::ReviewOutcome,
};
use readback_core::*;
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// What kind of failure ended a command. Usage and path problems exit 2: the command or
/// its path argument needs changing. App, I/O and encoding failures exit 1: the app, the
/// system or the file's bytes failed the command. Markup errors are not a failure: the
/// command prints its output and exits [`MARKUP_ERRORS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Usage,
    Path,
    App,
    Io,
    Encoding,
}
impl Kind {
    fn exit_code(self) -> i32 {
        match self {
            Self::Usage | Self::Path => 2,
            Self::App | Self::Io | Self::Encoding => 1,
        }
    }
    fn code(self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Path => "path",
            Self::App => "app",
            Self::Io => "io",
            Self::Encoding => "encoding",
        }
    }
}
/// A failure whose kind the command decides, as the error or as context over its cause.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub(crate) struct Failure {
    kind: Kind,
    message: String,
}
impl Failure {
    pub(crate) fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
/// What kind of failure `error` is: the outermost [`Failure`]'s, or else its cause's. A
/// path the command refuses is a path failure; bytes that are not UTF-8 an encoding one; any
/// other `io::Error` an I/O one; the rest the app's.
fn kind(error: &anyhow::Error) -> Kind {
    if let Some(failure) = error.downcast_ref::<Failure>() {
        return failure.kind;
    }
    error
        .chain()
        .find_map(|cause| {
            if cause.is::<PathError>() {
                Some(Kind::Path)
            } else if cause.is::<NotUtf8>() {
                Some(Kind::Encoding)
            } else {
                cause.is::<io::Error>().then_some(Kind::Io)
            }
        })
        .unwrap_or(Kind::App)
}
/// The exit code of `check`, `feedback` and a sent `review` when the document has
/// error-level diagnostics, so a caller can tell them from a failed command.
const MARKUP_ERRORS: i32 = 3;
fn usage(message: impl Into<String>) -> Failure {
    Failure::new(Kind::Usage, message)
}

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
    /// Prints the Proposed result (default) or Original Markdown exactly, without adding a newline.
    Show {
        /// A Markdown (.md) file.
        #[arg(value_name = "path")]
        path: PathBuf,
        /// Print the Original Markdown, before suggestions.
        #[arg(long)]
        original: bool,
    },
    /// Opens one Markdown file in Readback desktop, launching the installed app if needed.
    ///
    /// Reports whether a window received it; an undelivered document opens when a window is ready.
    Open(Doc),
    /// Opens one Markdown file in Readback desktop and waits for the review.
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
    /// Includes whether the agent skill in ~/.agents/skills and ~/.claude/skills matches this
    /// version.
    Doctor {},
    /// Writes a fresh copy of the Readback tour and prints its path.
    ///
    /// The copy, in the app's data directory, replaces the last one. Open it with
    /// `readback open <path>`. To walk the reviewer through its agent chapter, hand it over
    /// with `readback review <path>` and address the feedback they send.
    Tour {},
    /// Removes this installed Readback: the app, the readback command and the agent skill.
    ///
    /// On macOS it moves the app to the Trash and removes the readback command the installer
    /// put on PATH. On Linux it removes what the installer or tarball put in the prefix; a
    /// .deb or .rpm is removed with apt or dnf instead. It removes the skill from
    /// ~/.agents/skills and ~/.claude/skills, and keeps app data and logs unless --data.
    /// Quit Readback first.
    Uninstall {
        /// Also remove open tabs, preferences and logs.
        #[arg(long)]
        data: bool,
    },
    /// Prints or installs the agent skill.
    #[command(disable_help_subcommand = true)]
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Prints the overview, the CriticMarkup review protocol, or one command's usage.
    Help {
        /// `criticmarkup` or a command.
        #[arg(value_name = "criticmarkup | command")]
        topic: Option<String>,
    },
}
/// A command on one document.
#[derive(clap::Args)]
struct Doc {
    /// A Markdown (.md) file.
    #[arg(value_name = "path")]
    path: PathBuf,
}
#[derive(Subcommand)]
enum SkillAction {
    /// Prints the directory of the skill this CLI installs.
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
        // says where --json works.
        let flags = arguments()
            .filter(|a| !a.is_global_set() && a.get_id() != "help")
            .filter_map(|a| a.get_long())
            .chain(supports_json(name).then_some("json"))
            .map(|long| format!("[--{long}]"));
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
        "open" | "review" | "feedback" | "check" | "doctor" | "tour"
    )
}
/// The parser, with the overview listing every command's forms.
fn cli() -> clap::Command {
    let mut cli = Cli::command();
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
            "Readback is a fast, quiet place to read Markdown, and to talk back to it.\n\nUsage:\n  {{usage}}\n\nCommands:\n{list}\nFlags: -h, --help, --version, --json{{after-help}}"
        ))
        .after_help(format!(
            "With --json, failures print {{\"error\":{{\"code\",\"message\"}}}} to stderr.\nApp, I/O and encoding failures exit 1; usage and path errors exit 2;\nerror-level diagnostics (markup errors) exit 3 from check, feedback and a sent review.\nDocuments must be UTF-8.\n\nApp socket: readback.sock in READBACK_DATA_DIR, or {DATA_HOME}"
        ))
}
/// Where the app keeps its data and socket, as help names it.
const DATA_HOME: &str = if cfg!(target_os = "macos") {
    "~/Library/Application Support/<app identifier>"
} else {
    "$XDG_DATA_HOME/readback (by default ~/.local/share/readback)"
};

/// `name` in each absolute directory on `PATH`, in order.
pub(crate) fn on_path(name: &str) -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .collect()
}
/// The path joined to the current directory. `..` stays for the filesystem to resolve: after
/// a symlink it names the target's parent, not the link's.
pub(crate) fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).with_context(|| {
        Failure::new(
            Kind::Path,
            format!("Cannot resolve path: {}", path.display()),
        )
    })
}
fn not_found(path: &Path) -> Failure {
    Failure::new(Kind::Path, format!("Path not found: {}", path.display()))
}
fn not_a_file(path: &Path) -> Failure {
    Failure::new(
        Kind::Path,
        format!("Path is not a file: {}", path.display()),
    )
}
fn not_markdown(path: &Path, command: &str) -> Failure {
    Failure::new(
        Kind::Path,
        format!(
            "Readback {command} can only read .md files: {}",
            path.display()
        ),
    )
}
/// A document named by its real target, which must be Markdown, as every document command
/// names it.
fn read_target(path: &Path, command: &str) -> Result<(PathBuf, String)> {
    let target = resolve_target(path, command)?;
    let source = files::read_text(&target)?;
    Ok((target, source))
}
fn resolve_target(path: &Path, command: &str) -> Result<PathBuf> {
    let path = absolute(path)?;
    let target = DocumentPath::resolve(&path).map_err(|error| match error {
        PathError::NotMarkdown(target) => not_markdown(&target, command),
        PathError::NotAFile => not_a_file(&path),
        PathError::Relative | PathError::NotFound => not_found(&path),
    })?;
    Ok(target.as_path().to_owned())
}
fn emit(value: serde_json::Value) {
    println!("{value:#}");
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
            if let Some(handle) = &comment.handle {
                value["handle"] = json!(handle);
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
                value["suggestionAuthor"] = json!(author);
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
            return Err(usage(error.to_string().trim_end()).into());
        }
    };
    if cli.json && !json_supported {
        return Err(usage("--json is not supported by this command").into());
    }
    match cli.command.unwrap_or(Cmd::Help { topic: None }) {
        Cmd::Show { path, original } => show(&path, original),
        Cmd::Open(doc) => open(&doc, cli.json),
        Cmd::Review(doc) => review(&doc, cli.json),
        Cmd::Feedback(doc) => pending_feedback(&doc, cli.json),
        Cmd::Check(doc) => check(&doc, cli.json),
        Cmd::Doctor {} => doctor(cli.json),
        Cmd::Tour {} => tour(cli.json),
        Cmd::Uninstall { data } => {
            let (_, package, app) = locate_desktop()?;
            uninstall::run(package.as_ref(), &app, data)?;
            Ok(0)
        }
        Cmd::Skill { action } => skill_command(action),
        Cmd::Help { topic } => help(topic.as_deref()),
    }
}

fn help(topic: Option<&str>) -> Result<i32> {
    let mut cli = cli();
    cli.build();
    let printed = match topic {
        None => cli.print_help(),
        Some("criticmarkup") => {
            println!("{AGENT_REVIEW_PROTOCOL}");
            Ok(())
        }
        Some(topic) => match cli.find_subcommand_mut(topic) {
            Some(command) => command.print_long_help(),
            None => return Err(usage(format!("Unknown help topic: {topic}")).into()),
        },
    };
    printed.context("Could not write output")?;
    Ok(0)
}

/// This CLI's resolved executable and the package it belongs to, if any.
fn locate() -> Result<(PathBuf, Option<Package>)> {
    let exe = profile::current_exe()?;
    let package = Package::of_cli(&exe)?;
    Ok((exe, package))
}

/// The desktop app of this CLI's package.
fn desktop() -> Result<DesktopApp> {
    Ok(locate_desktop()?.2)
}

fn locate_desktop() -> Result<(PathBuf, Option<Package>, DesktopApp)> {
    let (exe, package) = locate()?;
    let app = DesktopApp::new(package.as_ref())?;
    Ok((exe, package, app))
}

fn tour(json: bool) -> Result<i32> {
    let path = readback_backend::tour::write(&desktop()?.profile.data_dir)
        .context("Could not write the tour")?;
    if json {
        emit(json!({"path": path}));
    } else {
        println!("{}", path.display());
    }
    Ok(0)
}

fn skill_command(action: SkillAction) -> Result<i32> {
    let source = || anyhow::Ok(skill::source(locate()?.1.as_ref()));
    match action {
        SkillAction::Path => println!("{}", source()?.display()),
        SkillAction::Install { roots } => {
            let roots = if roots.is_empty() {
                skill::default_roots()?
            } else {
                roots
            };
            for (target, outcome) in skill::install(&source()?, &roots)? {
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
    let (exe, package, app) = locate_desktop()?;
    let cwd = env::current_dir().context("Cannot read current directory")?;
    let socket = app.profile.socket();
    let socket_exists = socket.exists();
    let app_running = app.running();
    let cwd_readable = fs::read_dir(&cwd).is_ok();
    let skills = skill::installed(&skill::source(package.as_ref()));
    if json {
        emit(json!({
            "packageVersion": env!("CARGO_PKG_VERSION"),
            "commandPath": exe,
            "socketPath": socket,
            "socketExists": socket_exists,
            "appRunning": app_running,
            "cwd": cwd,
            "cwdReadable": cwd_readable,
            "appIdentifier": app.profile.kind.identifier(),
            "skills": skills
                .iter()
                .map(|copy| json!({"path": copy.path, "current": copy.current, "link": copy.link}))
                .collect::<Vec<_>>(),
        }));
    } else {
        let yes_no = |b: bool| if b { "yes" } else { "no" };
        println!("Package version: {}", env!("CARGO_PKG_VERSION"));
        println!("Command path: {}", exe.display());
        println!("App socket: {}", socket.display());
        println!("App socket exists: {}", yes_no(socket_exists));
        println!("App running: {}", yes_no(app_running));
        println!("Current directory readable: {}", yes_no(cwd_readable));
        if skills.is_empty() {
            println!("Agent skill: not installed (run readback skill install)");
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
    Ok(0)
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
        println!("Opened in Readback desktop: {}", path.display());
    } else {
        println!(
            "Sent to Readback desktop; it opens when a window is ready: {}",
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
            let kind = kind(&error);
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

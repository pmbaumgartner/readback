//! The source boundaries described in docs/architecture.md.
#![cfg(test)]

use archrules::{
    Detail, ItemKind, Scope, Violation, Visibility, Workspace, all_except, any_of, rule, rules,
};

// A module exemption for decide_close would also allow an unconfirmed overwrite in exit.
// Check the two decisions and the translation to the backend's save intent by item.
fn overwrite_decisions(scope: &Scope<'_>) -> Vec<Violation> {
    const WRITE: &str = "readback_gui::document::Write::Overwrite";
    const INTENT: &str = "readback_backend::files::SaveIntent::Overwrite";
    const SAVE: &str = "readback_gui::document::Document::save";
    let mut expected = vec![
        ("readback_gui::app::App::disk_notice", WRITE),
        ("readback_gui::app::App::decide_close", WRITE),
        (SAVE, WRITE),
        (SAVE, INTENT),
    ];
    let mut violations = Vec::new();
    for seen in scope.references().filter(|r| scope.selects(r.unit)) {
        let fact = seen.fact;
        for (path, _) in scope.owners(&seen) {
            if path.last().is_none_or(|name| name != "Overwrite") {
                continue;
            }
            let target = path.join("::");
            if !matches!(target.as_str(), WRITE | INTENT) {
                continue;
            }
            let item = fact.item.as_ref().unwrap_or(&fact.unit).join("::");
            if let Some(i) = expected
                .iter()
                .position(|&(caller, symbol)| caller == item && symbol == target)
            {
                expected.swap_remove(i);
            } else {
                violations.push(
                    scope.violation_at(fact, Detail::custom(format!("uses {target} in {item}"))),
                );
            }
        }
    }
    let gui = scope
        .unit(&["readback_gui".into()])
        .expect("GUI crate root");
    for (item, target) in expected {
        violations.push(scope.violation_of_unit(
            gui,
            Detail::custom(format!(
                "has a stale overwrite permission for {item} to use {target}"
            )),
        ));
    }
    violations
}

// must_be_acyclic_between leaves out the crate root, and a helper there can lead to any module.
// Selecting `readback_cli` as a target would also match every module below it.
fn uses_of_cli_root(scope: &Scope<'_>) -> Vec<Violation> {
    let facts = scope.facts();
    let mut violations = Vec::new();
    for seen in scope.references().filter(|r| scope.selects(r.unit)) {
        for (path, owner) in scope.owners(&seen) {
            if owner.is_some_and(|n| facts.units[n] == ["readback_cli"]) {
                violations.push(scope.violation_at(
                    seen.fact,
                    Detail::custom(format!("uses {} from main.rs", path.join("::"))),
                ));
            }
        }
    }
    violations
}

#[test]
fn production_dependencies() {
    let code = Workspace::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .expect("read the Readback workspace");

    let boundaries = [
        rule("core takes its input from callers")
            .modules(any_of(["readback_core::**"]))
            .must_not_use(any_of(["std::fs", "std::env", "std::net", "std::process"]))
            .because("the CLI and app should get the same review for the same input"),
        rule("parsing, section indexing and edit errors are independent of review assembly")
            .modules(any_of([
                "readback_core::grammar::**",
                "readback_core::sections::**",
                "readback_core::error::**",
            ]))
            .must_not_use(any_of(["readback_core::review"]))
            .because(
                "use the shared mark, clean text and diagnostic types before building a review",
            ),
        rule("diagnostics are independent of parsing and review assembly")
            .modules(any_of(["readback_core::diagnostics::**"]))
            .must_not_use(any_of(["readback_core::grammar", "readback_core::review"]))
            .because("diagnostics describe a problem before a review document exists"),
        rule("core modules form no cycles")
            .modules(any_of(["readback_core::**"]))
            .must_be_acyclic_between(any_of(["readback_core::*"]))
            .because(
                "share delimiters and clean text without importing the code that consumes them",
            ),
        rule("only mdast uses pulldown-cmark")
            .modules(all_except(["readback_core::mdast::**"]))
            .must_not_use(any_of(["pulldown_cmark"]))
            .because("use the shared Markdown tree and its source spans"),
        rule("the review broker stays independent of file watching")
            .modules(any_of(["readback_backend::reviews::**"]))
            .must_not_use(any_of(["readback_backend::events"]))
            .because("the registry calls the broker. Use id::Id for a waiting review"),
        rule("backend modules form no cycles")
            .modules(any_of(["readback_backend::**"]))
            .must_be_acyclic_between(any_of(["readback_backend::*"]))
            .because("keep shared types below the services that use them"),
        rule("CLI modules form no cycles")
            .modules(any_of(["readback_cli::**"]))
            .must_be_acyclic_between(any_of(["readback_cli::*"]))
            .because("leave new launch validation to the reader so target resolution stays independent"),
        rule("CLI modules leave main.rs to dispatch commands")
            .modules(any_of(["readback_cli::**"]).except(["readback_cli"]))
            .must_satisfy(uses_of_cli_root)
            .because(
                "main imports every module. Share failures, paths, output and installation lookup through their own modules",
            ),
        rule("only desktop commands and uninstall depend on Readback Desktop")
            .modules(any_of(["readback_cli::**"]).except([
                "readback_cli",
                "readback_cli::desktop",
                "readback_cli::handoff",
                "readback_cli::uninstall",
            ]))
            .must_not_use(any_of([
                "readback_cli::desktop",
                "readback_backend::socket::open",
                "readback_backend::socket::review",
                "readback_backend::socket::status",
            ]))
            .because("use installation::current_profile so reading and setup work without Desktop"),
        rule("terminal reader components form no cycles")
            .modules(any_of(["readback_cli::reader::**"]))
            .must_be_acyclic_between(any_of(["readback_cli::reader::*"]))
            .because("share block data and text measurements without importing the view"),
        rule("the terminal hit map uses only cell rectangles and actions")
            .modules(any_of(["readback_cli::reader::pointer::**"]))
            .must_only_use(any_of([
                "std",
                "core",
                "alloc",
                "crossterm::event::KeyCode",
                "ratatui_core::layout",
                "readback_cli::reader::Decision",
                "readback_cli::reader::layout::Citation",
                "readback_cli::reader::layout::Point",
                "readback_cli::reader::pointer",
            ]))
            .because(
                "drawing code registers each target it paints, and mouse turns a hit into a command",
            ),
        rule("terminal key handling is independent of the view")
            .modules(any_of(["readback_cli::reader::input::**"]))
            .must_not_use(any_of(["readback_cli::reader::view"]))
            .because("the view draws what input wraps, so keep shared prompt measurements in input"),
        rule("terminal text editing is independent of command dispatch")
            .modules(any_of(["readback_cli::reader::buffer::**"]))
            .must_only_use(any_of([
                "std",
                "core",
                "alloc",
                "crossterm::event::KeyCode",
                "unicode_segmentation",
                "readback_cli::reader::buffer",
            ]))
            .because("share grapheme editing across search, comments and paragraph drafts"),
        rule("terminal edits and saves are independent of key dispatch and the view")
            .modules(any_of([
                "readback_cli::reader::edit::**",
                "readback_cli::reader::document::**",
            ]))
            .must_not_use(any_of([
                "readback_cli::reader::input",
                "readback_cli::reader::view",
            ]))
            .because("use buffer::Input for text and let the caller choose the action"),
        rule("terminal layout is independent of reader state and colors")
            .modules(any_of([
                "readback_cli::reader::layout::**",
                "readback_cli::reader::block::**",
                "readback_cli::reader::figures::**",
                "readback_cli::reader::syntax::**",
                "readback_cli::reader::text::**",
            ]))
            .must_only_use(any_of([
                "std",
                "core",
                "alloc",
                "readback_core",
                "regex",
                "unicode_segmentation",
                "unicode_width",
                "ratatui_core::style::Modifier",
                "readback_cli::reader::layout",
                "readback_cli::reader::block",
                "readback_cli::reader::figures",
                "readback_cli::reader::syntax",
                "readback_cli::reader::text",
                "readback_cli::reader::images::Assets",
                "readback_cli::reader::images::Picture",
            ]))
            .because("keep roles and emphasis on blocks so the view can repaint without reflow"),
        rule("terminal controls and rendering leave backend access to the reader")
            .modules(any_of(["readback_cli::reader::**"]).except([
                "readback_cli::reader",
                "readback_cli::reader::document",
                "readback_cli::reader::images",
            ]))
            .must_not_use(any_of(["readback_backend"]))
            .because(
                "use document for changes and feedback, images for previews and reader for preferences",
            ),
        rule("terminal siblings leave replacing the revision to the reader")
            .modules(any_of(["readback_cli::reader::**"]).except([
                "readback_cli::reader",
                "readback_cli::reader::document",
            ]))
            .must_not_use(any_of([
                "readback_cli::reader::document::Revision",
                "readback_cli::reader::Reader::new",
            ]))
            .because(
                "use the revision's read accessors and request changes through document",
            ),
        rule("the document owns terminal save classification")
            .items(any_of(["readback_cli::reader::document"]))
            .of_kind([ItemKind::Enum, ItemKind::Method])
            .named(["Change", "commit"])
            .must_have_visibility([Visibility::Private])
            .because("use save_task, save_paragraph, comment, decide or undo so the caller cannot misclassify a save"),
        rule("only paragraph editing sends paragraph saves")
            .modules(any_of(["readback_cli::reader::**"]).except([
                "readback_cli::reader::document",
                "readback_cli::reader::edit",
            ]))
            .must_not_use(any_of(["readback_cli::reader::document::ParsedText"]))
            .because(
                "edit validates a proposed paragraph before passing it to document through save_paragraph",
            ),
        rule("terminal saves and undo must check the document version")
            .modules(any_of(["readback_cli::reader::**"]))
            .must_not_use(any_of([
                "std::fs",
                "readback_backend::files::write_atomic",
                "readback_backend::files::SaveIntent::Overwrite",
                "readback_backend::files::write_document",
            ]))
            .ignoring_use(
                any_of(["readback_cli::reader::document"]),
                any_of(["readback_backend::files::write_document"]),
            )
            .because(
                "use document for version-checked saves and load images through read_asset",
            ),
        rule("GUI modules form no cycles")
            .modules(any_of(["readback_gui::**"]))
            .must_be_acyclic_between(any_of(["readback_gui::*"]))
            .because("keep window coordination in app and pass data and actions to controls"),
        rule("editing and undo work independently of Document")
            .modules(any_of([
                "readback_gui::change::**",
                "readback_gui::edit::**",
            ]))
            .must_not_use(any_of(["readback_gui::document"]))
            .because("use change::HistoryStep to step through edits on text alone"),
        rule("GUI saves go through Document")
            .modules(any_of(["readback_gui::**"]))
            .must_not_use(any_of([
                "readback_backend::files::write_document",
                "readback_backend::files::write_atomic",
                "std::fs",
            ]))
            .ignoring_use(
                any_of(["readback_gui::document"]),
                any_of(["readback_backend::files::write_document"]),
            )
            .ignoring_use(
                any_of(["readback_gui::platform::log_file"]),
                any_of(["std::fs"]),
            )
            .ignoring_use(
                any_of(["readback_gui::review::layout::images"]),
                any_of(["std::fs::metadata"]),
            )
            .because("Document owns conflict handling. Load image bytes through read_asset"),
        rule("only explicit conflict decisions may request an overwrite")
            .modules(any_of(["readback_gui::**"]))
            .must_satisfy(overwrite_decisions)
            .because("use Write::IfUnchanged for ordinary saves, including automatic exit"),
        rule("only the GUI platform module uses the native file dialog")
            .modules(any_of(["readback_gui::**"]).except(["readback_gui::platform::**"]))
            .must_not_use(any_of(["rfd"]))
            .because("use the injectable Picker so platform code controls the dialog thread"),
        rule("key bindings are independent of app features")
            .modules(any_of(["readback_gui::bindings::**"]))
            .must_only_use(any_of([
                "std",
                "core",
                "alloc",
                "egui",
                "readback_gui::bindings",
            ]))
            .because("share key definitions, matching and labels with every input handler"),
        rule("editor and native menu are independent of shortcut help")
            .modules(any_of([
                "readback_gui::edit::**",
                "readback_gui::platform::menu::**",
            ]))
            .must_not_use(any_of(["readback_gui::shortcuts"]))
            .because("use bindings directly for editor commands and menu equivalents"),
        rule("shortcut help stays independent of the window and tabs")
            .modules(any_of(["readback_gui::shortcuts::**"]))
            .must_not_use(any_of([
                "readback_gui::app",
                "readback_gui::open_documents",
            ]))
            .because("pass the active Mode to shortcuts and let App handle requests"),
        rule("review is independent of open tabs and document storage")
            .modules(any_of(["readback_gui::review::**"]))
            .must_not_use(any_of([
                "readback_gui::open_documents",
                "readback_gui::document",
            ]))
            .because("let the window open links and the tab supply text and changes from disk"),
        rule("tab state is independent of the window and outline controls")
            .modules(any_of(["readback_gui::open_documents::**"]))
            .must_not_use(any_of(["readback_gui::app", "readback_gui::outline"]))
            .because("keep word counts, feedback and heading state on the tab"),
        rule("the header and tabs use the review broker independently of file watching")
            .modules(any_of([
                "readback_gui::app::header::**",
                "readback_gui::open_documents::**",
            ]))
            .must_not_use(any_of(["readback_backend::events::Registry"]))
            .because("pass the window's ReviewBroker to the feedback controls and delivery"),
        rule("shared controls are independent of app features")
            .modules(any_of(["readback_gui::ui::**"]))
            .must_only_use(any_of([
                "std",
                "core",
                "alloc",
                "egui",
                "readback_gui::ui",
                "readback_gui::theme",
                "readback_gui::icons",
            ]))
            .because("pass display values and actions into controls so any view can reuse them"),
        rule("only the diagram engine runs Pele")
            .modules(all_except([
                "readback_gui::review::diagrams::engine::**",
                "readback_pele::**",
            ]))
            .must_not_use(any_of(["rquickjs", "readback_pele"]))
            .because("use diagrams::render so one engine owns the time and memory limits"),
    ];
    rules("Readback", boundaries.map(|r| r.except_in_test_code())).check(&code);
}

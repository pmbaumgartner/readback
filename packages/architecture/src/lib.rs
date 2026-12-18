//! The source boundaries described in docs/architecture.md.
#![cfg(test)]

use archrules::{Workspace, all_except, any_of, rule, rules};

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
        rule("review is independent of open tabs")
            .modules(any_of(["readback_gui::review::**"]))
            .must_not_use(any_of(["readback_gui::open_documents"]))
            .because("use ui::file_name for links and let the window open the target"),
        rule("tab state is independent of the window and outline controls")
            .modules(any_of(["readback_gui::open_documents::**"]))
            .must_not_use(any_of(["readback_gui::app", "readback_gui::outline"]))
            .because("keep word counts, feedback and heading state on the tab"),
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

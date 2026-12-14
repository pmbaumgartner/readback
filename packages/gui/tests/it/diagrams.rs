//! Mermaid diagrams in Review: a fence drawn as its diagram, Show source swapping in its
//! code block in place, and a diagram Pele cannot draw shown as its source and why.
use crate::common::{click, click_text, comment, name, open, press, select};
use egui::{Key, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};

const FLOW: &str = "Intro.\n\n```mermaid\nflowchart LR\n  accTitle: Pipeline\n  accDescr: How text becomes a picture\n  A[Mermaid text] --> B[SVG]\n```\n\nAfter.\n";

/// Catches: the diagram path never taking effect or going unnamed, the toggle out of
/// reach by role and name, the two forms starting at different heights, and source
/// selection broken behind the toggle.
#[test]
fn a_diagram_shows_as_an_image_and_show_source_puts_its_code_in_place() {
    let mut s = open("diagram.md", FLOW);
    let image = s.get_by_role_and_label(Role::Image, "Pipeline");
    assert_eq!(
        image.accesskit_node().description().as_deref(),
        Some("How text becomes a picture")
    );
    let diagram = image.rect();
    assert!(
        s.query_by_label_contains("flowchart LR").is_none(),
        "the source is not drawn"
    );

    // On the current block, its control shows.
    click_text(&mut s, "Intro");
    press(&mut s, Key::J);
    let control = s.get_by_role_and_label(Role::Button, "Show source").rect();
    click(&mut s, Role::Button, "Show source");
    assert!(s.query_by_role_and_label(Role::Image, "Pipeline").is_none());
    let code = s.get_by_label_contains("A[Mermaid text]").rect();
    let back = s.get_by_role_and_label(Role::Button, "Show diagram");
    assert_eq!(back.rect(), control, "the control stays put");
    // Copy must leave the diagram toggle reachable.
    let copy = s.get_by_role_and_label(Role::Button, "Copy code");
    assert!(!copy.rect().intersects(back.rect()));
    assert!(
        code.top() > diagram.top() && code.top() - diagram.top() < control.height(),
        "the source {code:?} starts where the diagram {diagram:?} did"
    );

    select(&mut s, "Mermaid text");
    comment(&mut s, "Name the step.");
    assert!(
        s.file().contains("{>>`Mermaid text`: Name the step.<<}"),
        "{}",
        s.file()
    );
    // The choice holds through the edit; Show diagram goes back.
    click(&mut s, Role::Button, "Show diagram");
    assert_eq!(
        s.get_by_role_and_label(Role::Image, "Pipeline")
            .rect()
            .top(),
        diagram.top()
    );
}

/// Catches: a broken diagram rendering nothing, hiding the source a reviewer needs to
/// comment on, or naming the parser's tokens rather than where the source broke.
#[test]
fn a_diagram_pele_cannot_draw_shows_its_source_and_why() {
    let source = "```mermaid\nflowchart TD\n  Start[Unclosed label --> End\n```\n";
    let s = open("broken.md", source);
    assert!(s.query_by_role(Role::Image).is_none());
    let code = s.get_by_label_contains("flowchart TD").rect();
    let error = s.get_by_label_contains("Could not draw this diagram: ");
    let why = name(&error);
    assert!(
        why.contains("line 2") && !why.contains("Expecting"),
        "{why}"
    );
    let error = error.rect();
    assert!(
        error.top() >= code.bottom(),
        "the error {error:?} is under the source {code:?}"
    );
    assert!(s.query_by_label("Show source").is_none());
}

//! Review renders every block kind core emits.
use crate::common::{
    Fixture, Harness, click, click_text, comment, copied, current_rect, open, open_sized, pos,
    press, scroll_to, settle, view,
};
use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};

fn rect(harness: &Harness, label: &str) -> egui::Rect {
    harness.get_by_role_and_label(Role::Label, label).rect()
}

/// A plain file should use the whole reading area until a card needs the margin.
/// Reflow on the first comment should leave the passage where the reviewer was reading.
#[test]
fn plain_prose_centers_and_keeps_its_place_when_the_first_card_opens() {
    let paragraph = "A sentence that wraps across several lines of the page. ".repeat(5);
    let intro = format!("{paragraph}\n\n").repeat(8);
    let source = format!(
        "{intro}Reading here. {paragraph}\n\n{}",
        "After.\n\n".repeat(12)
    );
    let mut s = open_sized("prose.md", &source, egui::vec2(900.0, 720.0));
    let page = view(&s);
    scroll_to(&mut s, intro.len(), page.center().y);
    click_text(&mut s, "Reading here");
    let before = current_rect(&s);
    let left = before.left() - page.left();
    let right = page.right() - before.right();
    assert!(
        (left - right).abs() < left / 2.0,
        "{before:?} centered in {page:?}"
    );
    click(&mut s, Role::Button, "Appearance");
    click(&mut s, Role::Button, "Wide");
    assert!(current_rect(&s).width() > before.width());
    press(&mut s, Key::Escape);
    click_text(&mut s, "Reading here");
    comment(&mut s, "Name the case.");
    let after = current_rect(&s);
    assert!(after.width() < before.width());
    assert!(
        (after.top() - before.top()).abs() < 1.0,
        "{before:?} moved to {after:?}"
    );
    let card = s.get_by_role_and_label(Role::Button, "Select comment: Name the case.");
    assert!(card.rect().left() > after.right());
}

/// Copying a block should omit the fence and preserve whitespace and literal markup.
#[test]
fn hovering_code_copies_its_body_without_moving_the_reader() {
    let code = "if ready {\n    show(\"{++literal++}\");\n}";
    let source = format!("Read here.\n\n```rust\n{code}\n```\n");
    let mut s = open("code.md", &source);
    assert!(s.query_by_label("Copy code").is_none());
    let at = pos(&mut s, "show");
    s.hover_at(at);
    settle(&mut s);
    s.get_by_role_and_label(Role::Button, "Copy code").click();
    assert_eq!(copied(&mut s), [code]);
    s.get_by_role_and_label(Role::Button, "Copied code");
    assert_eq!(crate::common::current(&s), "Read here.");
    s.assert_unwritten(&source);
}

#[test]
fn nested_lists_indent_children_below_their_parent_and_show_task_state() {
    let plain = "# Lists\n\n- Parent item\n  - Child item\n    1. Grandchild step\n- [ ] Open task\n- [x] Done task\n";
    let marked = plain.replace("Child item", "{==Child item==}{>>Note.<<}");
    let mut positions = vec![];
    for source in [plain, &marked] {
        let harness = open("lists.md", source);
        let parent = rect(&harness, "Parent item");
        let child = rect(&harness, "Child item");
        let grandchild = rect(&harness, "Grandchild step");
        assert!(child.min.x > parent.min.x && child.min.y >= parent.max.y);
        assert!(grandchild.min.x > child.min.x && grandchild.min.y >= child.max.y);
        let open = harness.get_by_role_and_label(Role::CheckBox, "Open task");
        let done = harness.get_by_role_and_label(Role::CheckBox, "Done task");
        assert_eq!(open.accesskit_node().toggled(), Some(Toggled::False));
        assert_eq!(done.accesskit_node().toggled(), Some(Toggled::True));
        // Review shows task state but never changes it.
        assert!(done.accesskit_node().is_disabled());
        positions.push([parent, child, grandchild, rect(&harness, "Done task")]);
    }
    // A comment highlight does not move anything.
    assert_eq!(positions[0], positions[1]);
}

#[test]
fn images_load_relative_to_the_document_and_unusable_ones_show_their_alt_text() {
    let fixture = Fixture::new();
    std::fs::create_dir(fixture.dir.path().join("assets")).unwrap();
    image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]))
        .save(fixture.dir.path().join("assets/chart.png"))
        .unwrap();
    let source =
        "# Images\n\n![Sales chart](assets/chart.png)\n\n![Missing picture](nowhere.png)\n";
    let harness = fixture.open("images.md", source);
    let image = harness.get_by_role_and_label(Role::Image, "Sales chart");
    assert_eq!(image.rect().size(), egui::vec2(40.0, 20.0));
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Missing picture")
            .is_none()
    );
    assert!(
        harness.query_by_label_contains("Missing picture").is_some(),
        "Missing picture shows as text"
    );
}

#[test]
fn footnotes_are_numbered_and_their_definitions_come_last() {
    let source = "# Notes\n\nA claim.[^source]\n\n[^source]: Where the claim comes from.\n\nClosing paragraph.\n";
    let harness = open("notes.md", source);
    harness.get_by_label("A claim.1");
    let definition = rect(&harness, "Where the claim comes from.");
    assert!(definition.min.y > rect(&harness, "Closing paragraph.").max.y);
}

#[test]
fn alerts_draw_their_title_above_their_content_and_hide_their_marker() {
    let titles = ["Note", "Tip", "Important", "Warning", "Caution"];
    let mut source = String::from("# Alerts\n\n");
    for title in titles {
        let marker = title.to_uppercase();
        source.push_str(&format!("> [!{marker}]\n> {title} body.\n\n"));
    }
    source.push_str("> Plain quote.\n");
    let harness = open("alerts.md", &source);
    for title in titles {
        let body = rect(&harness, &format!("{title} body."));
        assert!(body.min.y >= rect(&harness, title).max.y, "{title}");
    }
    assert!(harness.query_by_label_contains("[!").is_none());
    let quote = rect(&harness, "Plain quote.");
    assert!(quote.min.y > rect(&harness, "Caution body.").max.y);
}

#[test]
fn raw_html_shows_as_source() {
    let source = "# Raw\n\n<div class=\"note\">Kept as written</div>\n\nAfter.\n";
    let harness = open("raw.md", source);
    harness.get_by_label("<div class=\"note\">Kept as written</div>");
}

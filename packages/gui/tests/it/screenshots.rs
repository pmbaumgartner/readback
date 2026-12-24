//! Run one shot with ./dev shot send-feedback dark, or the gallery with ./dev shot all.
use crate::common::{
    FIELD_GUIDE, Fixture, Harness, choose_view, click, command, offset, press, select, settle,
    type_text, wait_for_review, window_sized,
};
use egui::{Key, Vec2, accesskit::Role, vec2};
use egui_kittest::kittest::Queryable;
use readback_gui::theme::{SIDEBAR_DOCK_WIDTH, WINDOW_MIN};
use std::path::Path;

// Share GPU setup within each group during a gallery run. Each screen must also
// work from a fresh window, so a single shot skips every unrelated interaction.
const GROUPS: &[&[&str]] = &[
    &["welcome", "tour"],
    &["keyboard-focus", "heading-search"],
    &["filtered-help"],
    &["comment-saved"],
    &["comment-box"],
    &["draft-conflict"],
    &["reload-confirmation"],
    &["draft-recovered"],
    &["draft-copied"],
    &["draft-second-conflict"],
    &["reply-resized"],
    &["reply-revealed"],
    &["change-preview"],
    &["change-expanded"],
    &["approval-questions"],
    &["approval-receipt"],
    &["approved"],
    &["table-note"],
    &["whole-table"],
    &["quote-note"],
    &["review", "selection-menu", "focus"],
    &["edit", "edit-find"],
    &["invalid-pattern"],
    &["view-menu", "copy-path", "documents-sheet", "shortcut-help"],
    &["send-feedback", "send-feedback-waiting"],
    &["lists", "tables", "alerts", "review-find", "proposed"],
    &["diagrams", "diagram-source", "diagram-error"],
    &[
        "rail",
        "questions",
        "hyperlegible-review",
        "hyperlegible-edit",
    ],
];

fn window_size(size: &str) -> Vec2 {
    let (w, h) = size
        .split_once('x')
        .expect("use WIDTHxHEIGHT, e.g. 1280x860");
    let size = vec2(
        w.parse::<u16>().expect("invalid width").into(),
        h.parse::<u16>().expect("invalid height").into(),
    );
    // The renderer uses two physical pixels per point on each axis.
    assert!(
        size.x >= WINDOW_MIN.x && size.y >= WINDOW_MIN.y && size.max_elem() <= 4096.0,
        "use a window between {WINDOW_MIN:?} and 4096x4096"
    );
    size
}

#[test]
#[ignore = "writes screenshots for manual comparison"]
fn screenshots() {
    let screen = std::env::var("READBACK_SHOT").unwrap_or_else(|_| "all".into());
    if screen == "list" {
        for group in GROUPS {
            println!("{}", group.join(" "));
        }
        return;
    }
    assert!(
        screen == "all" || GROUPS.iter().any(|g| g.contains(&screen.as_str())),
        "unknown screen {screen:?}. Run ./dev shot list"
    );
    let theme = std::env::var("READBACK_SHOT_THEME").unwrap_or_else(|_| "both".into());
    assert!(
        matches!(theme.as_str(), "light" | "dark" | "both"),
        "choose light, dark or both"
    );
    let size =
        window_size(&std::env::var("READBACK_SHOT_SIZE").unwrap_or_else(|_| "1280x860".into()));
    let dir = std::path::PathBuf::from(std::env::var_os("READBACK_SHOTS").expect("READBACK_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    for (scheme, suffix) in [("Light", "light"), ("Dark", "dark")] {
        if theme != "both" && theme != suffix {
            continue;
        }
        for &group in GROUPS {
            if screen != "all" && !group.contains(&screen.as_str()) {
                continue;
            }
            let fixture = Fixture::new();
            let custom;
            let source = match group[0] {
                "diagrams" => include_str!("../fixtures/diagrams.md"),
                // A fresh tour has nothing to send until a reviewer comments.
                "send-feedback" => {
                    custom = FIELD_GUIDE.replace(
                        "the same flock",
                        "{==the same flock==}{>>How did you avoid counting it twice?<<}",
                    );
                    &custom
                }
                "reply-revealed" => {
                    custom = format!(
                        "Meet at {{++the south gate++}} before the tide turns.\n\n{}",
                        "Field notes.\n\n".repeat(100)
                    );
                    &custom
                }
                "reply-resized" => "Meet at {++the south gate++} before the tide turns.\n",
                "change-preview" | "change-expanded" => crate::common::CANCELLATIONS,
                "approval-questions" | "approval-receipt" | "approved" => crate::common::APPROVAL,
                _ => FIELD_GUIDE,
            };
            let doc = fixture.doc("field-guide.md", source);
            let mut h = window_sized(&fixture, std::slice::from_ref(&doc), size, true);
            click(&mut h, Role::Button, "Appearance");
            click(&mut h, Role::Button, scheme);
            press(&mut h, Key::Escape);
            if group.contains(&"welcome") {
                command(&mut h, Key::W);
            }
            for &name in group {
                if screen != "all" && screen != name {
                    continue;
                }
                let path = dir.join(format!("{name}-{suffix}.png"));
                capture(&mut h, &doc, name, &path);
                println!("{}", path.display());
            }
        }
    }
}

/// Scroll Review so the source text `needle` sits near the top.
fn scroll_to(harness: &mut Harness, needle: &str, y: f32) {
    let at = offset(harness, needle) + needle.find(' ').map_or(0, |i| i + 1);
    crate::common::scroll_to(harness, at, y);
}

fn capture(h: &mut Harness, doc: &Path, screen: &str, path: &Path) {
    let mut waiting = None;
    match screen {
        "welcome" | "review" => {}
        "tour" => click(h, Role::Button, "Take the tour"),
        "keyboard-focus" => {
            h.get_by_role_and_label(Role::Button, "Next block").focus();
        }
        "heading-search" => {
            command(h, Key::P);
            type_text(h, "the");
            press(h, Key::ArrowDown);
        }
        "selection-menu" => select(h, "red-winged blackbird"),
        "reply-resized" | "reply-revealed" => {
            let size = h.ctx.content_rect().size();
            h.set_size(vec2(820.0, 580.0));
            settle(h);
            click(h, Role::Button, "Request revision");
            type_text(h, "Which gate should we use if the boardwalk is closed?");
            h.set_size(size);
            if screen == "reply-revealed" {
                settle(h);
                let at = crate::common::view(h).left_center() + vec2(5.0, 0.0);
                crate::common::scroll_by(h, at, 1200.0);
                command(h, Key::S);
                h.get_by_label("Review your draft, then save again.");
            }
        }
        "change-preview" | "change-expanded" => {
            // Release keyboard focus from the appearance menu trigger.
            press(h, Key::Escape);
            press(h, Key::Period);
            let show = h.get_by_label("Show full change").rect();
            assert!(crate::common::view(h).contains_rect(show), "{show:?}");
            if screen == "change-expanded" {
                click(h, Role::Button, "Show full change");
                h.get_by_label("Show less");
            }
        }
        "comment-box" => {
            let view = crate::common::view(h);
            if !view.contains(crate::common::pos(h, "south gate")) {
                scroll_to(h, "south gate", view.top() + 48.0);
            }
            select(h, "south gate");
            press(h, Key::C);
            type_text(h, "Which gate should we use if the boardwalk is closed?");
            assert!(view.contains_rect(h.get_by_role(Role::MultilineTextInput).rect()));
        }
        "comment-saved" => {
            select(h, "red-winged blackbird");
            press(h, Key::C);
            type_text(h, "Describe its call for a first-time visitor.");
            click(h, Role::Button, "Save");
        }
        "draft-conflict"
        | "reload-confirmation"
        | "draft-recovered"
        | "draft-copied"
        | "draft-second-conflict" => {
            click(h, Role::Button, "Add document comment");
            type_text(h, "Include the tide chart for this visit.");
            std::fs::write(doc, format!("{FIELD_GUIDE}\nNew field notes.\n")).unwrap();
            crate::common::until_shows(h, "Reload from disk");
            command(h, Key::Enter);
            if screen != "draft-conflict" {
                click(h, Role::Button, "Reload from disk");
            }
            if !matches!(screen, "draft-conflict" | "reload-confirmation") {
                click(h, Role::Button, "Reload and keep copy");
            }
            if screen == "draft-copied" {
                click(h, Role::Button, "Copy previous draft");
            } else if screen == "draft-second-conflict" {
                click(h, Role::Button, "Add document comment");
                type_text(h, "Check the dates too.");
                std::fs::write(doc, format!("{FIELD_GUIDE}\nRevised notes.\n")).unwrap();
                crate::common::until_shows(h, "Reload from disk");
                command(h, Key::Enter);
            }
        }
        "table-note" | "whole-table" | "quote-note" => {
            scroll_to(h, "## Survey sites", 130.0);
            let (passage, prefix, note) = match screen {
                "table-note" => (
                    "Old pump",
                    "`Old pump`: ",
                    "Is this still the best landmark for new volunteers?",
                ),
                "whole-table" => (
                    "Old pump | Midmorning",
                    "",
                    "Could we add a column for walking time?",
                ),
                _ => (
                    "Five egrets",
                    "",
                    "Can we identify the species from the survey photos?",
                ),
            };
            select(h, passage);
            press(h, Key::C);
            type_text(h, note);
            command(h, Key::Enter);
            h.get_by_label(&format!("Select comment: {prefix}{note}"));
        }
        "focus" => {
            let needle = "Listen for a minute";
            let view = crate::common::view(h);
            if !view.contains(crate::common::pos(h, needle)) {
                scroll_to(h, needle, view.center().y);
            }
            crate::common::click_text(h, needle);
            press(h, Key::F);
            press(h, Key::ArrowDown);
            assert!(crate::common::current(h).starts_with(needle));
        }
        "invalid-pattern" => {
            command(h, Key::E);
            command(h, Key::F);
            click(h, Role::Button, "Regular expression");
            click(h, Role::TextInput, "Find");
            type_text(h, "review (");
        }
        "edit" | "edit-find" => {
            command(h, Key::E);
            if screen == "edit-find" {
                command(h, Key::F);
            }
        }
        "view-menu" => click(h, Role::ComboBox, "Suggestion view: Changes"),
        "approval-questions" | "approval-receipt" | "approved" => {
            waiting = Some(wait_for_review(h, doc));
            click(h, Role::Button, "Approve…");
            if screen != "approval-questions" {
                click(h, Role::Button, "Approve");
            }
            if screen == "approved" {
                click(h, Role::Button, "Done");
            }
        }
        "send-feedback" | "send-feedback-waiting" => {
            click(h, Role::Button, "Send feedback");
            if screen == "send-feedback-waiting" {
                waiting = Some(wait_for_review(h, doc));
            }
        }
        "copy-path" => click(h, Role::Button, "Copy path"),
        "documents-sheet" => {
            if h.ctx.content_rect().width() < SIDEBAR_DOCK_WIDTH {
                click(h, Role::Button, "Documents");
            }
        }
        "shortcut-help" | "filtered-help" => {
            click(h, Role::Button, "Keyboard shortcuts");
            click(h, Role::Switch, "Show key hints");
            press(h, Key::Escape);
            press(h, Key::Questionmark);
            if screen == "filtered-help" {
                type_text(h, "comment");
            }
        }
        "lists" => scroll_to(h, "### Packing list", 260.0),
        "tables" => scroll_to(h, "## Survey sites", 260.0),
        "alerts" => scroll_to(h, "The north trail", 120.0),
        "diagrams" => {
            scroll_to(h, "## Review process", 120.0);
            let flowchart = h
                .query_all_by_role(Role::Image)
                .next()
                .expect("a diagram is in view");
            h.hover_at(flowchart.rect().center());
        }
        "diagram-source" => {
            scroll_to(h, "A reviewer sends", 120.0);
            let sequence = h
                .get_by_role_and_label(Role::Image, "Sending a review to a waiting agent")
                .rect();
            h.hover_at(sequence.center());
            settle(h);
            h.query_all_by_role_and_label(Role::Button, "Show source")
                .find(|n| (n.rect().top() - sequence.top()).abs() < 16.0)
                .expect("the sequence diagram's control shows")
                .click();
        }
        "diagram-error" => scroll_to(h, "Incomplete diagrams", 120.0),
        "review-find" => {
            command(h, Key::F);
            type_text(h, "survey");
            for _ in 0..2 {
                press(h, Key::Enter);
            }
        }
        "proposed" => choose_view(h, "Changes", "Proposed result"),
        "rail" => {
            scroll_to(h, "Each survey", 120.0);
            h.get_by_label_contains("Select comment: The date").click();
        }
        "questions" => {
            scroll_to(h, "### From the field log", 120.0);
            select(h, "the same flock");
            press(h, Key::C);
            type_text(h, "How did you avoid counting it twice?");
            click(h, Role::Button, "Question");
        }
        "hyperlegible-review" | "hyperlegible-edit" => {
            click(h, Role::Button, "Appearance");
            click(h, Role::Button, "Hyperlegible");
            press(h, Key::Escape);
            scroll_to(h, "## Writing field notes", 120.0);
            if screen == "hyperlegible-edit" {
                command(h, Key::E);
            }
        }
        _ => panic!("unknown screen {screen}"),
    }
    settle(h);
    h.render().unwrap().save(path).unwrap();
    drop(waiting);
    match screen {
        "edit" => command(h, Key::E),
        "selection-menu"
        | "view-menu"
        | "send-feedback"
        | "send-feedback-waiting"
        | "copy-path"
        | "documents-sheet"
        | "review-find"
        | "questions" => press(h, Key::Escape),
        _ => {}
    }
}

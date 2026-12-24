//! Desktop Review tasks: a gesture on a parser marker saves exactly one change.
use crate::common::{
    choose_view, click, click_at, command, current, current_rect, drag_between, open, pos, press,
    press_with, select, settle, type_text, until, wheel,
};
use egui::{
    Key, Modifiers,
    accesskit::{Role, Toggled},
    vec2,
};
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn tapping_the_box_saves_once_and_selecting_the_words_does_not_toggle_again() {
    let source = "Packing\r\n\r\n1. [ ] Gate key\r\n2. [X] Batteries\r\n";
    let mut s = open("packing.md", source);
    let changed = source.replace("[ ]", "[x]");
    let gate = s.get_by_role_and_label(Role::CheckBox, "Gate key");
    let start = gate.rect();
    assert_eq!(gate.accesskit_node().toggled(), Some(Toggled::False));
    assert!(!gate.accesskit_node().is_disabled());
    click_at(&mut s, start.center());
    assert_eq!(s.file(), changed);
    assert_eq!(current(&s), "Gate key");
    let gate = s.get_by_role_and_label(Role::CheckBox, "Gate key");
    assert_eq!(gate.rect(), start);
    assert_eq!(gate.accesskit_node().toggled(), Some(Toggled::True));
    s.get_by_role_and_label(Role::Status, "Checked · saved");
    s.get_by_role_and_label(Role::Button, "Undo");
    select(&mut s, "Gate key");
    s.get_by_role_and_label(Role::Toolbar, "Selection menu");
    assert_eq!(s.file(), changed);
    command(&mut s, Key::Z);
    assert_eq!(s.file(), source);

    click(&mut s, Role::CheckBox, "Batteries");
    assert_eq!(s.file(), source.replace("[X]", "[ ]"));
    click(&mut s, Role::Button, "Undo");
    assert_eq!(s.file(), source);
}

#[test]
fn only_the_marked_task_changes_in_duplicate_nested_and_wrapped_lists() {
    let long = "Get batteries for the recorder. ".repeat(6);
    let source =
        format!("Intro\n\n- [X] Same\n  - [ ] Same\n- [ ] {long}\n\n```md\n- [ ] inert\n```\n");
    let mut s = open("lists.md", &source);
    assert_eq!(
        s.query_all_by_role_and_label(Role::CheckBox, "Same")
            .count(),
        2
    );
    assert_eq!(s.query_all_by_role(Role::CheckBox).count(), 3);
    press_with(&mut s, Modifiers::SHIFT, Key::T);
    assert_eq!(s.file(), source);
    press(&mut s, Key::J);
    press_with(&mut s, Modifiers::SHIFT, Key::T);
    assert_eq!(s.file(), source.replacen("[X]", "[ ]", 1));
    command(&mut s, Key::Z);
    press(&mut s, Key::J);
    press_with(&mut s, Modifiers::SHIFT, Key::T);
    assert_eq!(s.file(), source.replacen("[ ]", "[x]", 1));
    command(&mut s, Key::Z);
    press(&mut s, Key::J);
    press(&mut s, Key::F);
    press(&mut s, Key::ArrowDown);
    let mark = current_rect(&s);
    assert!(mark.height() > 45.0);
    press_with(&mut s, Modifiers::SHIFT, Key::T);
    assert_eq!(s.file(), source.replace("[ ] Get", "[x] Get"));
    assert_eq!(current_rect(&s), mark);
    press_with(&mut s, Modifiers::SHIFT, Key::T);
    assert_eq!(s.file(), source);
}

#[test]
fn a_press_is_cancelled_by_drag_scroll_resize_or_reload() {
    let source = "- [ ] Gate key\n";
    let mut s = open("packing.md", source);
    let at = s.get_by_role(Role::CheckBox).rect().center();
    let word = pos(&mut s, "Gate key");
    drag_between(&mut s, at, word);
    drag_between(&mut s, word, at);
    assert_eq!(s.file(), source);
    s.drag_at(at);
    s.step();
    s.event(wheel(1.0));
    s.step();
    s.drop_at(at);
    settle(&mut s);
    assert_eq!(s.file(), source);
    s.drag_at(at);
    s.step();
    s.set_size(vec2(960.0, 520.0));
    settle(&mut s);
    let at = s.get_by_role(Role::CheckBox).rect().center();
    s.drop_at(at);
    settle(&mut s);
    assert_eq!(s.file(), source);
    s.drag_at(at);
    s.step();
    let other = "- [ ] New task\n";
    std::fs::write(&s.path, other).unwrap();
    until(&mut s, "New task", |h| {
        h.query_by_role_and_label(Role::CheckBox, "New task")
            .is_some()
    });
    s.drop_at(at);
    settle(&mut s);
    s.assert_unwritten(other);
}

#[test]
fn focused_space_and_the_task_menu_use_their_own_box() {
    let source = "- [ ] First\n- [ ] Second\n";
    let mut s = open("menu.md", source);
    s.get_by_role_and_label(Role::CheckBox, "Second").focus();
    settle(&mut s);
    press(&mut s, Key::Space);
    assert_eq!(s.file(), "- [ ] First\n- [x] Second\n");
    s.get_by_role_and_label(Role::CheckBox, "First")
        .click_secondary();
    settle(&mut s);
    click(&mut s, Role::MenuItem, "Check task");
    assert_eq!(s.file(), "- [x] First\n- [x] Second\n");
    press_with(&mut s, Modifiers::SHIFT, Key::F10);
    click(&mut s, Role::MenuItem, "Uncheck task");
    assert_eq!(s.file(), "- [ ] First\n- [x] Second\n");
}

#[test]
fn previews_drafts_and_repeated_shortcuts_never_write_tasks() {
    let source = "- [ ] Gate key\n\n{++New++}\n";
    let mut s = open("packing.md", source);
    for view in ["Original", "Proposed result"] {
        choose_view(&mut s, "Changes", view);
        let task = s.get_by_role(Role::CheckBox);
        assert!(task.accesskit_node().is_disabled());
        let at = task.rect().center();
        click_at(&mut s, at);
        press_with(&mut s, Modifiers::SHIFT, Key::T);
        assert_eq!(s.file(), source);
        click(&mut s, Role::Button, "Return to Review");
    }
    s.key_down_modifiers(Modifiers::SHIFT, Key::T);
    settle(&mut s);
    s.key_down_modifiers(Modifiers::SHIFT, Key::T);
    s.key_up_modifiers(Modifiers::SHIFT, Key::T);
    settle(&mut s);
    assert_eq!(s.file(), source.replace("[ ]", "[x]"));
    command(&mut s, Key::Z);
    assert_eq!(s.file(), source);
    press(&mut s, Key::C);
    type_text(&mut s, "Unsaved");
    let task = s.get_by_role(Role::CheckBox);
    assert!(task.accesskit_node().is_disabled());
    let at = task.rect().center();
    click_at(&mut s, at);
    assert_eq!(
        s.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("Unsaved")
    );
    s.assert_unwritten(source);
}

#[test]
fn a_suggested_marker_directs_the_reader_to_its_thread() {
    let source = "- {++[ ]++} Gate key\n";
    let mut s = open("packing.md", source);
    let task = s.get_by_role(Role::CheckBox);
    assert!(task.accesskit_node().is_disabled());
    let at = task.rect().center();
    click_at(&mut s, at);
    s.get_by_role_and_label(Role::Button, "Accept suggestion");
    assert!(
        s.query_all_by_role(Role::Button)
            .any(|n| n.accesskit_node().toggled() == Some(Toggled::True)
                && crate::common::name(&n).starts_with("Select comment"))
    );
    s.assert_unwritten(source);
}

#[test]
fn a_failed_task_save_stays_unchecked_and_has_no_undo_button() {
    let source = "- [ ] Gate key\n";
    let mut s = open("packing.md", source);
    if !crate::common::refuse_writes(&s.path) {
        return;
    }
    click(&mut s, Role::CheckBox, "Gate key");
    s.get_by_role(Role::Alert);
    assert_eq!(
        s.get_by_role(Role::CheckBox).accesskit_node().toggled(),
        Some(Toggled::False)
    );
    assert!(s.query_by_role_and_label(Role::Button, "Undo").is_none());
    s.assert_unwritten(source);
}

#[test]
fn a_mouse_toggle_in_reading_focus_does_not_scroll_the_page() {
    let source = "- [ ] First\n- [ ] Second\n- [ ] Third\n";
    let mut s = open("focus.md", source);
    press(&mut s, Key::F);
    let before = s.get_by_role_and_label(Role::CheckBox, "Third").rect();
    click(&mut s, Role::CheckBox, "Third");
    assert_eq!(current(&s), "Third");
    assert_eq!(s.file(), source.replace("[ ] Third", "[x] Third"));
    assert_eq!(
        s.get_by_role_and_label(Role::CheckBox, "Third").rect(),
        before
    );
    command(&mut s, Key::Z);
    assert_eq!(
        s.get_by_role_and_label(Role::CheckBox, "Third").rect(),
        before
    );
}

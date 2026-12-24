//! Saving from the window: autosave and its failure, Cmd+S, mode switches that leave bytes
//! alone, and the choices offered when the file changes on disk under a draft.
use crate::common::{
    click, click_text, command, copied, current, current_rect, edit_at, editor_text,
    key_into_next_frame, mode, name, open, pass_minimized, press, refuse_writes, scroll_to, settle,
    type_text, until, until_shows, view, word_count_name,
};
use egui::{Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::Queryable;
use readback_gui::{document::AUTOSAVE_AFTER, open_documents::Mode, shortcuts};

/// An agent can edit on both sides of the visible passage in one write.
/// Keeping the old scroll offset would leave that passage off screen.
#[test]
fn external_edits_around_a_passage_keep_it_in_place() {
    let intro = "Before.\n\n".repeat(28);
    let source = format!("{intro}Still reading.\n\n{}", "After.\n\n".repeat(24));
    let mut s = open("reload.md", &source);
    let middle = view(&s).center().y;
    scroll_to(&mut s, intro.len(), middle);
    click_text(&mut s, "Still reading");
    let before = current_rect(&s);
    let count = word_count_name(&s);
    let outside = format!("{}{source}Closing thought.", "Inserted.\n\n".repeat(28));
    std::fs::write(&s.path, outside).unwrap();
    until(&mut s, "the new word count", |h| {
        word_count_name(h) != count
    });
    settle(&mut s);
    assert_eq!(current(&s), "Still reading.");
    assert_eq!(current_rect(&s), before);
}

#[test]
fn switching_modes_leaves_literal_critic_markup_untouched() {
    let original = "---\ntitle: Literal\n---\n\n# Round Trip\n\nInline: `{==not a comment==}`.\n\n```md\n{>>not feedback<<}\n{++not a suggestion++}\n```\n";
    let mut s = open("roundtrip.md", original);
    for _ in 0..2 {
        command(&mut s, Key::E);
    }
    assert_eq!(mode(&s), Mode::Review);
    s.assert_unwritten(original);
}

#[test]
fn edits_autosave_and_cmd_s_saves_at_once() {
    let mut s = open("save.md", "# Save\n\nBody.\n");
    edit_at(&mut s, 13);
    type_text(&mut s, " Typed");
    s.until_file("# Save\n\nBody. Typed\n");

    type_text(&mut s, " again");
    command(&mut s, Key::S);
    assert_eq!(
        s.file(),
        "# Save\n\nBody. Typed again\n",
        "saved without waiting"
    );

    // Minimized straight after typing, the window draws nothing, and still autosaves.
    type_text(&mut s, " and minimized");
    pass_minimized(&mut s, AUTOSAVE_AFTER.as_secs_f32() + 0.1);
    assert_eq!(s.file(), "# Save\n\nBody. Typed again and minimized\n");
}

/// The cause and retry shortcut are visible without hovering. Retrying
/// after the problem is fixed saves the original edits and clears the alert.
#[test]
fn a_failed_autosave_is_announced_with_its_reason() {
    let source = "# Save\n\nOriginal.\n";
    let mut s = open("failed-save.md", source);
    let permissions = std::fs::metadata(&s.path).unwrap().permissions();
    if !refuse_writes(&s.path) {
        return;
    }
    let reason = std::fs::OpenOptions::new()
        .write(true)
        .open(&s.path)
        .unwrap_err()
        .to_string();
    edit_at(&mut s, source.len());
    type_text(&mut s, "Local change.");
    until(&mut s, "Save failed", |h| {
        h.query_by_role_and_label(Role::Status, "Save failed")
            .is_some()
    });
    let alert = name(&s.get_by_role(Role::Alert));
    assert!(alert.contains(&reason) && alert.contains(&shortcuts::label(&shortcuts::SAVE)));
    assert_eq!(s.file(), source);
    std::fs::set_permissions(&s.path, permissions).unwrap();
    command(&mut s, Key::S);
    assert_eq!(s.file(), format!("{source}Local change."));
    assert!(s.query_by_role(Role::Alert).is_none());
    assert!(
        s.query_all_by_role(Role::Status)
            .any(|node| name(&node).contains("saved"))
    );
}

#[test]
fn a_change_on_disk_under_a_draft_waits_for_the_reviewers_choice() {
    let mut s = open("conflict.md", "# Conflict\n\nOriginal body.\n");
    edit_at(&mut s, 28);
    // The file changes before autosave is due: either the file event or the conditional
    // save finds it, and neither writes the draft.
    type_text(&mut s, "\nLocal body.\n");
    let outside = "# Conflict\n\nExternal body.\n";
    std::fs::write(&s.path, outside).unwrap();
    until_shows(&mut s, "Reload from disk");
    assert_eq!(s.file(), outside);
    click(&mut s, Role::Button, "Keep editing with autosave paused");
    s.get_by_role_and_label(Role::Status, "Autosave paused");
    edit_at(&mut s, 28);
    type_text(&mut s, "Still local.\n");
    s.assert_unwritten(outside);

    click(&mut s, Role::Button, "Overwrite disk file");
    assert!(s.file().contains("Still local."));
    assert!(editor_text(&mut s).contains("Still local."));
    assert!(s.query_by_label("Overwrite disk file").is_none());
    // The next save is conditional again, on the version just written.
    edit_at(&mut s, 0);
    type_text(&mut s, "Next. ");
    let saved = editor_text(&mut s);
    s.until_file(&saved);

    // Reloading takes the file and ends Review's history, and says so.
    type_text(&mut s, "Dropped. ");
    let outside = "# Conflict\n\nSecond outside body.\n";
    std::fs::write(&s.path, outside).unwrap();
    until_shows(&mut s, "Reload from disk");
    let local = editor_text(&mut s);
    click(&mut s, Role::Button, "Reload from disk");
    click(&mut s, Role::Button, "Reload and keep copy");
    assert_eq!(editor_text(&mut s), outside);
    s.get_by_label("Copy local Markdown").click();
    assert_eq!(copied(&mut s), [local]);
    command(&mut s, Key::E);
    command(&mut s, Key::Z);
    let alert = name(&s.get_by_role(Role::Alert));
    assert!(alert.contains("reloading"), "{alert}");
    assert_eq!(s.file(), outside);
}

#[test]
fn a_narrow_conflict_shows_the_failed_save_and_recovery_controls() {
    let mut s = open("field-guide.md", "Original.\n");
    s.set_size(readback_gui::theme::WINDOW_MIN);
    settle(&mut s);
    click(&mut s, Role::Button, "Add document comment");
    type_text(&mut s, "Include the tide chart for this visit.");
    std::fs::write(&s.path, "Outside.\n").unwrap();
    until_shows(&mut s, "Reload from disk");
    command(&mut s, Key::Enter);
    s.get_by_role_and_label(Role::Status, "File changed on disk");
    assert_eq!(s.query_all_by_label("File changed on disk").count(), 1);
    let screen = s.ctx.content_rect();
    for label in ["Send feedback", "Copy unsaved draft", "Overwrite disk file"] {
        let rect = s.get_by_label(label).rect();
        assert!(
            screen.contains_rect(rect),
            "{label} at {rect:?} in {screen:?}"
        );
    }
    for rect in [
        s.output().platform_output.ime.as_ref().unwrap().cursor_rect,
        s.get_by_label("Save").rect(),
        s.get_by_role(Role::Alert).rect(),
    ] {
        assert!(view(&s).contains_rect(rect), "{rect:?} in {:?}", view(&s));
    }
    s.assert_unwritten("Outside.\n");

    // A second conflict leaves less room because the first copy is still available.
    click(&mut s, Role::Button, "Reload from disk");
    click(&mut s, Role::Button, "Reload and keep copy");
    click(&mut s, Role::Button, "Add document comment");
    type_text(&mut s, "Check the dates too.");
    std::fs::write(&s.path, "Revised.\n").unwrap();
    until_shows(&mut s, "Reload from disk");
    command(&mut s, Key::Enter);
    let alert = s.get_by_role(Role::Alert).rect();
    assert!(view(&s).contains_rect(alert), "{alert:?} in {:?}", view(&s));
    assert!(view(&s).contains_rect(s.get_by_label("Save").rect()));
    let caret = s.output().platform_output.ime.as_ref().unwrap().cursor_rect;
    assert!(view(&s).contains_rect(caret), "{caret:?} in {:?}", view(&s));
    s.get_by_label("Copy unsaved draft");
    s.get_by_label("Copy previous draft").click();
    assert_eq!(copied(&mut s), ["Include the tide chart for this visit."]);
    s.assert_unwritten("Revised.\n");
}

#[test]
fn a_conflict_keeps_feedback_editable_until_a_deliberate_reload() {
    let mut s = open("conflict.md", "Original.\n");
    click(&mut s, Role::Button, "Add document comment");
    let text = "Check the budget. 日本語 🌊 سلام\nPlease include travel, materials, and equipment costs in the total for each site visit.";
    type_text(&mut s, text);
    let outside = "Other writer.\n";
    std::fs::write(&s.path, outside).unwrap();
    until_shows(&mut s, "Reload from disk");
    press(&mut s, Key::ArrowLeft);
    for key in [Key::Enter, Key::S, Key::E] {
        command(&mut s, key);
        assert_eq!(mode(&s), Mode::Review);
        assert_eq!(
            s.get_by_role(Role::MultilineTextInput).value().as_deref(),
            Some(text)
        );
        assert!(s.query_by_label("Waiting on agent").is_none());
        assert!(s.query_by_label("Send feedback · 1").is_none());
        assert_eq!(s.file(), outside);
    }
    let overwrite = s.get_by_label("Overwrite disk file").rect();
    s.get_by_label("Copy unsaved draft").click();
    assert_eq!(copied(&mut s), [text]);
    s.get_by_role_and_label(Role::Button, "Copied");
    assert_eq!(s.get_by_label("Overwrite disk file").rect(), overwrite);
    click(&mut s, Role::Button, "Reload from disk");
    s.get_by_role_and_label(Role::AlertDialog, "Reload from disk?");
    press(&mut s, Key::Escape);
    assert!(s.get_by_role(Role::MultilineTextInput).is_focused());
    type_text(&mut s, " today");
    let edited = text.replace("visit.", "visit today.");
    assert_eq!(
        s.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some(edited.as_str())
    );
    s.get_by_label("Copy unsaved draft");
    click(&mut s, Role::Button, "Reload from disk");
    click(&mut s, Role::Button, "Reload and keep copy");
    assert!(s.query_by_role(Role::MultilineTextInput).is_none());
    let discard = s.get_by_label("Discard copy").rect();
    s.get_by_label("Copy previous draft").click();
    assert_eq!(copied(&mut s), [edited]);
    s.get_by_role_and_label(Role::Button, "Copied");
    s.get_by_role_and_label(Role::Status, "Kept until you close this tab.");
    assert_eq!(s.get_by_label("Discard copy").rect(), discard);
    click(&mut s, Role::Button, "Discard copy");
    assert!(s.query_by_label("Discard copy").is_none());
    s.assert_unwritten(outside);
}

#[test]
fn a_failed_reply_can_be_retried_without_duplicating_it() {
    let source = "{==Claim==}{>>Check<<}\n";
    let mut s = open("retry.md", source);
    let permissions = std::fs::metadata(&s.path).unwrap().permissions();
    if !refuse_writes(&s.path) {
        return;
    }
    click(&mut s, Role::Button, "Select comment: Check");
    click(&mut s, Role::Button, "Reply (r)");
    type_text(&mut s, "A reply.");
    command(&mut s, Key::Enter);
    assert_eq!(
        s.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("A reply.")
    );
    assert_eq!(s.file(), source);
    std::fs::set_permissions(&s.path, permissions).unwrap();
    for _ in 0..10 {
        key_into_next_frame(&mut s, Modifiers::COMMAND, Key::S);
    }
    settle(&mut s);
    assert_eq!(s.file(), "{==Claim==}{>>Check<<}{>>A reply.<<}\n");
    assert!(s.query_by_role(Role::MultilineTextInput).is_none());
}

/// A comment draft open in view is written against the text on screen, so a change on
/// disk waits for the reviewer's choice rather than drop the draft.
#[test]
fn a_change_on_disk_under_a_comment_draft_waits_for_the_reviewers_choice() {
    let mut s = open("comment.md", "{==Claim==}{>>Check<<}\n");
    click(&mut s, Role::Button, "Select comment: Check");
    click(&mut s, Role::Button, "Reply (r)");
    type_text(&mut s, "A reply.");
    let outside = "{==Claim==}{>>Check<<}\n\nOutside.\n";
    std::fs::write(&s.path, outside).unwrap();
    until_shows(&mut s, "Reload from disk");
    click(&mut s, Role::Button, "Keep editing with autosave paused");
    assert_eq!(
        s.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("A reply.")
    );
    s.assert_unwritten(outside);

    click(&mut s, Role::Button, "Overwrite disk file");
    assert!(s.file().contains("A reply."));
    assert!(!s.file().contains("Outside."));
}

#[test]
fn failed_disk_choices_report_errors_and_keep_reconciliation_available() {
    let mut s = open("failed-choices.md", "# Original\n");
    edit_at(&mut s, 0);
    type_text(&mut s, "Local. ");
    std::fs::remove_file(&s.path).unwrap();
    // A directory cannot be read as Markdown or replaced by a file, even as root.
    std::fs::create_dir(&s.path).unwrap();
    until_shows(&mut s, "Reload from disk");
    for (action, expected) in [
        ("Reload from disk", "Could not reload"),
        ("Overwrite disk file", "Could not overwrite"),
    ] {
        s.get_by_label(action).click();
        if action == "Reload from disk" {
            settle(&mut s);
            s.get_by_label("Reload and keep copy").click();
        }
        until(&mut s, "an actionable failure", |h| {
            h.query_by_role(Role::Alert)
                .is_some_and(|alert| name(&alert).contains(expected))
        });
        s.get_by_label("Reload from disk");
        s.get_by_label("Overwrite disk file");
        s.get_by_label("Keep editing with autosave paused");
    }
    std::fs::remove_dir(&s.path).unwrap();
    std::fs::write(&s.path, "# External\n").unwrap();
    s.assert_unwritten("# External\n");
}

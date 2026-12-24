//! Several documents in one window: switching tabs by key and from the list, telling apart
//! files that share a name, links to sibling documents, and closes that wait for drafts to
//! save.
use crate::common::{
    Fixture, Harness, active, answer_open_dialog, click, close_minimized, close_window, closes,
    command, command_to_window, copied, current, current_rect, edit_at, exit_unasked, find_block,
    hides_on_close, in_view, mode, open, pass_while_hidden, press, press_with, read, refuse_writes,
    reopen, request_open, settle, shows, tabs, type_text, until, until_shows, until_window,
    wait_for_review, window, window_sized,
};
use egui::{Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use readback_backend::reviews::ReviewOutcome;
use readback_gui::open_documents::Mode;
use std::os::unix::fs::PermissionsExt;

/// Leave the field idle long enough for egui to checkpoint its Undo history.
fn checkpoint_undo(h: &mut Harness) {
    h.run_steps(65);
}

#[test]
fn undo_in_a_fresh_composer_cannot_import_another_draft() {
    for reply in [false, true] {
        let fixture = Fixture::new();
        let source = "{==Claim==}{>>Check<<}\n";
        let docs = [
            fixture.doc("first.md", source),
            fixture.doc("second.md", source),
        ];
        let mut h = window(&fixture, &docs);
        let start = |h: &mut Harness| {
            if reply {
                click(h, Role::Button, "Select comment: Check");
                click(h, Role::Button, "Reply (r)");
            } else {
                click(h, Role::Button, "Add document comment");
            }
        };
        start(&mut h);
        type_text(&mut h, "Private note");
        checkpoint_undo(&mut h);
        command(&mut h, Key::Enter);
        assert!(read(&docs[1]).contains("Private note"));
        command(&mut h, Key::Num1);
        start(&mut h);
        command(&mut h, Key::Z);
        let empty = |h: &Harness| {
            assert_eq!(
                h.get_by_role(Role::MultilineTextInput)
                    .value()
                    .unwrap_or_default(),
                ""
            );
        };
        empty(&h);
        type_text(&mut h, "Local note");
        command(&mut h, Key::Z);
        empty(&h);
        type_text(&mut h, "Cancelled note");
        checkpoint_undo(&mut h);
        press(&mut h, Key::Escape);
        start(&mut h);
        command(&mut h, Key::Z);
        empty(&h);
        command(&mut h, Key::Enter);
        assert_eq!(read(&docs[0]), source);
    }
}

#[test]
fn switching_tabs_preserves_separate_undo_histories_for_open_replies() {
    let fixture = Fixture::new();
    let source = "{==Claim==}{>>Check<<}\n";
    let docs = [fixture.doc("one.md", source), fixture.doc("two.md", source)];
    let mut h = window(&fixture, &docs);
    let drafts = [(Key::Num1, "First"), (Key::Num2, "Second")];
    for (key, text) in drafts {
        command(&mut h, key);
        click(&mut h, Role::Button, "Select comment: Check");
        click(&mut h, Role::Button, "Reply (r)");
        type_text(&mut h, text);
        checkpoint_undo(&mut h);
        type_text(&mut h, " draft");
    }
    for (key, text) in drafts {
        command(&mut h, key);
        let field = h.get_by_role(Role::MultilineTextInput);
        assert_eq!(field.value(), Some(format!("{text} draft")));
        field.focus();
        settle(&mut h);
        command(&mut h, Key::Z);
        assert_eq!(
            h.get_by_role(Role::MultilineTextInput).value().as_deref(),
            Some(text)
        );
    }
    for doc in docs {
        assert_eq!(read(&doc), source);
    }
}

#[test]
fn a_reload_copy_stays_in_its_tab_and_survives_a_failed_reload() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("one.md", "One.\n"),
        fixture.doc("two.md", "Two.\n"),
    ];
    let mut h = window(&fixture, &docs);
    click(&mut h, Role::Button, "Add document comment");
    type_text(&mut h, "Only for two.");
    std::fs::write(&docs[1], "Revised.\n").unwrap();
    until_shows(&mut h, "Reload from disk");
    click(&mut h, Role::Button, "Reload from disk");
    click(&mut h, Role::Button, "Reload and keep copy");
    command(&mut h, Key::Num1);
    assert!(h.query_by_label("Copy previous draft").is_none());
    command(&mut h, Key::Num2);
    click(&mut h, Role::Button, "Add document comment");
    type_text(&mut h, "New draft.");
    std::fs::remove_file(&docs[1]).unwrap();
    until_shows(&mut h, "Reload from disk");
    click(&mut h, Role::Button, "Reload from disk");
    h.get_by_label("This will replace the previous local copy.");
    click(&mut h, Role::Button, "Reload and keep copy");
    assert_eq!(
        h.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("New draft.")
    );
    h.get_by_label("Copy previous draft").click();
    assert_eq!(copied(&mut h), ["Only for two."]);
    assert!(!docs[1].exists());
}

#[test]
fn tabs_switch_by_key_and_from_the_list_and_closing_saves_the_draft() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("one.md", "One.\n"),
        fixture.doc("two.md", "Two.\n"),
        fixture.doc("three.md", "Three.\n"),
    ];
    let mut harness = window(&fixture, &docs);
    assert_eq!(active(&harness), "three.md");
    command(&mut harness, Key::Num1);
    assert_eq!(active(&harness), "one.md");
    press_with(&mut harness, Modifiers::CTRL, Key::Tab);
    assert_eq!(active(&harness), "two.md");
    press_with(
        &mut harness,
        Modifiers::COMMAND | Modifiers::SHIFT,
        Key::OpenBracket,
    );
    assert_eq!(active(&harness), "one.md");
    command(&mut harness, Key::Num9);
    assert_eq!(active(&harness), "three.md", "Cmd+9 picks the last tab");
    click(&mut harness, Role::Tab, "two.md");
    assert_eq!(active(&harness), "two.md");

    // The source editor has the keys, yet Ctrl+Tab and Ctrl+Shift+Tab still switch tabs.
    edit_at(&mut harness, 4);
    press_with(&mut harness, Modifiers::CTRL, Key::Tab);
    assert_eq!(active(&harness), "three.md");
    press_with(&mut harness, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert_eq!(active(&harness), "two.md");

    // Closing before autosave is due still writes what was typed.
    edit_at(&mut harness, 4);
    type_text(&mut harness, " Typed.");
    command(&mut harness, Key::W);
    assert_eq!(read(&docs[1]), "Two. Typed.\n");
    assert!(harness.query_by_label("Close two.md").is_none());
    assert_eq!(active(&harness), "three.md", "the next tab takes over");

    // The order and active tab survive a relaunch; a deleted document is dropped.
    drop(harness);
    let harness = window(&fixture, &[]);
    assert_eq!(tabs(&harness), ["one.md", "three.md"]);
    assert_eq!(active(&harness), "three.md");
    drop(harness);
    std::fs::remove_file(&docs[2]).unwrap();
    let harness = window(&fixture, &[]);
    assert_eq!(tabs(&harness), ["one.md"]);
    assert_eq!(active(&harness), "one.md");
}

#[test]
fn a_narrow_window_overlays_the_documents_and_closes_them_on_a_choice_or_escape() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("one.md", "One.\n"),
        fixture.doc("two.md", "Two.\n"),
    ];
    let mut harness = window_sized(&fixture, &docs, egui::vec2(1280.0, 860.0), false);
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "one.md")
            .is_none()
    );
    click(&mut harness, Role::Button, "Documents");
    click(&mut harness, Role::Tab, "one.md");
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "two.md")
            .is_none()
    );
    // The header names the chosen document.
    harness.get_by_role_and_label(Role::Label, "one.md");

    click(&mut harness, Role::Button, "Documents");
    press(&mut harness, Key::Escape);
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "two.md")
            .is_none()
    );
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Documents")
            .is_focused()
    );

    click(&mut harness, Role::Button, "Documents");
    click(&mut harness, Role::Button, "Hide documents");
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, "two.md")
            .is_none()
    );
    // The list of recent files replaces the Documents sheet. Cancelling it
    // must leave the open document in charge of the window's keys.
    command(&mut harness, Key::W);
    click(&mut harness, Role::Button, "Documents");
    click(&mut harness, Role::Button, "Recent");
    harness.get_by_role_and_label(Role::Dialog, "Recent documents");
    press(&mut harness, Key::Escape);
    assert!(harness.query_by_role(Role::Dialog).is_none());
    press(&mut harness, Key::C);
    harness.get_by_role(Role::MultilineTextInput);
}

/// While a dialog is open, the window's keys leave the documents behind it alone.
#[test]
fn a_dialog_keeps_tab_and_document_keys_from_the_documents_behind_it() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("one.md", "One.\n"),
        fixture.doc("two.md", "Two.\n"),
    ];
    let mut harness = window(&fixture, &docs);
    click(&mut harness, Role::Button, "Keyboard shortcuts");
    harness.get_by_role(Role::Dialog);

    command(&mut harness, Key::Num1);
    press_with(&mut harness, Modifiers::CTRL, Key::Tab);
    command(&mut harness, Key::E);
    command(&mut harness, Key::W);
    harness.get_by_role(Role::Dialog);
    assert_eq!(tabs(&harness), ["one.md", "two.md"]);
    assert_eq!(active(&harness), "two.md");
    assert_eq!(mode(&harness), Mode::Review);

    press(&mut harness, Key::Escape);
    assert!(harness.query_by_role(Role::Dialog).is_none());
    command(&mut harness, Key::Num1);
    assert_eq!(active(&harness), "one.md");
}

#[test]
fn documents_that_share_a_name_show_their_folders() {
    let fixture = Fixture::new();
    let docs: Vec<_> = ["drafts", "final"]
        .iter()
        .map(|folder| {
            std::fs::create_dir(fixture.dir.path().join(folder)).unwrap();
            fixture.doc(&format!("{folder}/notes.md"), "Notes.\n")
        })
        .collect();
    let harness = window(&fixture, &docs);
    harness.get_by_role_and_label(Role::Tab, "notes.md — drafts");
    harness.get_by_role_and_label(Role::Button, "Close notes.md — final");
}

/// Edit the active document, then change its file before autosave, so its save is blocked.
/// Autosave can reach the file before the watcher reports it, which shows a conflict
/// first; either way the tab ends up changed on disk, so wait for that.
fn blocked_draft(harness: &mut Harness, path: &std::path::Path, outside: &str) {
    edit_at(harness, 0);
    type_text(harness, "Local. ");
    std::fs::write(path, outside).unwrap();
    until(harness, "the tab to show the change on disk", |h| {
        active(h).ends_with(", changed")
    });
}

const ONE_ASK: &str = "Keep this?{>>@ai:codex: Should this stay?<<}\n";
const TWO_ASKS: &str =
    "Keep this?{>>@ai:codex: Should this stay?<<}\n\nSecond ask.{>>@ai:codex: And this?<<}\n";

/// Restored tabs behind the active one count what waits on the reviewer, and keep
/// counting it as their files change.
#[test]
fn tabs_behind_the_active_one_count_what_waits_on_you_in_their_file() {
    let fixture = Fixture::new();
    let asked = fixture.doc("asked.md", ONE_ASK);
    let other = fixture.doc("other.md", "Other.\n");
    drop(window(&fixture, &[asked.clone(), other]));
    let mut harness = window(&fixture, &[]);
    assert_eq!(active(&harness), "other.md");
    // The row's name gains ", changed on disk"; its description is the count.
    let row = |h: &Harness| {
        h.query_all_by_role(Role::Tab)
            .find(|n| crate::common::name(n).starts_with("asked.md"))
            .map(|n| (crate::common::name(&n), n.accesskit_node().description()))
    };
    let count = |h: &Harness| row(h).and_then(|(_, count)| count);
    until(&mut harness, "the count behind the active tab", |h| {
        count(h).as_deref() == Some("1 waiting on you")
    });
    std::fs::write(&asked, TWO_ASKS).unwrap();
    until(&mut harness, "the count to follow the file", |h| {
        count(h).as_deref() == Some("2 waiting on you")
    });
    let (name, _) = row(&harness).unwrap();
    click(&mut harness, Role::Tab, &name);
    assert_eq!(active(&harness), "asked.md");
    assert!(shows(&harness, "Second ask."));
}

#[test]
fn a_blocked_close_asks_to_save_discard_or_cancel() {
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let other = fixture.doc("other.md", "Other.\n");
    let mut harness = window(&fixture, &[other, doc.clone()]);
    // A review waiting on the document ends as closed only once the close goes through.
    let outcome = |review: &readback_backend::reviews::ReviewWait| {
        review.recv_timeout(std::time::Duration::ZERO)
    };
    let review = wait_for_review(&mut harness, &doc);
    blocked_draft(&mut harness, &doc, "Outside.\n");
    harness.get_by_role_and_label(Role::Tab, "doc.md, changed");

    command(&mut harness, Key::W);
    click(&mut harness, Role::Button, "Cancel");
    assert!(
        harness
            .query_by_role_and_label(Role::AlertDialog, "Unsaved changes")
            .is_none()
    );
    assert_eq!(active(&harness), "doc.md, changed", "Cancel keeps the tab");
    assert_eq!(read(&doc), "Outside.\n");
    assert!(outcome(&review).is_err(), "Cancel keeps the review waiting");

    command(&mut harness, Key::W);
    harness.get_by_role_and_label(Role::AlertDialog, "Unsaved changes");
    click(&mut harness, Role::Button, "Save");
    assert_eq!(
        read(&doc),
        "Local. Body.\n",
        "Save overwrites the changed file"
    );
    assert_eq!(active(&harness), "other.md");
    assert_eq!(outcome(&review), Ok(ReviewOutcome::Closed));

    // Discard closes the window without writing; the outside version stays.
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    let review = wait_for_review(&mut harness, &doc);
    blocked_draft(&mut harness, &doc, "Outside again.\n");
    command(&mut harness, Key::Q);
    harness.get_by_role_and_label(Role::AlertDialog, "Unsaved changes");
    harness.get_by_label("Discard").click();
    assert!(closes(&mut harness));
    assert_eq!(read(&doc), "Outside again.\n");
    assert_eq!(outcome(&review), Ok(ReviewOutcome::Closed));

    // A save that failed is retried, unless the file changes on disk while the dialog is
    // open: then Save overwrites it and the window closes.
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    if !refuse_writes(&doc) {
        return;
    }
    edit_at(&mut harness, 0);
    type_text(&mut harness, "Mine. ");
    command(&mut harness, Key::Q);
    harness.get_by_role_and_label(Role::AlertDialog, "Unsaved changes");
    assert!(harness.query_by_label("Reload from disk").is_none());
    std::fs::set_permissions(&doc, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::write(&doc, "Theirs.\n").unwrap();
    until_shows(&mut harness, "Reload from disk");
    harness.get_by_label("Save").click();
    assert!(closes(&mut harness));
    assert_eq!(read(&doc), "Mine. Outside again.\n");
}

#[test]
fn closing_the_minimized_window_asks_about_a_blocked_save() {
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    // As on Linux, where closing the window quits.
    hides_on_close(&mut harness, false);
    let review = wait_for_review(&mut harness, &doc);
    blocked_draft(&mut harness, &doc, "Outside.\n");

    // The window stays, comes forward and asks; the review waits for the answer.
    let commands = close_minimized(&mut harness);
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(commands.contains(&egui::ViewportCommand::Minimized(false)));
    until(&mut harness, "the close guard", |h| {
        h.query_by_role_and_label(Role::AlertDialog, "Unsaved changes")
            .is_some()
    });
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());

    harness.get_by_label("Discard").click();
    assert!(closes(&mut harness));
    assert_eq!(read(&doc), "Outside.\n");
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Closed)
    );
}

#[test]
fn quitting_without_a_close_request_saves_drafts_and_ends_reviews() {
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    let review = wait_for_review(&mut harness, &doc);
    edit_at(&mut harness, 0);
    type_text(&mut harness, "Mine. ");

    exit_unasked(&mut harness);
    assert_eq!(read(&doc), "Mine. Body.\n");
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Closed)
    );
}

#[test]
fn quitting_without_a_close_request_preserves_a_newer_disk_version() {
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    blocked_draft(&mut harness, &doc, "Outside.\n");

    exit_unasked(&mut harness);
    assert_eq!(read(&doc), "Outside.\n");
}

#[test]
fn closing_the_window_where_it_hides_keeps_the_app_running_for_the_next_document() {
    use egui::ViewportCommand::{Close, Visible};
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let later = fixture.doc("later.md", "Later.\n");
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    hides_on_close(&mut harness, true);
    let review = wait_for_review(&mut harness, &doc);
    edit_at(&mut harness, 0);
    type_text(&mut harness, "Mine. ");

    // The close button saves and closes the documents, ends their reviews and hides the
    // window without quitting.
    let commands = close_window(&mut harness);
    assert!(commands.contains(&Visible(false)) && !commands.contains(&Close));
    assert_eq!(read(&doc), "Mine. Body.\n");
    assert!(tabs(&harness).is_empty());
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Closed)
    );
    // A pass the platform runs before it reports the window hidden leaves it hidden.
    pass_while_hidden(&mut harness);

    // The next open request, which arrives from the socket's thread, shows the window with
    // its document.
    request_open(&mut harness, &later);
    let commands = until_window(&mut harness, "the requested document", |h| {
        tabs(h) == ["later.md"]
    });
    assert!(commands.contains(&Visible(true)));
    assert!(shows(&harness, "Later."));

    // Cmd+W closes the last tab, then the empty window; the Dock brings it back empty.
    command(&mut harness, Key::W);
    assert!(command_to_window(&mut harness, Key::W).contains(&Visible(false)));
    assert!(reopen(&mut harness).contains(&Visible(true)));
    assert!(tabs(&harness).is_empty());

    // Quit still quits.
    assert!(command_to_window(&mut harness, Key::Q).contains(&Close));
}

#[test]
fn switching_tabs_restores_each_ones_place_and_mode() {
    let long: String = (0..80).map(|i| format!("Passage {i}.\n\n")).collect();
    let fixture = Fixture::new();
    let docs = [fixture.doc("one.md", &long), fixture.doc("two.md", &long)];
    let mut harness = window(&fixture, &docs);
    let passage = "Passage 60.";
    command(&mut harness, Key::Num1);
    find_block(&mut harness, passage);
    until(&mut harness, "the passage in view", |h| shows(h, passage));

    // two.md reads from its own top, then goes to Edit with its caret placed.
    command(&mut harness, Key::Num2);
    assert!(!shows(&harness, passage), "each tab scrolls on its own");
    edit_at(&mut harness, 7);

    // one.md keeps its place, then goes to Edit with a caret of its own.
    command(&mut harness, Key::Num1);
    assert!(shows(&harness, passage), "one.md keeps its place");
    edit_at(&mut harness, 3);

    // Typing in each tab lands at the caret it had.
    for (key, doc, at) in [(Key::Num2, &docs[1], 7), (Key::Num1, &docs[0], 3)] {
        command(&mut harness, key);
        assert_eq!(mode(&harness), Mode::Edit, "each tab keeps Edit");
        harness.get_by_label("Markdown source").focus();
        settle(&mut harness);
        type_text(&mut harness, "|");
        command(&mut harness, Key::S);
        assert_eq!(read(doc), format!("{}|{}", &long[..at], &long[at..]));
    }
}

/// A comment draft left open in a tab whose file then changes on disk was written against
/// the old text: it is still there when the tab is shown again, under the disk notice, and
/// closing the tab asks before discarding it rather than save it over the new file.
#[test]
fn a_review_draft_in_a_background_tab_waits_out_a_change_on_disk() {
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "{==Claim==}{>>Check<<}\n");
    let other = fixture.doc("other.md", "Other.\n");
    let mut harness = window(&fixture, &[doc.clone(), other]);
    command(&mut harness, Key::Num1);
    click(&mut harness, Role::Button, "Select comment: Check");
    click(&mut harness, Role::Button, "Reply (r)");
    type_text(&mut harness, "A reply.");
    click(&mut harness, Role::Tab, "other.md");

    let outside = "{==Claim==}{>>Check<<}\n\nOutside.\n";
    std::fs::write(&doc, outside).unwrap();
    until(&mut harness, "the change on disk", |h| {
        tabs(h).iter().any(|t| t.starts_with("doc.md, changed"))
    });
    command(&mut harness, Key::Num1);
    assert_eq!(
        harness
            .get_by_role(Role::MultilineTextInput)
            .value()
            .as_deref(),
        Some("A reply.")
    );
    harness.get_by_label("Reload from disk");

    click(&mut harness, Role::Button, "Close doc.md");
    harness.get_by_role_and_label(Role::AlertDialog, "Unsaved changes");
    assert_eq!(
        read(&doc),
        outside,
        "the close does not write the draft unasked"
    );
    click(&mut harness, Role::Button, "Discard");
    assert_eq!(tabs(&harness), ["other.md"]);
    assert_eq!(read(&doc), outside);
}

/// A document comment the close cannot save stays in its draft, however often Save is
/// retried, and the refusal is reported once.
#[test]
fn a_rejected_document_comment_survives_a_retried_close() {
    let mut harness = open("doc.md", "Body.\n");
    click(&mut harness, Role::Button, "Add document comment");
    assert!(
        harness
            .get_by_role_and_label(Role::MultilineTextInput, "Add your comment")
            .is_focused()
    );
    type_text(&mut harness, "unsafe <<} text");

    command(&mut harness, Key::W);
    harness.get_by_role(Role::Alert);
    harness
        .get_by_role_and_label(Role::AlertDialog, "Unsaved changes")
        .get_by_label("Save")
        .click();
    settle(&mut harness);
    harness.get_by_role(Role::Alert);
    harness
        .get_by_role_and_label(Role::AlertDialog, "Unsaved changes")
        .get_by_label("Cancel")
        .click();
    settle(&mut harness);
    assert_eq!(harness.file(), "Body.\n");

    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "Add your comment");
    assert_eq!(field.value().as_deref(), Some("unsafe <<} text"));
}

/// With nothing open, the empty window's Open button, or its keys, asks for documents and
/// opens each one chosen; a cancelled dialog can be opened again.
#[test]
fn the_empty_window_opens_the_documents_chosen_in_the_open_dialog() {
    let fixture = Fixture::new();
    let docs = vec![
        fixture.doc("one.md", "One.\n"),
        fixture.doc("two.md", "Two.\n"),
    ];
    let mut harness = window(&fixture, &[]);
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, chosen) = (asked.clone(), docs.clone());
    answer_open_dialog(&mut harness, move || {
        // The first time the reviewer cancels.
        let first = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        if first { vec![] } else { chosen.clone() }
    });
    click(&mut harness, Role::Button, "Open\u{2026}");
    command(&mut harness, Key::O);
    until(&mut harness, "the chosen documents", |h| {
        tabs(h) == ["one.md", "two.md"]
    });
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(active(&harness), "two.md");
}

/// The tour opens from the empty window and from shortcut help: in its tab, progress and
/// all, while that is open, and otherwise as a fresh copy.
#[test]
fn the_tour_opens_its_tab_or_a_fresh_copy() {
    use readback_backend::tour;
    let fixture = Fixture::new();
    let mut harness = window(&fixture, &[]);
    harness
        .get_by_role_and_label(Role::Button, "Take the tour")
        .click();
    until(&mut harness, "the tour", |h| {
        tabs(h) == ["Readback Tour.md"]
    });
    let path = tour::path(&fixture.data_dir()).unwrap();
    assert_eq!(read(&path), tour::TEXT);

    // The tour should have a real, actionable example on the first screen.
    let accept = harness
        .query_all_by_role_and_label(Role::Button, "Accept suggestion")
        .find(|n| harness.ctx.content_rect().contains_rect(n.rect()))
        .expect("a visible suggestion");
    accept.click();
    until(&mut harness, "the first decision saved", |_| {
        read(&path) != tour::TEXT
    });
    let progress = read(&path);
    assert!(progress.contains("Count for ten minutes at each stop."));
    click(&mut harness, Role::Button, "Keyboard shortcuts");
    click(&mut harness, Role::Button, "Take the tour");
    assert_eq!(tabs(&harness), ["Readback Tour.md"]);
    assert_eq!(read(&path), progress);

    command(&mut harness, Key::W);
    until(&mut harness, "the empty window", |h| tabs(h).is_empty());
    harness
        .get_by_role_and_label(Role::Button, "Take the tour")
        .click();
    until(&mut harness, "the tour again", |h| {
        tabs(h) == ["Readback Tour.md"]
    });
    assert_eq!(read(&path), tour::TEXT);
}

/// A file as the platform hands it over in a drop.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Markdown files dropped on the window open in tabs, the last one active; another kind
/// of file does not open and a notice says so.
#[test]
fn markdown_files_dropped_on_the_window_open_in_tabs() {
    let fixture = Fixture::new();
    let one = fixture.doc("one.md", "One.\n");
    let dropped = [
        fixture.doc("notes.txt", "Notes.\n"),
        fixture.doc("two.md", "Two.\n"),
    ];
    let mut harness = window(&fixture, &[one]);
    harness.input_mut().dropped_files = dropped
        .iter()
        .map(|path| std::sync::Arc::new(Dropped(path.clone())) as egui::DroppedFileHandle)
        .collect();
    settle(&mut harness);
    assert_eq!(tabs(&harness), ["one.md", "two.md"]);
    assert_eq!(active(&harness), "two.md");
    harness.get_by_role(Role::Alert);
}

#[test]
fn a_relative_markdown_link_opens_or_focuses_its_tab_at_the_heading() {
    let fixture = Fixture::new();
    let filler: String = (1..=40).map(|i| format!("Filler {i}.\n\n")).collect();
    let other_source = format!("# Other\n\n{filler}## Later\n\nLater text.\n");
    let other = fixture.doc("other.md", &other_source);
    fixture.doc("notes.txt", "Not Markdown.\n");
    let source = "# Index\n\nSee [the later part](other.md#later), [a missing file](missing.md) and [the notes](notes.txt).\n";
    let index = fixture.doc("index.md", source);
    let mut h = window(&fixture, std::slice::from_ref(&index));
    for name in ["a missing file", "the notes"] {
        click(&mut h, Role::Link, name);
        assert_eq!(tabs(&h), ["index.md"], "{name} opened");
    }

    let link = crate::common::pos(&mut h, "the later part");
    h.hover_at(link);
    until(&mut h, "the link's file name and heading", |h| {
        h.query_by_label("Open other.md at #later").is_some()
    });
    click(&mut h, Role::Link, "the later part");
    assert_eq!(tabs(&h), ["index.md", "other.md"]);
    assert_eq!(active(&h), "other.md");
    until(&mut h, "the linked heading to be current", |h| {
        current(h) == "Later"
    });
    assert!(in_view(&h, current_rect(&h)));

    // A jump inside the destination and the link that led there share a history.
    click(&mut h, Role::Button, "Other");
    assert_eq!(current(&h), "Other");
    command(&mut h, Key::OpenBracket);
    assert_eq!(current(&h), "Later");
    command(&mut h, Key::OpenBracket);
    assert_eq!(active(&h), "index.md");
    assert!(current(&h).starts_with("See the later part"));
    command(&mut h, Key::CloseBracket);
    assert_eq!(active(&h), "other.md");
    assert_eq!(current(&h), "Later");
    command(&mut h, Key::CloseBracket);
    assert_eq!(current(&h), "Other");

    command(&mut h, Key::Num1);
    click(&mut h, Role::Link, "the later part");
    assert_eq!(
        tabs(&h),
        ["index.md", "other.md"],
        "the open tab is focused"
    );
    assert_eq!(active(&h), "other.md");
    assert_eq!(
        (read(&index), read(&other)),
        (source.to_owned(), other_source)
    );
}

/// Recent files and open tabs retain separate reading positions across a restart.
/// An immediate quit must flush progress even while the reviewer is still scrolling.
#[test]
fn reopen_and_recent_restore_the_paragraph_after_quitting() {
    let fixture = Fixture::new();
    let body = (1..=60)
        .map(|i| format!("Paragraph {i}.\n\n"))
        .collect::<String>();
    let first = fixture.doc(
        "first.md",
        &format!("# One\n\n{body}## Conclusion\n\nRead here.\n"),
    );
    let second = fixture.doc("second.md", "# Two\n\nSecond place.\n");
    let mut h = window(&fixture, &[second, first]);
    click(&mut h, Role::Button, "Conclusion");
    press(&mut h, Key::J);
    assert_eq!(current(&h), "Read here.");
    command(&mut h, Key::W);
    press(&mut h, Key::J);
    assert_eq!(current(&h), "Second place.");
    command(&mut h, Key::Q);
    drop(h);

    let mut h = window(&fixture, &[]);
    assert_eq!(current(&h), "Second place.");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    assert_eq!(active(&h), "first.md");
    assert_eq!(current(&h), "Read here.");
    assert!(in_view(&h, current_rect(&h)));
    command(&mut h, Key::W);
    command(&mut h, Key::W);
    click(&mut h, Role::Button, "Recent");
    h.get_by_role_and_label(Role::Dialog, "Recent documents")
        .get_by_label_contains("first.md")
        .click();
    settle(&mut h);
    assert_eq!(current(&h), "Read here.");
    assert!(in_view(&h, current_rect(&h)));
    click(&mut h, Role::Button, "Recent");
    click(&mut h, Role::Button, "Clear recent");
    assert!(h.query_by_role_and_label(Role::Button, "Recent").is_none());
}

#[test]
fn copied_path_status_belongs_to_its_tab() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("first.md", "First.\n"),
        fixture.doc("second.md", "Second.\n"),
    ];
    let mut harness = window(&fixture, &docs);
    click(&mut harness, Role::Button, "Copy path");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Copied")
            .is_some()
    );
    command(&mut harness, Key::Num1);
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Copy path")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Copied")
            .is_none()
    );
}

#[test]
fn find_queries_stay_with_their_source_editor_tab() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("first.md", "First needle.\n"),
        fixture.doc("second.md", "Second target.\n"),
    ];
    let mut harness = window(&fixture, &docs);
    edit_at(&mut harness, 0);
    command(&mut harness, Key::F);
    type_text(&mut harness, "target");
    command(&mut harness, Key::Num1);
    edit_at(&mut harness, 0);
    command(&mut harness, Key::F);
    type_text(&mut harness, "needle");
    command(&mut harness, Key::Num2);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Find")
            .accesskit_node()
            .value(),
        Some("target".to_owned())
    );
    command(&mut harness, Key::Num1);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Find")
            .accesskit_node()
            .value(),
        Some("needle".to_owned())
    );
}

/// The header's waiting count changes in the frame the document it counts does, since an
/// idle window may draw no other.
#[test]
fn the_header_count_changes_in_the_frame_the_document_does() {
    let mut s = open("asked.md", ONE_ASK);
    let drawn = |h: &Harness| {
        h.query_all_by_role(Role::Label)
            .any(|n| crate::common::name(&n).contains("Second ask"))
    };
    let header = |h: &Harness| {
        h.query_all_by_role(Role::Status)
            .map(|n| crate::common::name(&n))
            .find(|l| l.ends_with(" waiting on you"))
    };
    assert_eq!(header(&s.h).as_deref(), Some("1 waiting on you"));
    std::fs::write(&s.path, TWO_ASKS).unwrap();
    let started = std::time::Instant::now();
    while !drawn(&s.h) {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "timed out waiting for the change on disk"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.h.step();
        assert_eq!(
            header(&s.h).as_deref(),
            Some(if drawn(&s.h) {
                "2 waiting on you"
            } else {
                "1 waiting on you"
            }),
            "the header counts the document drawn"
        );
    }
}

#[test]
fn shortcut_help_open_when_the_window_hides_stays_closed_for_the_next_document() {
    use egui::ViewportCommand::Visible;
    let fixture = Fixture::new();
    let doc = fixture.doc("doc.md", "Body.\n");
    let later = fixture.doc("later.md", "Later.\n");
    let mut harness = window(&fixture, std::slice::from_ref(&doc));
    hides_on_close(&mut harness, true);
    click(&mut harness, Role::Button, "Keyboard shortcuts");
    assert!(
        harness.query_by_role(Role::Dialog).is_some(),
        "precondition: shortcut help is open"
    );
    let commands = close_window(&mut harness);
    assert!(
        commands.contains(&Visible(false)),
        "precondition: the window hid: {commands:?}"
    );
    pass_while_hidden(&mut harness);
    request_open(&mut harness, &later);
    until_window(&mut harness, "the requested document", |h| {
        tabs(h) == ["later.md"]
    });
    settle(&mut harness);
    assert!(
        harness.query_by_role(Role::Dialog).is_none(),
        "shortcut help does not come back with the next document"
    );
}

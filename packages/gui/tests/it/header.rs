//! The header: suggestion views, Send feedback, the Copy and keyboard menus, shortcut
//! help and key hints, and Save from any state.
use crate::common::{
    Fixture, Harness, choose_view, click, click_text, command, copied, edit_at, mode, name, offset,
    open, open_sized, pos_at, press, press_with, scroll_by, select, settle, type_text, until,
    until_shows, wait_for_review, window, word_count_name,
};
use egui::{Key, Modifiers, Rect, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use readback_backend::reviews::ReviewOutcome;
use readback_gui::{
    open_documents::Mode,
    shortcuts::{FIND, SWITCH_MODE, label},
    theme::WINDOW_MIN,
};

/// Whether a status announces a preview of `view`.
fn previewing(harness: &Harness, view: &str) -> bool {
    harness.query_all_by_role(Role::Status).any(|n| {
        n.accesskit_node()
            .label()
            .is_some_and(|l| l.contains("Preview") && l.contains(view))
    })
}

/// The document text size the Appearance menu shows.
fn text_size(harness: &Harness) -> String {
    name(&harness.get_by_label_contains("Text size"))
}

#[test]
fn suggestion_views_preview_the_projection_and_never_write() {
    let source = "# Draft\n\nUse {~~old~>new~~}{>>@ai:codex<<}.\n\n`{++literal++}`\n\nMore document content to read.\n";
    let mut harness = open("draft.md", source);
    let words = word_count_name(&harness);
    click(&mut harness, Role::Button, &words);
    harness
        .get_by_role_and_label(Role::MenuItem, "Copy clean Markdown")
        .click();
    assert_eq!(
        copied(&mut harness),
        [readback_core::project_markdown(
            source,
            readback_core::Projection::Proposed
        )]
    );

    choose_view(&mut harness, "Changes", "Original");
    crate::common::key_into_next_frame(&mut harness, Modifiers::COMMAND | Modifiers::ALT, Key::C);
    assert_eq!(
        copied(&mut harness),
        [readback_core::project_markdown(
            source,
            readback_core::Projection::Original
        )]
    );
    harness.get_by_label("Use old.");
    let trigger = harness.get_by_role_and_label(Role::ComboBox, "Suggestion view: Original");
    assert!(trigger.accesskit_node().description().is_some());
    assert!(previewing(&harness, "Original"));
    // Review stays the mode; Edit, Save and review keys do nothing to the file.
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Edit")
            .accesskit_node()
            .is_disabled()
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::E);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    press(&mut harness, Key::C);
    assert_eq!(mode(&harness), Mode::Review);
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());

    choose_view(&mut harness, "Original", "Proposed result");
    harness.get_by_label("Use new.");
    harness.get_by_label("{++literal++}");
    assert!(previewing(&harness, "Proposed result"));

    // Escape closes the list without choosing.
    click(
        &mut harness,
        Role::ComboBox,
        "Suggestion view: Proposed result",
    );
    harness.get_by_role(Role::ListBox);
    press(&mut harness, Key::Escape);
    assert!(harness.query_by_role(Role::ListBox).is_none());

    choose_view(&mut harness, "Proposed result", "Changes");
    let trigger = harness.get_by_role_and_label(Role::ComboBox, "Suggestion view: Changes");
    assert_eq!(trigger.accesskit_node().description(), None);
    assert!(!previewing(&harness, "Changes"));
    assert!(
        !harness
            .get_by_role_and_label(Role::Button, "Edit")
            .accesskit_node()
            .is_disabled()
    );
    harness.assert_unwritten(source);
}

#[test]
fn choosing_a_view_saves_the_draft_first() {
    let mut s = open("draft.md", "# Draft\n\nUse {++new wording++}.\n");
    edit_at(&mut s, 7);
    type_text(&mut s, " typed");
    command(&mut s, Key::E);
    choose_view(&mut s, "Changes", "Proposed result");
    assert_eq!(s.file(), "# Draft typed\n\nUse {++new wording++}.\n");
    s.get_by_label("Use new wording.");
}

#[test]
fn a_long_feedback_message_scrolls_without_moving_the_copy_button() {
    let source = format!("A point. {{>>{}<<}}\n", "Detailed feedback. ".repeat(150));
    let mut h = open_sized("feedback.md", &source, WINDOW_MIN);
    click(&mut h, Role::Button, "Send feedback");
    let preview = h.get_by_role_and_label(Role::MultilineTextInput, "Message to agent");
    let message = preview.value().unwrap();
    let top = preview.rect().min;
    let button = h.get_by_role_and_label(Role::Button, "Copy message").rect();
    assert!(h.ctx.content_rect().contains_rect(button));

    scroll_by(&mut h, top + egui::vec2(10.0, 10.0), 90.0);
    let preview = h.get_by_role_and_label(Role::MultilineTextInput, "Message to agent");
    assert!(preview.rect().top() < top.y);
    let copy = h.get_by_role_and_label(Role::Button, "Copy message");
    assert_eq!(copy.rect(), button);
    copy.click();
    assert_eq!(copied(&mut h), [message]);
}

#[test]
fn a_stale_message_preview_must_be_refreshed_before_copying() {
    let mut harness = open("stale.md", "# Stale\n\nFeedback {>>First.<<}\n");
    let doc = harness.path.clone();
    click(&mut harness, Role::Button, "Send feedback");
    harness.get_by_role_and_label(Role::MultilineTextInput, "Message to agent");

    std::fs::write(&doc, "# Stale\n\nFeedback {>>Second.<<}\n").unwrap();
    until(&mut harness, "the message preview to go stale", |h| {
        h.query_by_role_and_label(Role::Button, "Refresh").is_some()
    });
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
    let copy = harness.get_by_role_and_label(Role::Button, "Copy message");
    assert!(copy.accesskit_node().is_disabled());
    copy.click();
    assert!(copied(&mut harness).is_empty());

    click(&mut harness, Role::Button, "Refresh");
    let message = harness
        .get_by_role_and_label(Role::MultilineTextInput, "Message to agent")
        .value()
        .unwrap();
    assert!(message.contains("Second."), "{message}");
    harness
        .get_by_role_and_label(Role::Button, "Copy message")
        .click();
    assert_eq!(copied(&mut harness), [message]);
    assert_eq!(harness.file(), "# Stale\n\nFeedback {>>Second.<<}\n");
}

const SEND: &str = "Send to waiting session";

#[test]
fn word_counts_and_feedback_follow_the_active_tab() {
    let fixture = Fixture::new();
    let docs = [
        fixture.doc("one.md", "One. {>>Check the date.<<}\n"),
        fixture.doc("two.md", "Two words. {>>Verify the cost.<<}\n"),
    ];
    let mut h = window(&fixture, &docs);
    let first = wait_for_review(&mut h, &docs[0]);
    let second = wait_for_review(&mut h, &docs[1]);

    // Both tabs have the same revision number, but their counts and previews differ.
    for (key, count, comment, review) in [
        (Key::Num1, "Word count: 1 word", "Check the date.", &first),
        (
            Key::Num2,
            "Word count: 2 words",
            "Verify the cost.",
            &second,
        ),
    ] {
        command(&mut h, key);
        until(&mut h, count, |h| word_count_name(h) == count);
        click(&mut h, Role::Button, "Send feedback");
        let message = h.get_by_role_and_label(Role::MultilineTextInput, "Message to agent");
        assert!(message.value().unwrap().contains(comment));
        click(&mut h, Role::Button, SEND);
        assert_eq!(
            review.recv_timeout(std::time::Duration::ZERO),
            Ok(ReviewOutcome::Sent)
        );
        press(&mut h, Key::Escape);
    }
}

/// Opening the dialog commits a comment draft. Its saved message must be
/// offered for sending even if the file was approvable one frame earlier.
#[test]
fn a_waiting_session_receives_the_first_comment_directly_from_its_draft() {
    let mut h = open("draft.md", "Check the estimate.\n");
    let path = h.path.clone();
    let review = wait_for_review(&mut h, &path);
    press(&mut h, Key::C);
    type_text(&mut h, "Please cite a source.");
    click(&mut h, Role::Button, "Send feedback");
    assert!(h.get_by_role_and_label(Role::Button, SEND).is_focused());
    assert!(
        h.get_by_role_and_label(Role::Button, "Approve")
            .accesskit_node()
            .is_disabled()
    );
    assert!(h.file().contains("Please cite a source."));
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
    click(&mut h, Role::Button, SEND);
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Sent)
    );
}

/// Reading a plain file should not offer an empty message. Hiding the header
/// must leave a route back to it, even while a file stays open.
#[test]
fn plain_reading_keeps_controls_quiet_until_a_review_starts() {
    let mut h = open("quiet.md", "# Reading\n\nA plain document.\n");
    assert!(h.query_by_role(Role::ComboBox).is_none());
    assert!(
        h.query_by_role_and_label(Role::Button, "Send feedback")
            .is_none()
    );
    click(&mut h, Role::Button, "Appearance");
    click(&mut h, Role::MenuItem, "Distraction-free view");
    assert!(h.query_by_role_and_label(Role::Toolbar, "Header").is_none());
    assert!(h.query_by_role(Role::TabList).is_none());
    h.get_by_label("A plain document.");
    press(&mut h, Key::Escape);
    h.get_by_role_and_label(Role::Toolbar, "Header");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::D);
    assert!(h.query_by_role(Role::TabList).is_none());
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::D);
    let path = h.path.clone();
    let review = wait_for_review(&mut h, &path);
    click(&mut h, Role::Button, "Approve…");
    assert!(h.query_by_role_and_label(Role::Button, SEND).is_none());
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
    click(&mut h, Role::Button, "Approve");
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Approved {
            unanswered_questions: 0
        })
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "Approve…")
            .is_none()
    );
    click(&mut h, Role::Button, "Done");
    h.get_by_label("Approved");
    assert!(h.query_by_label("Send feedback").is_none());
}

/// A reply and a direct rewrite below the fold can be missed when the file
/// already has older suggestions. Inspecting them must never apply either.
#[test]
fn the_handoff_lists_only_new_changes_and_jumps_to_their_sections() {
    let intro =
        "# Plan\n\n{++Old++}{>>@ai:test<<}\n\n".to_owned() + &"First paragraph.\n\n".repeat(35);
    let mut h = open(
        "round.md",
        &format!("{intro}## Scope\n\n{{==Early==}}{{>>When?<<}}\n\n## Dates\n\nThis year."),
    );
    click(&mut h, Role::Button, "Send feedback");
    click(&mut h, Role::Button, "Copy message");
    press(&mut h, Key::Escape);
    let revised = format!(
        "{intro}## Scope\n\n{{~~Early~>March~~}}{{>>@ai:test<<}}{{>>When?<<}}{{>>@ai:test: More precise.<<}}\n\n## Dates\n\nNext year.{{>>@ai:test: Question: Confirm?<<}}"
    );
    std::fs::write(&h.path, &revised).unwrap();
    until_shows(&mut h, "Review changes");
    click(&mut h, Role::Button, "Review changes");
    let summary = h.get_by_role_and_label(Role::Dialog, "Since your last handoff");
    summary.get_by_label_contains("1 suggestion");
    summary.get_by_label_contains("1 reply");
    summary.get_by_label_contains("1 question");
    summary.get_by_label_contains("1 direct edit");
    summary.get_by_label_contains("Direct edit · Dates");
    click(&mut h, Role::Button, "Review first change");
    until_shows(&mut h, "More precise.");
    click(&mut h, Role::Button, "Accept suggestion");
    click(&mut h, Role::Button, "Review changes");
    let summary = h.get_by_role_and_label(Role::Dialog, "Since your last handoff");
    summary.get_by_label_contains("1 direct edit");
    assert!(summary.query_by_label_contains("1 suggestion").is_none());
    assert!(h.file().contains("March"));
    // Reverting the disk edit leaves only the question. The locally accepted
    // wording must not show up as an external change.
    let accepted = h.file();
    std::fs::write(&h.path, accepted.replace("Next year.", "This year.")).unwrap();
    until(&mut h, "the direct edit to disappear", |h| {
        h.query_by_role_and_label(Role::Dialog, "Since your last handoff")
            .is_some_and(|d| d.query_by_label_contains("direct edit").is_none())
    });
    h.get_by_role_and_label(Role::Dialog, "Since your last handoff")
        .get_by_label_contains("Confirm?");
}

#[test]
fn send_feedback_reaches_a_waiting_session() {
    let source = "# Review\n\nA claim {>>Check this claim.<<}\n";
    let mut harness = open_sized("review.md", source, WINDOW_MIN);
    let doc = harness.path.clone();
    click(&mut harness, Role::Button, "Send feedback");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, SEND)
            .is_none()
    );

    // A review that starts waiting is offered without reopening the popover.
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Copy message")
            .is_focused()
    );
    let waiting = |h: &mut Harness| h.query_by_role_and_label(Role::Button, SEND).is_some();
    let review = wait_for_review(&mut harness, &doc);
    until(&mut harness, "the session to wait", waiting);
    harness.get_by_label_contains("waiting for this review");
    // Enter on Copy must never send just because a session started waiting.
    harness.key_down(Key::Enter);
    assert!(
        copied(&mut harness)
            .iter()
            .any(|text| text.contains("Check this claim."))
    );
    harness.key_up(Key::Enter);
    // A session arriving while the preview is open must not push its actions offscreen.
    let window = harness.ctx.content_rect();
    until(&mut harness, "all feedback actions in view", |h| {
        let buttons = [SEND, "Approve", "Copy message"]
            .map(|name| h.get_by_role_and_label(Role::Button, name).rect());
        fit(window, &buttons)
    });
    click(&mut harness, Role::Button, SEND);
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Sent)
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, SEND)
            .is_none()
    );
    assert_eq!(harness.file(), source);

    // A session that goes away stops being offered.
    let review = wait_for_review(&mut harness, &doc);
    until(&mut harness, "the session to wait", waiting);
    drop(review);
    until(&mut harness, "the session to leave", |h| !waiting(h));
    assert!(
        harness
            .query_by_label_contains("waiting for this review")
            .is_none()
    );
}

#[test]
fn approve_ends_the_wait_once_nothing_waits_on_the_agent_and_warns_of_its_questions() {
    const APPROVE: &str = "Approve";
    let source = "# Review\n\nA claim {>>Check this claim.<<}\n";
    let mut harness = open("approve.md", source);
    let doc = harness.path.clone();
    let review = wait_for_review(&mut harness, &doc);
    click(&mut harness, Role::Button, "Send feedback");
    // The reviewer's comment waits on the agent, so there is nothing to approve yet.
    let approve = harness.get_by_role_and_label(Role::Button, APPROVE);
    assert!(approve.accesskit_node().is_disabled());
    approve.click();
    settle(&mut harness);
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
    // The popover says why, without a hover.
    let why = "address your feedback";
    harness.get_by_label_contains(why);

    // Invalid markup can hide feedback. Locate it even if no readable item remains.
    std::fs::write(&doc, "# Review\n\nA claim {>>Unclosed comment\n").unwrap();
    until(&mut harness, "the message preview to go stale", |h| {
        h.query_by_role_and_label(Role::Button, "Refresh").is_some()
    });
    click(&mut harness, Role::Button, "Refresh");
    assert!(name(&harness.get_by_role(Role::Alert)).contains("line 3"));
    assert!(
        harness
            .get_by_role_and_label(Role::Button, APPROVE)
            .accesskit_node()
            .is_disabled()
    );

    // Once the agent has answered, the thread waits on the reviewer, which does not stand
    // in the way, even when the answer is a question: that only draws a warning.
    let answered = "# Review\n\nA claim {>>Check this claim.<<}{>>@ai:codex: Question: cite it or cut it? I recommend citing.<<}\n";
    std::fs::write(&doc, answered).unwrap();
    until(&mut harness, "the message preview to go stale", |h| {
        h.query_by_role_and_label(Role::Button, "Refresh").is_some()
    });
    click(&mut harness, Role::Button, "Refresh");
    harness.get_by_label_contains("1 agent question is unanswered");
    assert!(harness.query_by_role(Role::Alert).is_none());
    assert!(harness.query_by_label_contains(why).is_none());
    let approve = harness.get_by_role_and_label(Role::Button, APPROVE);
    assert!(!approve.accesskit_node().is_disabled());
    approve.click();
    settle(&mut harness);
    assert_eq!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Approved {
            unanswered_questions: 1
        })
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, APPROVE)
            .is_none()
    );
    assert_eq!(harness.file(), answered);
}

#[test]
fn approval_lists_the_actual_questions_and_jumps_to_the_matching_thread() {
    let mut h = open_sized("visit.md", crate::common::APPROVAL, WINDOW_MIN);
    let path = h.path.clone();
    let review = wait_for_review(&mut h, &path);
    click(&mut h, Role::Button, "Approve…");
    let dialog = h.get_by_role_and_label(Role::Dialog, "Finish review");
    dialog.get_by_label_contains("2 agent questions are unanswered");
    dialog.get_by_label("Which gate? I recommend the south gate.");
    dialog.get_by_label("Refund or reschedule? I recommend a full refund.");
    assert!(dialog.query_by_label_contains("loaners").is_none());
    assert!(dialog.get_by_label("Close").is_focused());
    dialog.get_by_label("View thread 2").focus();
    settle(&mut h);
    let controls = ["View thread 2", "Approve", "Close"].map(|s| h.get_by_label(s).rect());
    assert!(fit(h.ctx.content_rect(), &controls), "{controls:?}");
    press(&mut h, Key::Enter);
    assert!(h.query_by_role(Role::Dialog).is_none());
    let target = h.get_by_label("Select comment: Refund or reschedule? I recommend a full refund.");
    assert!(target.is_focused());
    assert!(
        crate::common::view(&h).contains_rect(target.rect()),
        "{:?} in {:?}",
        target.rect(),
        crate::common::view(&h)
    );
    press(&mut h, Key::R);
    h.get_by_role_and_label(Role::MultilineTextInput, "Write a reply");
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
    assert_eq!(h.file(), crate::common::APPROVAL);
}

#[test]
fn a_question_link_from_edit_reaches_the_last_reply_in_a_long_thread() {
    let source = format!(
        "{{>>{0}<<}}{{>>@ai:guide: Ask: Which plan? I recommend A.<<}}\n\n# Policy\n\n{1}Cancellations.{{>>{0}<<}}{{>>@ai:guide: Ask: Which dates? I recommend July.<<}}\n",
        "Background information. ".repeat(60),
        "Other notes.\n\n".repeat(50)
    );
    let mut h = open_sized("dates.md", &source, WINDOW_MIN);
    let path = h.path.clone();
    let review = wait_for_review(&mut h, &path);
    command(&mut h, Key::E);
    assert_eq!(mode(&h), Mode::Edit);
    let dates = ("View thread 2", "Which dates? I recommend July.");
    let plan = ("View thread 1", "Which plan? I recommend A.");
    for (link, question) in [dates, plan, dates] {
        click(&mut h, Role::Button, "Approve…");
        h.get_by_label(link).focus();
        settle(&mut h);
        press(&mut h, Key::Enter);
        assert_eq!(mode(&h), Mode::Review);
        let name = format!("Select comment: {question}");
        let target = h.get_by_label(&name);
        assert!(target.is_focused());
        assert!(
            crate::common::view(&h).contains_rect(target.rect()),
            "{question} {:?} in {:?}",
            target.rect(),
            crate::common::view(&h)
        );
    }
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
    assert_eq!(h.file(), source);
}

#[test]
fn long_questions_scroll_above_approval_and_refresh_with_the_file() {
    let question = format!(
        "How should we handle closures? {}I recommend a full refund.",
        "Consider the tide. ".repeat(65)
    );
    let source = format!("# Policy\n\nCancellations.{{>>@ai:guide: Ask: {question}<<}}\n");
    let mut h = open_sized("terms.md", &source, WINDOW_MIN);
    let path = h.path.clone();
    let review = wait_for_review(&mut h, &path);
    click(&mut h, Role::Button, "Approve…");
    let dialog = h.get_by_role_and_label(Role::Dialog, "Finish review");
    let text = dialog.get_by_label(&question).rect();
    let approve = dialog.get_by_label("Approve").rect();
    assert!(fit(
        h.ctx.content_rect(),
        &[approve, dialog.get_by_label("Close").rect()]
    ));
    assert!(text.bottom() > approve.top());
    scroll_by(&mut h, text.min + egui::vec2(10.0, 10.0), text.height());
    let dialog = h.get_by_role_and_label(Role::Dialog, "Finish review");
    assert_eq!(dialog.get_by_label("Approve").rect(), approve);
    assert!(dialog.get_by_label(&question).rect().bottom() <= approve.top());

    std::fs::write(&path, crate::common::APPROVAL).unwrap();
    until_shows(&mut h, "Refresh");
    settle(&mut h);
    let dialog = h.get_by_role_and_label(Role::Dialog, "Finish review");
    assert!(dialog.query_by_label("Approve").is_none());
    assert!(dialog.query_by_label("View thread 1").is_none());
    click(&mut h, Role::Button, "Refresh");
    let dialog = h.get_by_role_and_label(Role::Dialog, "Finish review");
    dialog.get_by_label("Which gate? I recommend the south gate.");
    assert!(dialog.query_by_label(&question).is_none());
    click(&mut h, Role::Button, "View thread 1");
    assert!(
        h.get_by_label("Select comment: Which gate? I recommend the south gate.")
            .is_focused()
    );
    assert!(review.recv_timeout(std::time::Duration::ZERO).is_err());
}

#[test]
fn the_approval_receipt_belongs_only_to_the_reviewed_tab() {
    let f = Fixture::new();
    let docs = [
        f.doc("first.md", crate::common::APPROVAL),
        f.doc("second.md", crate::common::APPROVAL),
    ];
    let mut h = window(&f, &docs);
    let review = wait_for_review(&mut h, &docs[1]);
    click(&mut h, Role::Button, "Approve…");
    click(&mut h, Role::Button, "Approve");
    click(&mut h, Role::Button, "Done");
    assert!(matches!(
        review.recv_timeout(std::time::Duration::ZERO),
        Ok(ReviewOutcome::Approved { .. })
    ));
    command(&mut h, Key::Num1);
    assert!(h.query_by_label("Approved").is_none());
    h.get_by_label("Review changes");
    command(&mut h, Key::Num2);
    h.get_by_label("Approved");
    click(&mut h, Role::Button, "Next open thread");
    h.get_by_label("Reply (r)");
}

#[test]
fn approval_receipt_survives_done_until_the_next_review_or_edit() {
    let mut h = open_sized("visit.md", crate::common::APPROVAL, WINDOW_MIN);
    let path = h.path.clone();
    for session in 0..2 {
        let review = wait_for_review(&mut h, &path);
        h.get_by_label("Approve…");
        assert!(h.query_by_label("Approved").is_none());
        assert!(h.query_by_role(Role::Dialog).is_none());
        click(&mut h, Role::Button, "Approve…");
        click(&mut h, Role::Button, "Approve");
        assert_eq!(
            review.recv_timeout(std::time::Duration::ZERO),
            Ok(ReviewOutcome::Approved {
                unanswered_questions: 2
            })
        );
        h.get_by_role_and_label(Role::Dialog, "Review approved");
        h.get_by_role_and_label(Role::Status, "Approval sent to the waiting session.");
        h.get_by_label_contains("recommendations for 2 questions");
        assert!(h.query_by_label("Send feedback").is_none());
        assert!(h.query_by_label("Approve").is_none());
        click(&mut h, Role::Button, "Done");
        let receipt = h.get_by_role_and_label(Role::Button, "Approved");
        assert!(h.ctx.content_rect().contains_rect(receipt.rect()));
        h.get_by_role_and_label(Role::Status, "3 open threads");
        assert!(h.query_by_label("Review changes").is_none());
        assert!(h.query_by_label("3 waiting on you").is_none());
        assert_eq!(h.query_all_by_label("Waiting on you").count(), 0);
        assert_eq!(h.file(), crate::common::APPROVAL);
        if session == 0 {
            click(&mut h, Role::Button, "Approved");
            h.get_by_role_and_label(Role::Dialog, "Review approved");
            assert!(h.query_by_label("Approve").is_none());
        }
    }
    std::fs::write(&path, format!("{}\nUpdated.\n", crate::common::APPROVAL)).unwrap();
    until_shows(&mut h, "Review changes");
    assert!(h.query_by_label("Approved").is_none());
    h.get_by_role_and_label(Role::Status, "3 waiting on you");
}

#[test]
fn copy_path_copies_the_documents_path() {
    let mut harness = open("copy.md", "# Copying\n");
    harness
        .get_by_role_and_label(Role::Button, "Copy path")
        .click();
    let path = harness.path.display().to_string();
    assert_eq!(copied(&mut harness), [path]);
    harness.get_by_role_and_label(Role::Button, "Copied");
}

fn hints_strip(harness: &Harness) -> bool {
    harness
        .query_by_role_and_label(Role::Group, "Key hints")
        .is_some()
}

#[test]
fn suggestion_previews_keep_shortcut_help_but_hide_the_key_hints() {
    let mut h = open("preview.md", "Use {~~old~>new~~} wording.\n");
    press(&mut h, Key::Questionmark);
    click(&mut h, Role::Switch, "Show key hints");
    press(&mut h, Key::Escape);
    assert!(hints_strip(&h));

    choose_view(&mut h, "Changes", "Original");
    assert!(!hints_strip(&h));
    press(&mut h, Key::Questionmark);
    h.get_by_role_and_label(Role::Dialog, "Review keyboard shortcuts");
    press(&mut h, Key::Escape);
    assert!(previewing(&h, "Original"));

    choose_view(&mut h, "Original", "Changes");
    assert!(hints_strip(&h));
}

#[test]
fn key_hints_and_shortcut_help_are_remembered_and_write_nothing() {
    let source = "# Heading\n\nA paragraph.\n\n## Next\n\nMore text.\n";
    let mut harness = open("hints.md", source);
    let paragraph = offset(&mut harness, "A paragraph");
    let before = pos_at(&mut harness, paragraph, false);
    assert!(!hints_strip(&harness));

    click(&mut harness, Role::Button, "Keyboard shortcuts");
    let switch = harness.get_by_role_and_label(Role::Switch, "Show key hints");
    assert_eq!(
        switch.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    switch.click();
    settle(&mut harness);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Switch, "Show key hints")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    press(&mut harness, Key::Escape);
    harness.get_by_role_and_label(Role::Group, "k j block");
    harness.get_by_role_and_label(Role::Group, &format!("{} edit", label(&SWITCH_MODE)));
    // Hints take no room from the document.
    assert_eq!(pos_at(&mut harness, paragraph, false).x, before.x);

    // Edit keeps the strip, with only its own keys.
    command(&mut harness, Key::E);
    harness.get_by_role_and_label(Role::Group, &format!("{} find", label(&FIND)));
    assert!(
        harness
            .query_by_role_and_label(Role::Group, "c comment")
            .is_none()
    );
    command(&mut harness, Key::E);
    harness.get_by_role_and_label(Role::Group, "c comment");

    // ? opens and closes help, typed with Shift as most layouts need; so do the keyboard
    // button, Close and Escape.
    press_with(&mut harness, Modifiers::SHIFT, Key::Questionmark);
    let help = harness.get_by_role_and_label(Role::Dialog, "Review keyboard shortcuts");
    assert!(
        help.query_by_label_contains("Reply to the focused comment thread")
            .is_some()
    );
    press(&mut harness, Key::Questionmark);
    assert!(harness.query_by_role(Role::Dialog).is_none());
    click(&mut harness, Role::Button, "Keyboard shortcuts");
    harness.get_by_role_and_label(Role::Dialog, "Review keyboard shortcuts");
    click(&mut harness, Role::Button, "Close");
    assert!(harness.query_by_role(Role::Dialog).is_none());
    press(&mut harness, Key::Questionmark);
    harness.get_by_role_and_label(Role::Dialog, "Review keyboard shortcuts");
    press(&mut harness, Key::Escape);
    assert!(harness.query_by_role(Role::Dialog).is_none());

    // The last hint used to fall off the right edge on a small display.
    harness.set_size(readback_gui::theme::WINDOW_MIN);
    settle(&mut harness);
    let hints = harness.get_by_role_and_label(Role::Group, "Key hints");
    let end = hints.get_by_role_and_label(Role::Label, "all keys");
    assert!(harness.ctx.content_rect().contains_rect(end.rect()));

    // Remembered across launches: a new window keeps the strip, until it is turned off.
    let mut harness = harness.relaunch();
    assert!(hints_strip(&harness));
    click(&mut harness, Role::Button, "Keyboard shortcuts");
    click(&mut harness, Role::Switch, "Show key hints");
    let harness = harness.relaunch();
    assert!(!hints_strip(&harness));
    assert_eq!(harness.file(), source);
}

#[test]
fn shortcut_search_filters_actions_and_keys_and_escape_clears_before_closing() {
    let mut h = open_sized("keys.md", "Unchanged.\n", WINDOW_MIN);
    press(&mut h, Key::Questionmark);
    let input = h.get_by_role_and_label(Role::TextInput, "Search shortcuts");
    assert!(input.is_focused());
    let field = input.rect();
    assert!(h.ctx.content_rect().contains_rect(field));
    type_text(&mut h, "RePLy");
    h.get_by_label_contains("Reply to the focused comment thread");
    assert!(h.query_by_label("Edit source").is_none());
    type_text(&mut h, "xyz");
    h.get_by_role_and_label(Role::Status, "No matching shortcuts");
    assert_eq!(
        h.get_by_role_and_label(Role::TextInput, "Search shortcuts")
            .rect(),
        field
    );
    press(&mut h, Key::Escape);
    assert!(
        h.get_by_role_and_label(Role::TextInput, "Search shortcuts")
            .is_focused()
    );
    h.get_by_label("Edit source");
    type_text(&mut h, &label(&SWITCH_MODE));
    h.get_by_label_contains("Switch between Review and Edit");
    assert!(h.query_by_label("Review document").is_none());
    press(&mut h, Key::Escape);
    press(&mut h, Key::Escape);
    assert!(h.query_by_role(Role::Dialog).is_none());
    assert_eq!(h.file(), "Unchanged.\n");
}

#[test]
fn focused_navigation_shows_one_tip_and_its_key_until_escape() {
    let mut h = open("arrows.md", "First.\n\nSecond.\n");
    let previous = h.get_by_role_and_label(Role::Button, "Previous block");
    let parked = previous.rect().center();
    h.hover_at(parked);
    h.get_by_role_and_label(Role::Button, "Previous block")
        .focus();
    settle(&mut h);
    h.get_by_role_and_label(Role::Label, "Previous block");
    press(&mut h, Key::Tab);
    h.get_by_role_and_label(Role::Label, "Next block");
    h.get_by_role_and_label(Role::Label, "j");
    assert!(
        h.query_by_role_and_label(Role::Label, "Previous block")
            .is_none()
    );
    press(&mut h, Key::Escape);
    assert!(
        h.query_by_role_and_label(Role::Label, "Next block")
            .is_none()
    );
    assert!(
        h.query_by_role_and_label(Role::Label, "Previous block")
            .is_none()
    );
}

#[test]
fn save_shortcut_waits_out_a_conflict_and_a_preview() {
    let source = "# One\n\nOriginal.\n\n# Two\n\n{++Suggestion++}\n";
    let mut harness = open("save.md", source);
    let doc = harness.path.clone();
    edit_at(&mut harness, source.len());
    // A local draft, then a change on disk the draft has not seen.
    type_text(&mut harness, "\nLocal.\n");
    let external = format!("{source}\nExternal.\n");
    std::fs::write(&doc, &external).unwrap();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until_shows(&mut harness, "Reload from disk");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::E);
    command(&mut harness, Key::S);
    assert_eq!(harness.file(), external);

    click(&mut harness, Role::Button, "Reload from disk");
    click(&mut harness, Role::Button, "Reload and keep copy");
    choose_view(&mut harness, "Changes", "Proposed result");
    command(&mut harness, Key::S);
    assert_eq!(harness.file(), external);
    choose_view(&mut harness, "Proposed result", "Changes");

    edit_at(&mut harness, external.len());
    type_text(&mut harness, "After transitions.\n");
    command(&mut harness, Key::S);
    assert!(harness.file().ends_with("After transitions.\n"));
}

/// A preview opens only once the draft is saved; a draft that cannot be saved keeps the
/// document in view and says why.
#[test]
fn a_view_that_cannot_save_the_draft_says_why() {
    let mut harness = open("doc.md", "Body.\n");
    click(&mut harness, Role::Button, "Add document comment");
    type_text(&mut harness, "unsafe <<} text");
    assert!(harness.query_by_role(Role::Alert).is_none());

    // By keyboard, so no click outside the composer saves it first.
    harness
        .get_by_role_and_label(Role::ComboBox, "Suggestion view: Changes")
        .focus();
    press(&mut harness, Key::Enter);
    click(&mut harness, Role::ListBoxOption, "Original");
    assert!(!previewing(&harness, "Original"));
    harness.get_by_role_and_label(Role::ComboBox, "Suggestion view: Changes");
    assert!(name(&harness.get_by_role(Role::Alert)).contains("<<}"));
    assert_eq!(harness.file(), "Body.\n");
}

#[test]
fn the_header_and_its_overlays_stay_in_view_at_the_bottom_of_a_long_document() {
    let mut source: String = (0..12)
        .map(|i| {
            format!(
                "## Section {i}\n\n{}\n\n",
                "Body text for scrolling. ".repeat(40)
            )
        })
        .collect();
    source.push_str("{>>Check this ending.<<}\n");
    let size = egui::vec2(1280.0, 860.0);
    let mut harness = open_sized("long.md", &source, size);
    let middle = harness.ctx.content_rect().center();
    scroll_by(&mut harness, middle, 1.0e5);
    until(&mut harness, "the end of the document", |h| {
        h.query_by_role_and_label(Role::Label, "Section 11")
            .is_some()
            && h.query_by_role_and_label(Role::Label, "Section 0")
                .is_none()
    });
    let window = Rect::from_min_size(egui::Pos2::ZERO, size);
    let controls = [
        harness
            .get_by_role_and_label(Role::Group, "Document mode")
            .rect(),
        harness.get_by_role(Role::ComboBox).rect(),
        harness
            .get_by_role_and_label(Role::Button, "Copy path")
            .rect(),
        harness
            .get_by_role_and_label(Role::Button, "Keyboard shortcuts")
            .rect(),
        harness
            .get_by_role_and_label(Role::Button, "Send feedback")
            .rect(),
    ];
    assert!(
        fit(window, &controls) && one_row(&controls),
        "{controls:?} fit one row"
    );
    click(&mut harness, Role::Button, "Send feedback");
    for (role, name) in [
        (Role::MultilineTextInput, "Message to agent"),
        (Role::Button, "Copy message"),
    ] {
        let rect = harness.get_by_role_and_label(role, name).rect();
        assert!(window.contains_rect(rect), "{name} is in view");
    }
    assert_eq!(harness.file(), source);
}

/// Whether every control is inside the window and none overlaps another.
fn fit(window: Rect, controls: &[Rect]) -> bool {
    controls.iter().enumerate().all(|(i, a)| {
        window.contains_rect(*a)
            && controls[i + 1..]
                .iter()
                .all(|b| !a.shrink(0.5).intersects(*b))
    })
}

fn one_row(controls: &[Rect]) -> bool {
    controls
        .iter()
        .all(|r| r.y_range().intersects(controls[0].y_range()))
}

/// Where the header draws its controls.
fn header_controls(harness: &Harness) -> Vec<Rect> {
    let words = word_count_name(harness);
    [
        (Role::Button, "Documents"),
        (Role::Group, "Document mode"),
        (Role::ComboBox, "Suggestion view: Changes"),
        (Role::Button, "Next block"),
        (Role::Status, "1 waiting on you"),
        (Role::Button, "Next thread waiting on you"),
        (Role::Button, "Add document comment"),
        (Role::Button, words.as_str()),
        (Role::Button, "Copy path"),
        (Role::Button, "Appearance"),
        (Role::Button, "Keyboard shortcuts"),
        (Role::Button, "Review changes"),
    ]
    .into_iter()
    .map(|(role, name)| harness.get_by_role_and_label(role, name).rect())
    .collect()
}

#[test]
fn the_header_fits_a_narrow_window_and_returns_to_one_row_when_wide() {
    let source = "# Notes\n\nA {==claim==}{>>@ai:codex: Is this right?<<} to check.\n";
    let narrow = egui::vec2(WINDOW_MIN.x, 600.0);
    let mut harness = open_sized("a-long-document-name-for-the-header.md", source, narrow);
    let window = Rect::from_min_size(egui::Pos2::ZERO, narrow);
    until(&mut harness, "the header to fit", |h| {
        fit(window, &header_controls(h))
    });
    assert_eq!(word_count(&mut harness)[0].0, "Document");
    let counts = harness.get_by_role_and_label(Role::Dialog, "Word count");
    assert!(
        counts
            .query_all_by_role(Role::Label)
            .all(|n| window.contains_rect(n.rect())),
        "the word count is in view"
    );
    press(&mut harness, Key::Escape);
    // Wide again, below the width that docks the sidebar: one row.
    let wide = egui::vec2(1400.0, 600.0);
    harness.set_size(wide);
    until(&mut harness, "the header to fit one row", |h| {
        let controls = header_controls(h);
        fit(Rect::from_min_size(egui::Pos2::ZERO, wide), &controls) && one_row(&controls)
    });
    assert_eq!(harness.file(), source);
}

/// The header measures itself again when the block count loses a digit: the position
/// readout that fits again shows.
#[test]
fn the_position_readout_returns_when_the_block_count_loses_a_digit() {
    let paragraphs =
        |n: usize| -> String { (1..=n).map(|i| format!("Paragraph {i}.\n\n")).collect() };
    let mut s = open("doc.md", &paragraphs(99));
    let readout = |h: &Harness| {
        h.query_all_by_role(Role::Label)
            .map(|n| name(&n))
            .find(|l| l.starts_with("Block "))
    };
    // The narrowest window that shows the readout of 99 blocks: 100 blocks need more.
    let (mut hidden, mut shown) = (480.0_f32, 1400.0_f32);
    while shown - hidden > 1.0 {
        let width = ((hidden + shown) / 2.0).round();
        s.set_size(egui::vec2(width, 600.0));
        settle(&mut s);
        if readout(&s).is_some() {
            shown = width;
        } else {
            hidden = width;
        }
    }
    s.set_size(egui::vec2(shown, 600.0));
    settle(&mut s);
    assert_eq!(readout(&s).as_deref(), Some("Block 1 of 99"));
    std::fs::write(&s.path, paragraphs(100)).unwrap();
    until(&mut s, "the header to leave out the readout", |h| {
        readout(h).is_none()
    });
    std::fs::write(&s.path, paragraphs(99)).unwrap();
    until(&mut s, "the readout to show again", |h| {
        readout(h).as_deref() == Some("Block 1 of 99")
    });
}

/// Open the word count and read its rows: each row's label and its count.
fn word_count(harness: &mut Harness) -> Vec<(String, String)> {
    let words = word_count_name(harness);
    click(harness, Role::Button, &words);
    let dialog = harness.get_by_role_and_label(Role::Dialog, "Word count");
    let mut cells: Vec<(Rect, String)> = dialog
        .query_all_by_role(Role::Label)
        .map(|n| (n.rect(), name(&n)))
        .collect();
    cells.sort_by(|a, b| a.0.min.y.total_cmp(&b.0.min.y));
    let mut rows: Vec<Vec<(Rect, String)>> = vec![];
    for cell in cells {
        match rows.last_mut() {
            Some(row) if row[0].0.y_range().intersects(cell.0.y_range()) => row.push(cell),
            _ => rows.push(vec![cell]),
        }
    }
    rows.into_iter()
        .filter_map(|mut row| {
            row.sort_by(|a, b| a.0.min.x.total_cmp(&b.0.min.x));
            let mut cells = row.into_iter().map(|(_, name)| name);
            Some((cells.next()?, cells.next()?))
        })
        .collect()
}

#[test]
fn the_word_count_counts_each_views_drawn_words_and_the_selection() {
    let source = "---\ntitle: Words in frontmatter\n---\n\n# Draft notes\n\nKeep {--these two--} words {++and add three more++}.\n\n{==Read==}{>>A comment is not counted.<<} this.\n";
    let mut harness = open("draft.md", source);
    let document = |selection: Option<&str>| {
        let mut rows: Vec<(String, String)> = selection
            .map(|n| ("Selection".to_owned(), n.to_owned()))
            .into_iter()
            .collect();
        for (label, count) in [
            ("Original", "8 words"),
            ("Proposed result", "10 words"),
            ("Difference", "+2 words"),
        ] {
            rows.push((label.to_owned(), count.to_owned()));
        }
        rows
    };
    // The header reads the Original's count, and the Proposed result's in its preview.
    let reads = |h: &mut Harness, words: &str| {
        let name = format!("Word count: {words}");
        until(h, &name, |h| word_count_name(h) == name);
    };
    reads(&mut harness, "8 words");
    assert_eq!(word_count(&mut harness), document(None));
    press(&mut harness, Key::Escape);

    select(&mut harness, "Draft notes");
    assert_eq!(word_count(&mut harness), document(Some("2 words")));
    press(&mut harness, Key::Escape);
    // A click clears the selection: the count is the document's again.
    click_text(&mut harness, "this.");
    assert_eq!(word_count(&mut harness), document(None));
    press(&mut harness, Key::Escape);

    // A preview counts the same document.
    choose_view(&mut harness, "Changes", "Proposed result");
    reads(&mut harness, "10 words");
    assert_eq!(word_count(&mut harness), document(None));
    harness.assert_unwritten(source);

    // An external edit in a preview must update both the projection and the
    // background count, even though the reviewer never switched views.
    press(&mut harness, Key::Escape);
    let revised = source.replace("and add three more", "and expand");
    std::fs::write(&harness.path, &revised).unwrap();
    reads(&mut harness, "8 words");
    harness.get_by_label_contains("words and expand.");
    harness.assert_unwritten(&revised);
}

#[test]
fn the_theme_and_the_document_text_face_size_and_width_are_remembered() {
    let mut harness = open("face.md", "# Face\n\nSome text to read.\n");
    let toggled = |harness: &Harness, name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .accesskit_node()
            .toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    click(&mut harness, Role::Button, "Appearance");
    assert!(toggled(&harness, "System"));
    assert!(toggled(&harness, "Sans"));
    assert!(toggled(&harness, "Standard"));
    click(&mut harness, Role::Button, "Narrow");
    let other = match harness.ctx.theme() {
        egui::Theme::Light => ("Dark", egui::Theme::Dark),
        egui::Theme::Dark => ("Light", egui::Theme::Light),
    };
    click(&mut harness, Role::Button, other.0);
    assert_eq!(harness.ctx.theme(), other.1);
    let default = text_size(&harness);
    click(&mut harness, Role::Button, "Hyperlegible");
    click(&mut harness, Role::Button, "Larger text");
    assert!(toggled(&harness, "Hyperlegible"));
    let larger = text_size(&harness);
    assert_ne!(larger, default);

    let mut harness = harness.relaunch();
    assert_eq!(harness.ctx.theme(), other.1);
    click(&mut harness, Role::Button, "Appearance");
    assert!(toggled(&harness, other.0));
    assert!(toggled(&harness, "Hyperlegible"));
    assert!(toggled(&harness, "Narrow"));
    assert_eq!(text_size(&harness), larger);
    // Default returns the size and keeps the face.
    click(&mut harness, Role::Button, "Default");
    assert_eq!(text_size(&harness), default);
    assert!(toggled(&harness, "Hyperlegible"));
}

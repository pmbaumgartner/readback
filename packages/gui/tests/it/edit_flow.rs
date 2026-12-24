//! Edit on real files: undo leaves another program's change out of history, regex find and
//! replace writes the file, and switching modes keeps the reader's place.
use crate::common::{
    Harness, click, command, current, current_rect, edit_at, editor_text, find_block, in_view,
    mode, open, open_sized, press, press_with, settle, type_text, until,
};
use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::{
    Node,
    kittest::{NodeT, Queryable},
};
use readback_gui::open_documents::Mode;

fn field<'a>(harness: &'a Harness, name: &'a str) -> Node<'a> {
    harness.get_by_role_and_label(Role::TextInput, name)
}

#[test]
fn undo_leaves_an_outside_change_in_place() {
    let mut s = open("doc.md", "Alpha beta.\n\nGamma delta.\n");
    edit_at(&mut s, 10);
    type_text(&mut s, " typed");
    s.until_file("Alpha beta typed.\n\nGamma delta.\n");

    std::fs::write(&s.path, "Alpha beta typed.\n\nGamma from elsewhere.\n").unwrap();
    until(&mut s, "the outside change", |h| {
        editor_text(h).contains("from elsewhere")
    });

    command(&mut s, Key::Z);
    assert_eq!(
        editor_text(&mut s),
        "Alpha beta.\n\nGamma from elsewhere.\n"
    );
    s.until_file("Alpha beta.\n\nGamma from elsewhere.\n");
    command(&mut s, Key::Z);
    assert_eq!(
        editor_text(&mut s),
        "Alpha beta.\n\nGamma from elsewhere.\n",
        "nothing older to undo: the outside change is not history"
    );
}

#[test]
fn regex_replace_all_writes_the_file() {
    let mut s = open_sized(
        "doc.md",
        "Step one.\n\nStep two.\n\n\u{60}Step three\u{60}\n",
        readback_gui::theme::WINDOW_MIN,
    );
    edit_at(&mut s, 0);
    command(&mut s, Key::F);
    click(&mut s, Role::Button, "Regular expression");
    click(&mut s, Role::TextInput, "Find");
    // While the pattern is incomplete, explain the problem and leave the
    // window's close control clear of the message, even at minimum width.
    field(&s, "Find").type_text("Step (");
    settle(&mut s);
    let close = s.get_by_role_and_label(Role::Button, "Close find").rect();
    let alert = s.get_by_role(Role::Alert).rect();
    assert!(crate::common::name(&s.get_by_role(Role::Alert)).contains("unclosed group"));
    assert!(s.ctx.content_rect().contains_rect(close) && !alert.intersects(close));
    assert!(
        s.get_by_role_and_label(Role::Button, "Replace all")
            .accesskit_node()
            .is_disabled()
    );
    field(&s, "Find").type_text(r"\w+)\.");
    settle(&mut s);
    assert!(s.query_by_role(Role::Alert).is_none());
    let count = s.get_by_label("2 matches").rect();
    assert!(!count.intersects(close));
    click(&mut s, Role::TextInput, "Replace");
    field(&s, "Replace").type_text("Stage $1!");
    settle(&mut s);
    click(&mut s, Role::Button, "Replace all");
    s.until_file("Stage one!\n\nStage two!\n\n\u{60}Step three\u{60}\n");
}

#[test]
fn find_groups_the_count_and_arrows_without_moving_the_fields() {
    let mut h = open_sized(
        "matches.md",
        "match ".repeat(12).as_str(),
        readback_gui::theme::WINDOW_MIN,
    );
    command(&mut h, Key::F);
    let input = field(&h, "Find").rect();
    type_text(&mut h, "match");
    let count = h.get_by_role_and_label(Role::Status, "12 matches").rect();
    let previous = h
        .get_by_role_and_label(Role::Button, "Previous match")
        .rect();
    let next = h.get_by_role_and_label(Role::Button, "Next match").rect();
    let case = h.get_by_role_and_label(Role::Button, "Match case").rect();
    assert!(input.right() <= count.left() && count.right() <= previous.left());
    assert!(previous.right() <= next.left() && next.right() <= case.left());
    command(&mut h, Key::G);
    h.get_by_role_and_label(Role::Status, "1 of 12");
    assert_eq!(
        h.get_by_role_and_label(Role::Button, "Next match").rect(),
        next
    );
    assert_eq!(field(&h, "Find").rect(), input);
    assert!(
        h.ctx
            .content_rect()
            .contains_rect(h.get_by_role_and_label(Role::Button, "Close find").rect())
    );
}

#[test]
fn replace_keeps_the_next_regex_match_across_lines() {
    let mut s = open("doc.md", "a\nb a\nb\n");
    edit_at(&mut s, 0);
    command(&mut s, Key::F);
    click(&mut s, Role::Button, "Regular expression");
    click(&mut s, Role::TextInput, "Find");
    field(&s, "Find").type_text(r"a\nb");
    settle(&mut s);
    command(&mut s, Key::G);
    assert!(s.query_by_label("1 of 2").is_some());
    click(&mut s, Role::TextInput, "Replace");
    field(&s, "Replace").type_text("X");
    settle(&mut s);
    click(&mut s, Role::Button, "Replace");
    assert!(
        s.query_by_label("1 of 1").is_some(),
        "the match that shares a line with the replaced one is still found"
    );
    click(&mut s, Role::Button, "Replace");
    s.until_file("X X\n");
}

#[test]
fn find_matches_whole_words_by_case_and_escape_returns_to_the_source() {
    let mut s = open("find.md", "A cat and a Cat in a category.\n");
    edit_at(&mut s, 0);
    command(&mut s, Key::F);
    assert!(field(&s, "Find").is_focused());
    field(&s, "Find").type_text("cat");
    settle(&mut s);
    command(&mut s, Key::G);
    assert!(s.query_by_label("1 of 3").is_some());
    press_with(&mut s, Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    assert!(
        s.query_by_label("3 of 3").is_some(),
        "Shift+Cmd+G steps back"
    );
    click(&mut s, Role::Button, "Match case");
    click(&mut s, Role::Button, "Whole word");
    click(&mut s, Role::TextInput, "Replace");
    field(&s, "Replace").type_text("dog");
    click(&mut s, Role::Button, "Replace all");
    s.until_file("A dog and a Cat in a category.\n");

    click(&mut s, Role::TextInput, "Replace");
    press(&mut s, Key::Escape);
    assert!(s.query_by_role_and_label(Role::TextInput, "Find").is_none());
    assert!(s.get_by_label("Markdown source").is_focused());

    // Cmd+Option+F opens at Replace; Cmd+F there closes find and returns to the source.
    press_with(&mut s, Modifiers::COMMAND | Modifiers::ALT, Key::F);
    assert!(field(&s, "Replace").is_focused());
    command(&mut s, Key::F);
    assert!(s.query_by_role_and_label(Role::TextInput, "Find").is_none());
    assert!(s.get_by_label("Markdown source").is_focused());
}

#[test]
fn typing_in_the_frame_that_opens_find_stays_out_of_the_document() {
    let mut s = open("find.md", "Alpha.\n");
    edit_at(&mut s, 0);
    // Cmd+F and a typed key reach the window in one frame.
    s.input_mut().events.extend([
        Event::Key {
            key: Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("x".into()),
    ]);
    settle(&mut s);
    assert!(field(&s, "Find").is_focused());
    assert_eq!(editor_text(&mut s), "Alpha.\n");
}

fn switch(harness: &mut Harness, to: Mode) {
    command(harness, Key::E);
    assert_eq!(mode(harness), to);
}

/// Wait for Review to show `block` as its current block, in view.
fn until_current(harness: &mut Harness, block: &str) {
    until(harness, block, |h| {
        current(h) == block && in_view(h, current_rect(h))
    });
}

/// The caret to the document's start or end: Cmd+Up or Cmd+Down on macOS, Ctrl+Home or
/// Ctrl+End elsewhere.
fn document_edge(s: &mut Harness, end: bool) {
    let mac = cfg!(target_os = "macos");
    let key = match (mac, end) {
        (true, false) => Key::ArrowUp,
        (true, true) => Key::ArrowDown,
        (false, false) => Key::Home,
        (false, true) => Key::End,
    };
    command(s, key);
}

/// The caret to its row's end: Cmd+Right on macOS, End elsewhere.
fn row_end(s: &mut Harness) {
    if cfg!(target_os = "macos") {
        command(s, Key::ArrowRight);
    } else {
        press(s, Key::End);
    }
}

#[test]
fn mode_round_trips_follow_the_current_block_and_the_caret() {
    let mut source =
        "# Position 🧭\n\n{==Annotated opening==}{>>Keep this feedback.<<}\n\n".to_owned();
    source.push_str(
        &(0..80)
            .map(|i| format!("Passage {i}."))
            .collect::<Vec<_>>()
            .join("\n\n"),
    );
    let mut s = open("position.md", &source);
    find_block(&mut s, "Passage 60.");
    until_current(&mut s, "Passage 60.");

    switch(&mut s, Mode::Edit);
    assert!(s.get_by_label("Markdown source").is_focused());
    switch(&mut s, Mode::Review);
    until_current(&mut s, "Passage 60.");

    // Edit's caret starts at the current block; splitting the source there moves every
    // following block.
    switch(&mut s, Mode::Edit);
    type_text(&mut s, "New block.\n\nRevised ");
    let revised = source.replace("Passage 60.", "New block.\n\nRevised Passage 60.");
    switch(&mut s, Mode::Review);
    until_current(&mut s, "Revised Passage 60.");

    // A caret at the end of a block's text, after typing there, stays in it.
    switch(&mut s, Mode::Edit);
    document_edge(&mut s, false);
    row_end(&mut s);
    type_text(&mut s, " Start");
    switch(&mut s, Mode::Review);
    until_current(&mut s, "Position 🧭 Start");

    switch(&mut s, Mode::Edit);
    document_edge(&mut s, true);
    type_text(&mut s, " Updated.");
    switch(&mut s, Mode::Review);
    until_current(&mut s, "Passage 79. Updated.");
    let started = revised.replace("# Position 🧭", "# Position 🧭 Start");
    s.until_file(&format!("{started} Updated."));
}

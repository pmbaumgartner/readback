//! The selection menu, quick labels, the context menu and what c, l and Cmd+Option+L
//! act on, driven like a user against real files.
use crate::common::{
    Harness as Window, click, click_at, click_text, command, comment, compose, copy, drag, focused,
    offset, open, open_sized, pos_at, press, press_with, scroll_by, scroll_to, select, settle,
    until,
};
use egui::{Key, Modifiers, PointerButton, Rect, accesskit::Role, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use readback_core::SourceRange;
#[cfg(target_os = "macos")]
use readback_gui::platform::menu::Item;
use readback_gui::theme::{LEADING, PROSE_SIZE};

const EVIDENCE: &str = "Needs evidence: Add a source or a measurement that supports this claim.";

/// A line of body text at the default size.
const LINE_HEIGHT: f32 = PROSE_SIZE * LEADING;

/// The source range of the first `needle` in the active document.
fn find(h: &mut Window, needle: &str) -> SourceRange {
    let from = offset(h, needle);
    SourceRange {
        from,
        to: from + needle.len(),
    }
}

/// A menu bar item, as the shell hands it to the window.
#[cfg(target_os = "macos")]
fn choose(h: &mut Window, item: Item) {
    for event in item.events(|| None) {
        h.event(event);
    }
    settle(h);
}

fn cmd_option_l(h: &mut Window) {
    press_with(h, Modifiers::COMMAND | Modifiers::ALT, Key::L);
}

fn menu(h: &Window) -> Option<Rect> {
    h.query_by_role_and_label(Role::Toolbar, "Selection menu")
        .map(|n| n.rect())
}

fn button<'h>(h: &'h Window, name: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(Role::Button, name)
}

/// The screen bounds of the drawn source range.
fn drawn(h: &mut Window, SourceRange { from, to }: SourceRange) -> Rect {
    let (a, b) = (pos_at(h, from, false), pos_at(h, to, true));
    let half = LINE_HEIGHT / 2.0;
    Rect::from_min_max(
        pos2(a.x.min(b.x), a.y - half),
        pos2(a.x.max(b.x), b.y + half),
    )
}

fn status(h: &Window) -> Option<String> {
    h.query_by_role(Role::Status)
        .and_then(|n| n.accesskit_node().label())
}

#[test]
fn selection_menu_is_compact_named_and_keyboard_operable() {
    let mut h = open_sized(
        "doc.md",
        "Select this phrase to review.\n",
        readback_gui::theme::WINDOW_MIN,
    );
    select(&mut h, "this phrase");
    assert!(h.ctx.content_rect().contains_rect(menu(&h).unwrap()));
    let comment = button(&h, "Comment").rect();
    let label = button(&h, "Needs evidence").rect();
    assert_eq!(comment.center().y, label.center().y);
    for name in [
        "Needs evidence",
        "Too abstract",
        "Explain why",
        "Shorten",
        "Comment",
    ] {
        press(&mut h, Key::Tab);
        assert!(button(&h, name).is_focused(), "Tab reaches {name}");
        if name == "Needs evidence" {
            // Focus explains what choosing the label asks the agent to do.
            assert!(h.query_by_label_contains("Add a source").is_some());
        }
    }
    press(&mut h, Key::Enter);
    assert!(menu(&h).is_none(), "the menu goes once the composer opens");
    compose(&mut h, "Clearer");
    assert_eq!(
        h.file(),
        "Select {==this phrase==}{>>Clearer<<} to review.\n"
    );
}

#[test]
fn quick_labels_keep_their_shortcuts_as_the_menu_compacts_and_expands() {
    let wide = vec2(720.0, 600.0);
    let mut h = open_sized("doc.md", "A short phrase to review.\n", wide);
    select(&mut h, "short phrase");
    let initial = menu(&h).unwrap().width();
    for size in [readback_gui::theme::WINDOW_MIN, wide] {
        h.set_size(size);
        settle(&mut h);
        let popup = menu(&h).unwrap();
        assert!(h.ctx.content_rect().contains_rect(popup));
        assert_eq!(popup.width() < initial, size.x < wide.x);
        for (label, key) in [
            ("Needs evidence", "1"),
            ("Too abstract", "2"),
            ("Explain why", "3"),
            ("Shorten", "4"),
        ] {
            let button = button(&h, label);
            assert!(popup.contains_rect(button.rect()));
            assert_eq!(
                button.accesskit_node().data().keyboard_shortcut(),
                Some(key)
            );
        }
    }
}

#[test]
fn the_selection_menu_uses_the_top_margin_above_a_wrapped_heading() {
    let source =
        "# A field guide to the salt marsh\n\nThis interactive guide follows a morning survey.\n";
    let mut h = open_sized(
        "guide.md",
        source,
        vec2(readback_gui::theme::WINDOW_MIN.x, 680.0),
    );
    select(&mut h, "interactive guide");
    let heading = find(&mut h, "A field guide to the salt marsh");
    let first = pos_at(&mut h, heading.from, false);
    let last = pos_at(&mut h, heading.to, true);
    assert!(last.y > first.y, "the heading wraps");
    let popup = menu(&h).unwrap();
    let header = h.get_by_role_and_label(Role::Toolbar, "Header");
    assert!(
        header
            .query_all_by_role(Role::Button)
            .all(|b| b.rect().bottom() <= popup.top())
    );
    let title = h
        .get_by_role_and_label(Role::Label, "A field guide to the salt marsh")
        .rect();
    assert!(popup.bottom() <= title.top(), "{popup:?} covers {title:?}");
}

#[test]
fn selection_menu_stays_in_view_and_clear_of_its_passage() {
    let source = format!(
        "{}Preceding line\nTarget phrase for review.\n\n{}",
        "Surrounding paragraph.\n\n".repeat(25),
        "Following paragraph.\n\n".repeat(25)
    );
    let mut h = open_sized("doc.md", &source, vec2(900.0, 600.0));
    let target = find(&mut h, "Target phrase");
    scroll_to(&mut h, target.from, 300.0);
    select(&mut h, "Target phrase");
    let window = h.ctx.content_rect();
    for y in [300.0, 90.0, 560.0] {
        scroll_to(&mut h, target.from, y);
        let menu = menu(&h).expect("the menu shows");
        let passage = drawn(&mut h, target);
        // The line before the passage stays readable too.
        let clear = passage.with_min_y(passage.min.y - LINE_HEIGHT);
        assert!(window.contains_rect(menu), "{menu:?} in {window:?}");
        assert!(!menu.intersects(clear), "{menu:?} covers {clear:?}");
        if y < 100.0 {
            assert!(menu.min.y > passage.max.y, "flips below at the top edge");
        }
    }
}

#[test]
fn a_viewport_tall_selection_stays_uncovered_and_the_context_menu_still_comments() {
    let mut h = open(
        "doc.md",
        &format!(
            "# Long review\n\n{}",
            "A paragraph spanning the review passage.\n\n".repeat(35)
        ),
    );
    let source = h.file();
    let from = source.find("A paragraph").unwrap();
    let to = source.trim_end().len();
    // Click where the passage starts, then Shift-click where it ends, a screen below.
    let start = pos_at(&mut h, from, false);
    click_at(&mut h, start);
    scroll_to(&mut h, to - 1, 600.0);
    let end = pos_at(&mut h, to, true);
    h.hover_at(end);
    for pressed in [true, false] {
        h.event_modifiers(
            egui::Event::PointerButton {
                pos: end,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::SHIFT,
            },
            Modifiers::SHIFT,
        );
    }
    settle(&mut h);
    // Back at the top, where the comment's card opens beside the passage.
    let top = pos2(start.x - 24.0, h.ctx.content_rect().center().y);
    scroll_by(&mut h, top, -1.0e5);
    if let Some(menu) = menu(&h) {
        let first = drawn(&mut h, SourceRange { from, to: from + 1 });
        let last = drawn(&mut h, SourceRange { from: to - 1, to });
        let passage = Rect::from_min_max(
            first.min,
            pos2(first.min.x + readback_gui::theme::MEASURE, last.max.y),
        );
        assert!(!menu.intersects(passage), "{menu:?} covers {passage:?}");
    }
    press_with(&mut h, Modifiers::SHIFT, Key::F10);
    let add = h.get_by_role_and_label(Role::MenuItem, "Add comment");
    assert!(add.is_focused());
    press(&mut h, Key::Enter);
    compose(&mut h, "All of it");
    let saved = h.file();
    assert!(
        saved.starts_with("# Long review\n\n{==A paragraph"),
        "{saved}"
    );
    assert!(
        saved.trim_end().ends_with("passage.==}{>>All of it<<}"),
        "{saved}"
    );
}

#[test]
fn the_menu_returns_to_an_off_screen_passage() {
    let source = format!(
        "{}Target phrase for review.\n\n{}",
        "A paragraph before the target.\n\n".repeat(30),
        "A paragraph after the target.\n\n".repeat(30)
    );
    let mut h = open_sized("doc.md", &source, vec2(1100.0, 700.0));
    let window = h.ctx.content_rect();
    let target = find(&mut h, "Target phrase");
    scroll_to(&mut h, target.from, 350.0);

    // L captures the current block without a selection.
    click_text(&mut h, "Target phrase");
    press_with(&mut h, Modifiers::SHIFT, Key::L);
    assert!(button(&h, "Needs evidence").is_focused());
    scroll_to(&mut h, target.from, -200.0);
    assert!(status(&h).is_some());
    click(&mut h, Role::Button, "Return to selection above");
    assert!(h.query_by_label("Return to selection above").is_none());
    assert!(window.contains(pos_at(&mut h, target.from, false)));
    assert!(menu(&h).is_some() && !focused(&h));
    press(&mut h, Key::Escape);
    assert!(menu(&h).is_none());

    select(&mut h, "Target phrase");
    assert!(status(&h).is_none());
    let size = menu(&h).expect("the menu shows").size();
    scroll_to(&mut h, target.from, 900.0);
    assert!(status(&h).is_some());
    let menu_rect = menu(&h).expect("the menu stays");
    let tab = button(&h, "Return to selection below").rect();
    assert_eq!(menu_rect.size(), size, "the menu keeps its size");
    assert!(window.contains_rect(menu_rect) && window.contains_rect(tab));
    assert!(
        tab.min.y >= menu_rect.max.y - 1.0,
        "the tab faces the passage"
    );
    assert!(!focused(&h), "focus stays with the document");
    // Tab moves through the quick labels to the tab back to the passage.
    let mut presses = 0;
    while !button(&h, "Return to selection below").is_focused() {
        assert!(presses < 20, "Tab reaches the return tab");
        press(&mut h, Key::Tab);
        presses += 1;
    }
    press(&mut h, Key::Enter);
    settle(&mut h);
    assert!(status(&h).is_none() && menu(&h).is_some());
    assert!(window.contains(pos_at(&mut h, target.to, true)));

    // The target holds when its passage is out of view.
    scroll_to(&mut h, target.from, -200.0);
    click(&mut h, Role::Button, "Comment");
    compose(&mut h, "Out of view");
    assert!(h.file().contains("{==Target phrase==}{>>Out of view<<}"));
}

#[test]
fn quick_labels_save_plain_comments_and_undo() {
    let mut h = open("doc.md", "A claim needs support.\n");
    select(&mut h, "claim");
    press(&mut h, Key::Tab);
    assert!(button(&h, "Needs evidence").is_focused());
    assert_eq!(h.file(), "A claim needs support.\n");
    press(&mut h, Key::Enter);
    assert!(!focused(&h), "focus returns to the document");
    let labeled = format!("A {{==claim==}}{{>>{EVIDENCE}<<}} needs support.\n");
    assert_eq!(h.file(), labeled);
    command(&mut h, Key::Z);
    assert_eq!(h.file(), "A claim needs support.\n");
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(h.file(), labeled);
    // The Edit menu takes those keys from the window and sends the same steps.
    #[cfg(target_os = "macos")]
    {
        choose(&mut h, Item::Key(readback_gui::shortcuts::UNDO));
        assert_eq!(h.file(), "A claim needs support.\n");
        choose(&mut h, Item::Key(readback_gui::shortcuts::REDO));
        assert_eq!(h.file(), labeled);
    }

    let source = h.file();
    let support = source.rfind("support").unwrap();
    drag(
        &mut h,
        SourceRange {
            from: support,
            to: support + "support".len(),
        },
    );
    cmd_option_l(&mut h);
    assert!(button(&h, "Needs evidence").is_focused());
    press(&mut h, Key::Num4);
    assert!(menu(&h).is_none() && !focused(&h));
    assert_eq!(
        h.file(),
        format!(
            "A {{==claim==}}{{>>{EVIDENCE}<<}} needs {{==support==}}{{>>Shorten: Make this text more concise without losing its meaning.<<}}.\n"
        )
    );
}

#[test]
fn l_labels_the_current_block_and_escape_returns_to_the_document() {
    let source = "First block\n\nSecond block\n";
    let mut h = open("doc.md", source);
    click_text(&mut h, "Second block");
    press(&mut h, Key::L);
    assert!(menu(&h).is_some());
    assert!(button(&h, "Needs evidence").is_focused());
    h.get_by_label_contains("Saves a comment in the file.");
    press(&mut h, Key::Escape);
    assert!(menu(&h).is_none() && !focused(&h));
    assert_eq!(h.file(), source);

    press(&mut h, Key::L);
    press(&mut h, Key::Num1);
    assert!(menu(&h).is_none() && !focused(&h));
    // Without a menu, numbers do nothing.
    press(&mut h, Key::Num1);
    assert_eq!(
        h.file(),
        format!("First block\n\n{{==Second block==}}{{>>{EVIDENCE}<<}}\n")
    );
}

#[test]
fn label_numbers_route_as_soon_as_the_label_menu_renders() {
    let mut h = open("doc.md", "First block\n\nSecond block\n");
    h.key_press(Key::L);
    h.step();
    h.key_press(Key::Num9);
    h.key_press(Key::Num1);
    settle(&mut h);
    assert!(menu(&h).is_none() && !focused(&h));
    assert_eq!(
        h.file(),
        format!("{{==First block==}}{{>>{EVIDENCE}<<}}\n\nSecond block\n")
    );
}

#[test]
fn label_controls_keep_their_target_and_release_navigation() {
    let mut h = open("doc.md", "# One\n\n# Two\n\n# Three\n");
    click_text(&mut h, "Two");
    press(&mut h, Key::L);
    // The menu has the keys: j does not move the target, Save still works.
    press(&mut h, Key::J);
    command(&mut h, Key::S);
    assert!(button(&h, "Needs evidence").is_focused());
    press(&mut h, Key::Num1);
    assert!(menu(&h).is_none() && !focused(&h));
    let labeled = format!("# One\n\n# {{==Two==}}{{>>{EVIDENCE}<<}}\n\n# Three\n");
    assert_eq!(h.file(), labeled);
    // The document has the keys again.
    press(&mut h, Key::K);
    comment(&mut h, "x");
    assert_eq!(h.file(), labeled.replace("# One", "# {==One==}{>>x<<}"));
}

#[test]
fn a_selection_menu_label_number_applies_while_the_menu_is_unfocused() {
    let mut h = open("doc.md", "First claim and second claim.\n");
    select(&mut h, "second claim");
    assert!(menu(&h).is_some() && !focused(&h));
    press(&mut h, Key::Num2);
    assert_eq!(
        h.file(),
        "First claim and {==second claim==}{>>Too abstract: Add a concrete example or specific detail.<<}.\n"
    );
}

#[test]
fn the_label_menu_closes_when_the_file_changes_on_disk() {
    let mut h = open("doc.md", "Start of the passage.\n");
    select(&mut h, "Start");
    cmd_option_l(&mut h);
    assert!(menu(&h).is_some());
    press(&mut h, Key::Escape);
    assert!(menu(&h).is_none() && !focused(&h));
    assert_eq!(copy(&mut h), ["Start"], "the selection stays");
    press(&mut h, Key::Num1);
    assert_eq!(h.file(), "Start of the passage.\n");
    cmd_option_l(&mut h);
    assert!(menu(&h).is_some());
    std::fs::write(&h.path, "Replacement from disk.\n").unwrap();
    until(&mut h, "the outside change", |h| {
        h.query_by_role_and_label(Role::Label, "Replacement from disk.")
            .is_some()
    });
    assert!(menu(&h).is_none());
    assert_eq!(h.file(), "Replacement from disk.\n");
}

#[test]
fn c_l_and_cmd_option_l_review_the_current_block() {
    let mut h = open(
        "doc.md",
        "First plain paragraph\n\nProse with `inline code` inside.\n\nThird paragraph.\n",
    );
    click_text(&mut h, "First plain");
    comment(&mut h, "Feedback");
    click_text(&mut h, "Prose with");
    press(&mut h, Key::L);
    press(&mut h, Key::Num1);
    click_text(&mut h, "Third");
    cmd_option_l(&mut h);
    press(&mut h, Key::Num1);
    assert_eq!(
        h.file(),
        format!(
            "{{==First plain paragraph==}}{{>>Feedback<<}}\n\n{{==Prose with `inline code` inside.==}}{{>>{EVIDENCE}<<}}\n\n{{==Third paragraph.==}}{{>>{EVIDENCE}<<}}\n"
        )
    );
}

#[test]
fn feedback_inside_a_thread_replies_and_a_selection_wins() {
    let mut h = open(
        "doc.md",
        "{==Whole `inline` anchor==}{>>Existing feedback<<}\n\nSelect only this passage please\n",
    );
    let original = h.file();
    // The current block holds only the thread: c replies.
    press(&mut h, Key::C);
    assert_eq!(h.file(), original, "opening a reply writes nothing");
    compose(&mut h, "From the keyboard");
    select(&mut h, "Whole");
    click(&mut h, Role::Button, "Comment");
    compose(&mut h, "From the menu");
    select(&mut h, "Whole");
    press_with(&mut h, Modifiers::SHIFT, Key::F10);
    click(&mut h, Role::MenuItem, "Add comment");
    compose(&mut h, "From the context menu");
    // A dragged passage takes precedence over the current block.
    select(&mut h, "only this passage");
    press_with(&mut h, Modifiers::SHIFT, Key::C);
    compose(&mut h, "Selection wins");
    assert_eq!(
        h.file(),
        "{==Whole `inline` anchor==}{>>Existing feedback<<}{>>From the keyboard<<}{>>From the menu<<}{>>From the context menu<<}\n\nSelect {==only this passage==}{>>Selection wins<<} please\n"
    );
}

#[test]
fn a_cancelled_composer_leaves_no_target_behind() {
    let mut h = open("doc.md", "First paragraph here.\n\nThird paragraph here.\n");
    let source = h.file();
    select(&mut h, "paragraph");
    press(&mut h, Key::C);
    click(&mut h, Role::Button, "Cancel");
    assert!(h.query_by_role(Role::MultilineTextInput).is_none());
    assert!(copy(&mut h).is_empty(), "the selection goes");
    assert_eq!(h.file(), source);
    click_text(&mut h, "Third");
    comment(&mut h, "On third");
    assert_eq!(
        h.file(),
        "First paragraph here.\n\n{==Third paragraph here.==}{>>On third<<}\n"
    );
}

#[test]
fn a_click_moves_the_target_off_an_earlier_double_click_selection() {
    // A paragraph between keeps the second click clear of the word's menu.
    let mut h = open(
        "doc.md",
        "First paragraph here.\n\nSecond.\n\nThird paragraph here.\n",
    );
    let word = offset(&mut h, "paragraph");
    let at = pos_at(&mut h, word + 2, false);
    h.hover_at(at);
    for _ in 0..2 {
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.step();
    }
    assert_eq!(copy(&mut h), ["paragraph"], "a word is selected");
    click_text(&mut h, "Third");
    assert!(copy(&mut h).is_empty());
    press(&mut h, Key::L);
    press(&mut h, Key::Num1);
    assert_eq!(
        h.file(),
        format!(
            "First paragraph here.\n\nSecond.\n\n{{==Third paragraph here.==}}{{>>{EVIDENCE}<<}}\n"
        )
    );
}

#[test]
fn feedback_on_whitespace_explains_why_nothing_happens() {
    let mut h = open("doc.md", "First paragraph here.\n");
    let from = offset(&mut h, " paragraph");
    drag(&mut h, SourceRange { from, to: from + 1 });
    press(&mut h, Key::C);
    assert!(
        h.query_by_label_contains("Select a passage to comment or label")
            .is_some()
    );
    assert!(h.query_by_role(Role::MultilineTextInput).is_none());
    assert_eq!(h.file(), "First paragraph here.\n");
}

#[test]
fn selecting_part_of_a_long_change_opens_the_full_change_before_deciding() {
    let original = format!("First line. {}Last term.", "More conditions. ".repeat(10));
    let source = format!("Keep {{--{original}--}} here.\n");
    let mut h = open("long.md", &source);
    select(&mut h, "First line.");
    assert!(menu(&h).is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Accept").is_none());
    click(&mut h, Role::Button, "Review full change");
    assert!(menu(&h).is_none());
    h.get_by_label(&format!("Delete:  {original}"));
    assert_eq!(h.file(), source);
    click(&mut h, Role::Button, "Reject suggestion");
    assert_eq!(h.file(), format!("Keep {original} here.\n"));
}

#[test]
fn accepting_from_the_selection_menu_removes_the_suggestions_replies() {
    let mut h = open(
        "doc.md",
        "Keep {++clear wording++}{>>Suggestion reply<<} here.\n\n{==Other passage==}{>>Keep this thread<<}.\n",
    );
    select(&mut h, "clear wording");
    assert!(h.query_by_role_and_label(Role::Button, "Reject").is_some());
    click(&mut h, Role::Button, "Accept");
    assert_eq!(
        h.file(),
        "Keep clear wording here.\n\n{==Other passage==}{>>Keep this thread<<}.\n"
    );
    assert!(menu(&h).is_none() && !focused(&h));
}

#[test]
fn composer_typing_and_undo_stay_in_the_composer() {
    let source = "First block\n\nSecond block\n";
    let mut h = open("doc.md", source);
    press(&mut h, Key::C);
    let typed = "jklcursS,.?";
    h.get_by_role(Role::MultilineTextInput).type_text(typed);
    settle(&mut h);
    assert_eq!(
        h.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some(typed)
    );
    command(&mut h, Key::Z);
    assert_eq!(
        h.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("")
    );
    compose(&mut h, typed);
    let saved = "{==First block==}{>>jklcursS,.?<<}\n\nSecond block\n";
    assert_eq!(h.file(), saved);
    click_text(&mut h, "Second");
    press(&mut h, Key::C);
    h.get_by_role(Role::MultilineTextInput).type_text(typed);
    settle(&mut h);
    command(&mut h, Key::Z);
    assert_eq!(
        h.get_by_role(Role::MultilineTextInput).value().as_deref(),
        Some("")
    );
    click(&mut h, Role::Button, "Cancel");
    assert_eq!(h.file(), saved);
    command(&mut h, Key::Z);
    assert_eq!(h.file(), source);
}

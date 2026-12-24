//! The source editor on its own: reaching the end of a long document, the Markdown keys,
//! keyboard selection and caret motion with undo.
use crate::common::TestWindow;
use egui::{Event, ImeEvent, Key, Modifiers, pos2, vec2};
use egui_kittest::kittest::Queryable;
use readback_gui::{
    edit::SourceEditor,
    theme::{Palette, font_definitions},
};

type Harness = TestWindow<SourceEditor>;

fn harness(text: &str) -> Harness {
    let mut harness = TestWindow(
        egui_kittest::Harness::builder()
            .with_size(vec2(1000.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .with_max_steps(60)
            .with_context_setup(|ctx| ctx.set_fonts(font_definitions()))
            .build_ui_state(
                |ui, view: &mut SourceEditor| {
                    // Somewhere for Tab to move focus to, as the app's bar is.
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "a bare stand-in outside the app"
                    )]
                    let _ = ui.button("Elsewhere");
                    view.show(ui, Palette::of(egui::Theme::Light));
                },
                SourceEditor::new(text),
            ),
    );
    harness.run();
    harness
}

/// The source lines on screen, as the accessibility tree reports them.
fn on_screen(harness: &Harness) -> String {
    harness
        .get_by_label("Markdown source")
        .value()
        .unwrap_or_default()
}

fn text(harness: &Harness) -> String {
    harness.state().text().to_owned()
}

/// Select the word left of the caret with the platform's word key.
fn select_word_left(harness: &mut Harness) {
    let word = if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::CTRL
    };
    harness.key_press_modifiers(Modifiers::SHIFT | word, Key::ArrowLeft);
    harness.run();
}

#[test]
fn the_end_of_a_long_wrapped_document_is_reachable_and_stays_put() {
    // Lines of many lengths, so row estimates differ from the laid-out rows.
    let mut source = String::new();
    for i in 0..3000 {
        source.push_str(&format!("Line {i}: {}\n", "lorem ipsum ".repeat(i % 25)));
    }
    source.push_str("THE LAST LINE");
    let mut harness = harness(&source);
    harness.hover_at(pos2(500.0, 350.0));
    harness.event(crate::common::wheel(10_000_000.0));
    harness.run();
    let end = on_screen(&harness);
    assert!(
        end.ends_with("THE LAST LINE"),
        "scrolled to the end: {end:?}"
    );
    harness.run();
    assert_eq!(
        on_screen(&harness),
        end,
        "the view does not move once there"
    );

    harness.key_press_modifiers(
        Modifiers::COMMAND,
        if cfg!(target_os = "macos") {
            Key::ArrowUp
        } else {
            Key::Home
        },
    );
    harness.run();
    assert!(on_screen(&harness).starts_with("Line 0:"));
    harness.key_press_modifiers(
        Modifiers::COMMAND,
        if cfg!(target_os = "macos") {
            Key::ArrowDown
        } else {
            Key::End
        },
    );
    harness.run();
    assert!(
        on_screen(&harness).ends_with("THE LAST LINE"),
        "the caret's jump is revealed"
    );
}

#[test]
fn a_caret_placed_from_outside_comes_into_view_without_more_input() {
    let mut source = String::new();
    for i in 0..400 {
        source.push_str(&format!("Line {i}\n"));
    }
    source.push_str("THE LAST LINE");
    let mut harness = harness(&source);
    // As the outline and Review's switch to Edit do, between frames.
    let end = source.len();
    harness.state_mut().set_caret(end);
    harness.run();
    assert!(
        on_screen(&harness).ends_with("THE LAST LINE"),
        "the caret's line is in view"
    );
}

#[test]
fn a_caret_never_lands_inside_a_crlf_line_break() {
    let mut placed = harness("ab\r\ncd");
    placed.state_mut().set_caret(3);
    placed.run();
    placed.event(Event::Text("X".into()));
    placed.run();
    assert_eq!(text(&placed), "abX\r\ncd", "placed between \\r and \\n");

    // Another program turns the line endings to CRLF under a caret at a line's end.
    let mut reloaded = harness("ab\ncd");
    reloaded.state_mut().set_caret(2);
    reloaded.run();
    reloaded.state_mut().load("ab\r\ncd");
    reloaded.run();
    reloaded.event(Event::Text("X".into()));
    reloaded.run();
    assert_eq!(text(&reloaded), "abX\r\ncd", "kept through a reload");
}

#[test]
fn enter_continues_a_list_item_and_escape_then_tab_leaves_the_editor() {
    let mut harness = harness("- one");
    harness.state_mut().set_caret(5);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(text(&harness), "- one\n- ");

    // Text an input method commits or a paste after Escape is typing too: Tab still
    // indents. A paste comes with no key event.
    for typed in [
        Event::Ime(ImeEvent::Commit("x".into())),
        Event::Paste("x".into()),
    ] {
        harness.key_press(Key::Escape);
        harness.run();
        harness.event(typed);
        harness.run();
        harness.key_press(Key::Tab);
        harness.run();
        assert_eq!(text(&harness), "- one\n  - x");
        harness.key_press(Key::Backspace);
        harness.run();
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        harness.run();
        assert_eq!(text(&harness), "- one\n- ");
    }

    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press(Key::Tab);
    harness.run();
    harness.event(Event::Text("!".into()));
    harness.run();
    assert_eq!(text(&harness), "- one\n- ");
}

#[test]
fn a_word_selected_with_the_keyboard_is_replaced_by_typing_and_restored_by_undo() {
    let mut harness = harness("alpha beta");
    harness.state_mut().set_caret(10);
    harness.run();
    select_word_left(&mut harness);
    harness.event(Event::Text("gamma".into()));
    harness.run();
    assert_eq!(text(&harness), "alpha gamma");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(text(&harness), "alpha beta");
}

#[test]
fn a_secondary_click_leaves_the_selection_alone() {
    let mut harness = harness("alpha beta");
    harness.state_mut().set_caret(10);
    harness.run();
    select_word_left(&mut harness);
    assert_eq!(
        harness.state().caret(),
        6,
        "precondition: the keyboard selected beta"
    );
    // A secondary click at the start of the text, away from the selection.
    let at = harness.get_by_label("Markdown source").rect().left_top() + vec2(2.0, 6.0);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run();
    harness.event(Event::Text("gamma".into()));
    harness.run();
    assert_eq!(text(&harness), "alpha gamma", "the selection stays");
}

#[test]
fn a_url_pasted_over_selected_text_links_it() {
    let mut harness = harness("See beta");
    harness.state_mut().set_caret(8);
    harness.run();
    select_word_left(&mut harness);
    harness.event(Event::Paste("https://example.com/b\n".into()));
    harness.run();
    assert_eq!(text(&harness), "See [beta](https://example.com/b)");
    harness.event(Event::Paste("https://example.com".into()));
    harness.run();
    assert_eq!(
        text(&harness),
        "See [beta](https://example.com/b)https://example.com",
        "with nothing selected the URL is pasted as is"
    );
}

#[test]
fn consecutive_backspaces_merge_into_one_undo_step() {
    let mut harness = harness("alpha");
    harness.state_mut().set_caret(5);
    harness.run();
    for _ in 0..3 {
        harness.key_press(Key::Backspace);
        harness.run();
    }
    assert_eq!(text(&harness), "al");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(text(&harness), "alpha");
}

#[test]
fn down_after_undo_starts_from_the_column_undo_left_the_caret_at() {
    let mut harness = harness("0123456789\n0123456789\n0123456789");
    harness.state_mut().set_caret(2);
    harness.run();
    harness.event(Event::Text("X".into()));
    harness.run();
    // Down from column 8 of the second line, which keeps that column for the next move.
    harness.state_mut().set_caret(20);
    harness.run();
    harness.key_press(Key::ArrowDown);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        harness.state().caret(),
        2,
        "undo puts the caret after its change"
    );
    harness.key_press(Key::ArrowDown);
    harness.run();
    assert_eq!(harness.state().caret(), 11 + 2, "Down keeps column 2");
}

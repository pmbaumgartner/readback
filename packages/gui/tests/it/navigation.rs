//! Moving through Review: j/k and ,/., the header's steps, waiting-on-you navigation,
//! footnote and heading links and the step back, reading focus, handing the current block
//! over on a manual scroll, and the outline in Review and Edit.
use crate::common::{
    Harness as Window, Session, click, click_text, command, comment, copy, current, current_rect,
    edit_at, editor_text, focused, in_view, mode, name, open, pos, press, press_with, scroll_by,
    settle, type_text, until, until_shows, view,
};
use egui::{Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use readback_gui::{open_documents::Mode, platform::motion};

/// The outline row marked as the current section.
fn current_section(h: &Window) -> Option<String> {
    h.query_by(|n| n.role() == Role::Button && n.data().aria_current().is_some())
        .map(|n| name(&n))
}

/// What the last step announced about the ends of its stops.
fn announced(h: &Window) -> Option<String> {
    h.query_all_by_role(Role::Status)
        .map(|n| name(&n))
        .find(|l| l.contains('\u{b7}') || l.starts_with("No "))
}

/// Assert that the last step announced its place among its stops, such as "(1 of 4)".
fn announces(h: &Window, place: &str) {
    let said = announced(h).unwrap_or_default();
    assert!(said.contains(place), "{said:?} does not say {place:?}");
}

/// Whether reading focus dims the drawn text with this label.
fn dimmed(h: &Window, label: &str) -> bool {
    h.get_by_role_and_label(Role::Label, label)
        .accesskit_node()
        .description()
        .is_some()
}

/// One document in Review with Reduce Motion on, so moves land at once.
fn still(name: &str, source: &str) -> Session {
    let s = open(name, source);
    motion::set_reduced(&s.ctx, true);
    s
}

/// Scroll the document by hand with the wheel.
fn wheel(h: &mut Window, dy: f32) {
    let at = view(h).center();
    scroll_by(h, at, dy);
}

/// Scroll the outline to the heading `name`.
fn outline_to(h: &mut Window, name: &str) {
    h.get_by_role_and_label(Role::Button, name).scroll_to_me();
    until(h, name, |h| {
        let row = h.get_by_role_and_label(Role::Button, name).rect();
        h.ctx.content_rect().contains_rect(row)
    });
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect()
}

#[test]
fn steps_stop_at_the_ends_and_announce_them() {
    let source = "# First\n\n{==Comment==}{>>Feedback<<}\n\n## Last\n\n{++Suggestion++}\n";
    let mut h = still("boundaries.md", source);
    assert_eq!(current(&h), "First");
    // A step past an end is announced and goes nowhere.
    press(&mut h, Key::K);
    assert!(announced(&h).is_some());
    assert_eq!(current(&h), "First");
    press(&mut h, Key::J);
    assert_eq!(announced(&h), None);
    press(&mut h, Key::K);
    announces(&h, "(1 of 4)");
    for _ in 0..3 {
        press(&mut h, Key::J);
    }
    announces(&h, "(4 of 4)");
    press(&mut h, Key::J);
    assert!(announced(&h).is_some());
    assert_eq!(current(&h), "Suggestion");
    for _ in 0..3 {
        press(&mut h, Key::K);
    }
    assert_eq!(current(&h), "First");
    press(&mut h, Key::Period);
    announces(&h, "(1 of 2)");
    assert_eq!(current(&h), "Comment");
    press(&mut h, Key::Comma);
    assert!(announced(&h).is_some());
    assert_eq!(current(&h), "Comment");
    press(&mut h, Key::Period);
    announces(&h, "(2 of 2)");
    press(&mut h, Key::Period);
    assert!(announced(&h).is_some());
    assert_eq!(current(&h), "Suggestion");
    // A modified key is not a navigation key.
    for modifiers in [Modifiers::ALT, Modifiers::COMMAND, Modifiers::CTRL] {
        press_with(&mut h, modifiers, Key::Comma);
        assert_eq!(current(&h), "Suggestion");
    }
    assert_eq!(h.file(), source);
}

#[test]
fn blocks_include_structure_and_follow_clicks_and_the_header_steps() {
    let source = "# Start\n\nIntro\n\n- Parent\n  - Child\n- Sibling\n\n| A | B |\n| - | - |\n| X | Y |\n\n```text\ncode\n```\n\n> Quote\n>\n> More quote\n\n## Next\n\n{==Reviewed==}{>>Existing<<}\n\n{++Suggested++}\n";
    let mut h = still("navigation.md", source);
    assert_eq!(current(&h), "Start");
    click(&mut h, Role::Label, "code");
    assert_eq!(current(&h), "code");
    press(&mut h, Key::J);
    assert_eq!(current(&h), "QuoteMore quote");
    click(&mut h, Role::Button, "Previous block");
    assert_eq!(current(&h), "code");
    click(&mut h, Role::Label, "Start");
    assert!(h.query_by_label_contains("Block 1 of").is_some());
    for expected in [
        "Intro",
        "ParentChild",
        "Child",
        "Sibling",
        "ABXY",
        "code",
        "QuoteMore quote",
    ] {
        click(&mut h, Role::Button, "Next block");
        assert_eq!(squash(&current(&h)), squash(expected));
        let r = current_rect(&h);
        assert!(in_view(&h, r), "{expected} is in view");
    }
    // The header reads the current block's place.
    assert!(h.query_by_label_contains("Block 8 of").is_some());
    press(&mut h, Key::Period);
    assert_eq!(current(&h), "Reviewed");
    press(&mut h, Key::Period);
    assert_eq!(current(&h), "Suggested");
    press(&mut h, Key::Comma);
    assert_eq!(current(&h), "Reviewed");
    assert_eq!(h.file(), source);

    // In Edit the same keys are text.
    edit_at(&mut h, source.len());
    type_text(&mut h, "jk,.fsS");
    h.until_file(&format!("{source}jk,.fsS"));
}

#[test]
fn s_selects_sentences_for_feedback_and_steps_across_blocks_to_the_ends() {
    let source =
        "First claim here. Second claim here. Third claim here.\n\nNext block opens. It ends.\n";
    let mut h = still("sentences.md", source);
    press(&mut h, Key::S);
    press(&mut h, Key::S);
    assert_eq!(copy(&mut h), ["Second claim here."]);
    comment(&mut h, "Shorten");
    let commented = "First claim here. {==Second claim here.==}{>>Shorten<<} Third claim here.\n\nNext block opens. It ends.\n";
    assert_eq!(h.file(), commented);

    // Without a selection, s starts at the current block's first sentence.
    press(&mut h, Key::S);
    announces(&h, "(1 of 5)");
    press_with(&mut h, Modifiers::SHIFT, Key::S);
    assert!(announced(&h).is_some());
    assert_eq!(copy(&mut h), ["First claim here."]);
    // The block's last sentence steps into the next block, which becomes current.
    for _ in 0..3 {
        press(&mut h, Key::S);
    }
    assert_eq!(copy(&mut h), ["Next block opens."]);
    assert_eq!(current(&h), "Next block opens. It ends.");
    press(&mut h, Key::S);
    announces(&h, "(5 of 5)");
    press(&mut h, Key::S);
    assert!(announced(&h).is_some());
    assert_eq!(copy(&mut h), ["It ends."]);
    press_with(&mut h, Modifiers::SHIFT, Key::S);
    press_with(&mut h, Modifiers::SHIFT, Key::S);
    assert_eq!(copy(&mut h), ["Third claim here."]);
    // After a click, s takes the sentence at the caret.
    click_text(&mut h, "ends");
    press(&mut h, Key::S);
    assert_eq!(copy(&mut h), ["It ends."]);
    // A move by keyboard leaves the click behind: s starts the block again.
    click_text(&mut h, "ends");
    press(&mut h, Key::K);
    press(&mut h, Key::J);
    press(&mut h, Key::S);
    assert_eq!(copy(&mut h), ["Next block opens."]);
    assert_eq!(h.file(), commented);
}

#[test]
fn navigation_refreshes_after_a_source_edit_and_save() {
    let source = "{++Only suggestion++}\n";
    let mut h = still("single.md", source);
    press(&mut h, Key::J);
    announces(&h, "(1 of 1)");
    press(&mut h, Key::Period);
    announces(&h, "(1 of 1)");
    press(&mut h, Key::Comma);
    announces(&h, "(1 of 1)");

    edit_at(&mut h, source.len());
    type_text(&mut h, "\n# New heading\n\nLast block\n");
    command(&mut h, Key::E);
    assert_eq!(mode(&h), Mode::Review);
    // Review resumes at the caret's passage, and its index has the new blocks.
    assert_eq!(current(&h), "Last block");
    assert_eq!(current_section(&h).as_deref(), Some("New heading"));
    for _ in 0..3 {
        press(&mut h, Key::K);
    }
    for _ in 0..2 {
        press(&mut h, Key::J);
    }
    announces(&h, "(3 of 3)");
    command(&mut h, Key::S);
    assert_eq!(
        h.file(),
        "{++Only suggestion++}\n\n# New heading\n\nLast block\n"
    );

    std::fs::write(&h.path, "Plain block\n\nSecond block").unwrap();
    until(&mut h, "Review to show the new text", |h| {
        h.query_by_role_and_label(Role::Label, "Second block")
            .is_some()
    });
    click(&mut h, Role::Label, "Second block");
    assert_eq!(current(&h), "Second block");
    press(&mut h, Key::Period);
    announces(&h, "No review items");
}

#[test]
fn waiting_navigation_wraps_and_follows_the_file() {
    let source = [
        "# Draft",
        "{++Author-only proposal++}{>>@ai:codex<<}",
        "{++Discussed proposal++}{>>@ai:codex<<}{>>Concern<<}{>>@ai:codex: Addressed<<}",
        "{>>Question<<}{>>@ai:codex: Answer<<}",
    ]
    .join("\n\n");
    let mut h = still("waiting.md", &source);
    assert!(h.query_by_label("3 waiting on you").is_some());
    let step = |h: &mut Window, name: &str| {
        click(h, Role::Button, name);
        current(h)
    };
    let next = "Next thread waiting on you";
    let previous = "Previous thread waiting on you";
    assert_eq!(step(&mut h, next), "Author-only proposal");
    assert_eq!(step(&mut h, next), "Discussed proposal");
    // The standalone question has no passage of its own: the block before it holds it.
    assert_eq!(step(&mut h, next), "Discussed proposal");
    assert_eq!(step(&mut h, next), "Author-only proposal", "wraps forward");
    assert_eq!(step(&mut h, previous), "Discussed proposal", "wraps back");
    assert_eq!(step(&mut h, previous), "Discussed proposal");
    assert_eq!(step(&mut h, previous), "Author-only proposal");
    assert_eq!(h.file(), source);

    // A reviewer follow-up hands the thread back to the agent.
    std::fs::write(
        &h.path,
        source.replace(
            "{>>@ai:codex<<}\n",
            "{>>@ai:codex<<}{>>Please explain the proposal.<<}\n",
        ),
    )
    .unwrap();
    until_shows(&mut h, "2 waiting on you");
}

/// A question about the whole file has no block to scroll to. From the end
/// of a draft the waiting arrow must still bring its card into view.
#[test]
fn waiting_navigation_returns_to_document_discussion() {
    let source = format!(
        "{{>>@ai:codex: Question: Who is this for?<<}}\n\n{}## Last\n",
        "A paragraph.\n\n".repeat(60)
    );
    let mut h = still("discussion.md", &source);
    click(&mut h, Role::Button, "Last");
    assert_eq!(current(&h), "Last");
    click(&mut h, Role::Button, "Next thread waiting on you");
    let card = h.get_by_role_and_label(Role::Label, "Who is this for?");
    assert!(in_view(&h, card.rect()));
}

#[test]
fn reading_focus_pins_dims_and_is_remembered() {
    let paragraphs: Vec<String> = (0..40).map(|i| format!("Paragraph {i}.")).collect();
    let source = format!(
        "# First\n\n{}\n\n- Parent\n  - Child\n  - Sibling\n\n## Last\n\n{{==End paragraph==}}{{>>Feedback<<}}\n",
        paragraphs.join("\n\n")
    );
    let mut h = still("focus.md", &source);
    assert!(!dimmed(&h, "Paragraph 0."));
    press(&mut h, Key::F);
    assert!(!dimmed(&h, "First"));
    assert!(dimmed(&h, "Paragraph 0."));
    for _ in 0..21 {
        press(&mut h, Key::J);
    }
    assert_eq!(current(&h), "Paragraph 20.");
    let pinned = current_rect(&h);
    assert_at_mark(&h, pinned.center().y);
    assert!(dimmed(&h, "Paragraph 19."));

    // Turning it off leaves the page where it is.
    press(&mut h, Key::F);
    assert!(!dimmed(&h, "Paragraph 19."));
    assert!((current_rect(&h).min.y - pinned.min.y).abs() < 2.0);

    // A nested current block keeps the item holding it readable.
    press(&mut h, Key::F);
    for _ in 0..21 {
        press(&mut h, Key::J);
    }
    assert_eq!(current(&h), "Child");
    assert!(!dimmed(&h, "Child"));
    assert!(!dimmed(&h, "Parent"));
    assert!(dimmed(&h, "Sibling"));
    press(&mut h, Key::Comma);
    press(&mut h, Key::Period);
    assert_eq!(h.file(), source);

    // Both reading focus and the current item are remembered for the next launch.
    let place = current(&h);
    command(&mut h, Key::Q);
    let mut h = h.relaunch();
    assert_eq!(current(&h), place);
    assert!(dimmed(&h, "Paragraph 39."));
    edit_at(&mut h, 0);
    h.key_press(Key::F);
    type_text(&mut h, "f");
    assert!(editor_text(&mut h).starts_with("f# First"));
    command(&mut h, Key::E);
    assert!(
        dimmed(&h, "Paragraph 0."),
        "f in Edit leaves reading focus on"
    );
    press(&mut h, Key::F);
    assert!(!dimmed(&h, "Paragraph 0."));
    let h = h.relaunch();
    assert!(!dimmed(&h, "Paragraph 0."));
}

fn assert_at_mark(h: &Window, y: f32) {
    let mark = view(h).top() + view(h).height() * 0.4;
    assert!((y - mark).abs() < 2.0, "line at {y}, mark at {mark}");
}

#[test]
fn reading_focus_steps_through_tall_code_and_pins_both_document_edges() {
    let source = format!(
        "# Start\n\n```text\nFirst line\n\nNext line\n{}```\n\n# End\n",
        "A long code block line\n".repeat(60)
    );
    let mut h = open("tall.md", &source);
    press(&mut h, Key::F);
    assert_eq!(current(&h), "Start");
    assert_at_mark(&h, current_rect(&h).center().y);
    press(&mut h, Key::F);
    assert_at_mark(&h, current_rect(&h).center().y);
    press(&mut h, Key::F);
    h.key_press(Key::J);
    h.run_steps(1);
    let first = pos(&mut h, "First line");
    assert_at_mark(&h, first.y);
    press(&mut h, Key::ArrowDown);
    let next = pos(&mut h, "Next line");
    assert_at_mark(&h, next.y);
    press(&mut h, Key::ArrowUp);
    assert_eq!(pos(&mut h, "First line"), first);

    motion::set_reduced(&h.ctx, true);
    h.key_press(Key::J);
    h.run_steps(1);
    assert_eq!(current(&h), "End");
    assert_at_mark(&h, current_rect(&h).center().y);
    press(&mut h, Key::ArrowDown);
    assert_at_mark(&h, current_rect(&h).center().y);
    press(&mut h, Key::F);
    assert_at_mark(&h, current_rect(&h).center().y);
    assert_eq!(h.file(), source);
}

#[test]
fn reading_focus_follows_wrapped_text_a_click_reflow_and_comment() {
    let source = format!(
        "{}\n\nLast line.",
        (0..70)
            .map(|i| format!("Marker{i:02} on the boardwalk."))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let mut h = still("wrapped.md", &source);
    press(&mut h, Key::F);
    let first = pos(&mut h, "Marker00");
    assert_at_mark(&h, first.y);
    press(&mut h, Key::ArrowDown);
    let second = pos(&mut h, "Marker00");
    assert!(second.y < first.y - 12.0);
    assert!(current(&h).starts_with("Marker00"));
    press(&mut h, Key::ArrowUp);
    assert_eq!(pos(&mut h, "Marker00"), first);
    click_text(&mut h, "Marker10");
    let clicked = pos(&mut h, "Marker10");
    assert_at_mark(&h, clicked.y);
    h.set_size(egui::vec2(810.0, 450.0));
    settle(&mut h);
    let resized = pos(&mut h, "Marker10");
    assert_at_mark(&h, resized.y);
    comment(&mut h, "Keep the boardwalk.");
    let returned = pos(&mut h, "Marker10");
    assert_at_mark(&h, returned.y);
    assert!(h.file().contains("Keep the boardwalk."));
}

#[test]
fn reading_focus_moves_across_table_rows_once_and_skips_paragraph_gaps() {
    let mut h = still(
        "table.md",
        "Start.\n\n| Name | Count |\n|---|---|\n| Curlew | 7 |\n| Heron | 2 |\n\nEnd.",
    );
    press(&mut h, Key::F);
    for needle in ["Name", "Curlew", "Heron", "End."] {
        press(&mut h, Key::ArrowDown);
        let at = pos(&mut h, needle);
        assert_at_mark(&h, at.y);
    }
    for needle in ["Heron", "Curlew", "Count", "Start."] {
        press(&mut h, Key::ArrowUp);
        let at = pos(&mut h, needle);
        assert_at_mark(&h, at.y);
    }
}

#[test]
fn reading_focus_keeps_the_passage_after_a_block_comment() {
    let source = (0..60)
        .map(|i| format!("Passage {i} needs review."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut h = still("focus-feedback.md", &source);
    press(&mut h, Key::F);
    for _ in 0..20 {
        press(&mut h, Key::J);
    }
    let original = current_rect(&h);
    press(&mut h, Key::J);
    comment(&mut h, "Feedback block");
    assert!(h.file().contains("{>>Feedback block<<}"));
    assert_eq!(current(&h), "Passage 21 needs review.");
    assert!((current_rect(&h).min.y - original.min.y).abs() < 2.0);
    assert!(dimmed(&h, "Passage 20 needs review."));
    press(&mut h, Key::K);
    assert_eq!(current(&h), "Passage 20 needs review.");
}

#[test]
fn a_manual_scroll_keeps_a_visible_tall_block_then_hands_over_in_place() {
    let tall = "A tall paragraph keeps its place while still visible. ".repeat(180);
    let tall = tall.trim();
    let following: Vec<String> = (0..50)
        .map(|i| format!("Following paragraph {i}."))
        .collect();
    let source = format!("{tall}\n\n{}", following.join("\n\n"));
    let mut h = still("tall-scroll.md", &source);
    assert_eq!(current(&h), tall);
    let height = current_rect(&h).height();
    assert!(height > view(&h).height());
    wheel(&mut h, height / 2.0);
    assert_eq!(
        current(&h),
        tall,
        "a partly visible current block stays current"
    );

    // Scroll on until the next block takes over. A block that left the view is no
    // longer drawn as current.
    let mut steps = 0;
    while [tall, ""].contains(&current(&h).as_str()) {
        assert!(steps < 300, "the current block hands over");
        steps += 1;
        wheel(&mut h, 40.0);
    }
    let now = current(&h);
    assert!(now.starts_with("Following paragraph"), "{now}");
    let r = current_rect(&h);
    assert!(in_view(&h, r), "{r:?} in {:?}", view(&h));
    // The block nearest the middle of the view takes over.
    let middle = view(&h).center().y;
    let nearest = following
        .iter()
        .filter_map(|f| {
            h.query_by_role_and_label(Role::Label, f)
                .map(|n| (f.clone(), n.rect()))
        })
        .filter(|(_, r)| in_view(&h, *r))
        .min_by(|a, b| {
            (a.1.center().y - middle)
                .abs()
                .total_cmp(&(b.1.center().y - middle).abs())
        })
        .unwrap()
        .0;
    assert_eq!(now, nearest);
    // Handing over does not move the view.
    settle(&mut h);
    assert_eq!(current_rect(&h), r);
    assert_eq!(h.file(), source);
}

#[test]
fn a_manual_scroll_leaves_an_open_comment_on_its_anchor() {
    let paragraphs: Vec<String> = (0..80)
        .map(|i| format!("Paragraph {i} needs review."))
        .collect();
    let source = format!("{}\n", paragraphs.join("\n\n"));
    let mut h = still("draft-scroll.md", &source);
    press(&mut h, Key::C);
    h.get_by_role(Role::MultilineTextInput)
        .type_text("Keep the original anchor");
    settle(&mut h);
    wheel(&mut h, 400.0);
    let now = current(&h);
    assert!(
        now.starts_with("Paragraph") && now != paragraphs[0],
        "{now}"
    );
    let input = h.get_by_role(Role::MultilineTextInput);
    assert!(input.is_focused());
    assert_eq!(input.value().as_deref(), Some("Keep the original anchor"));
    assert_eq!(h.file(), source);
    command(&mut h, Key::Enter);
    assert_eq!(h.file(), source, "first reveal the offscreen draft");
    assert!(view(&h).contains_rect(h.get_by_role(Role::MultilineTextInput).rect()));
    command(&mut h, Key::Enter);
    h.until_file(&source.replace(
        &paragraphs[0],
        &format!("{{=={}==}}{{>>Keep the original anchor<<}}", paragraphs[0]),
    ));
}

#[test]
fn rapid_steps_in_focus_land_that_many_blocks_ahead() {
    let filler = "This sentence only makes the paragraph tall. ".repeat(25);
    let source = (0..12)
        .map(|i| format!("Paragraph {i}. {}", filler.trim()))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut h = open("rapid-glide.md", &source);
    press(&mut h, Key::F);
    for _ in 0..5 {
        h.key_press(Key::J);
        h.run_steps(1);
    }
    until(&mut h, "the jump to Paragraph 5", |h| {
        current(h).starts_with("Paragraph 5.") && in_view(h, current_rect(h))
    });
    assert_eq!(h.file(), source);
}

#[test]
fn a_chosen_heading_stays_current_after_a_focus_jump() {
    let source = (0..60)
        .map(|i| format!("# Section {i}\n\nBody {i}."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut h = open("smooth-scroll.md", &source);
    press(&mut h, Key::F);
    outline_to(&mut h, "Section 50");
    h.get_by_role_and_label(Role::Button, "Section 50").click();
    // The outline drew before the click landed: it shows the choice from the next frame.
    h.run_steps(1);
    let mut samples = std::collections::BTreeSet::new();
    for _ in 0..40 {
        h.run_steps(1);
        samples.extend(current_section(&h));
    }
    assert_eq!(samples.into_iter().collect::<Vec<_>>(), ["Section 50"]);
    assert_eq!(current(&h), "Section 50");
    assert_at_mark(&h, current_rect(&h).center().y);
    assert!(!focused(&h), "the document has the keys");
    assert_eq!(h.file(), source);
}

#[test]
fn the_outline_counts_review_items_marks_the_section_and_moves_there() {
    let mut source =
        String::from("# One\n\n{==Alpha==}{>>Q<<}\n\n## Sub\n\n{==Beta==}{>>Q2<<}\n\n");
    for i in 0..40 {
        source.push_str(&format!("# Heading {i}\n\nBody {i}.\n\n"));
    }
    let mut h = still("outline.md", &source);
    assert!(h.query_by_label("2 review items").is_some());
    assert!(h.query_by_label("1 review item").is_some());
    assert_eq!(current_section(&h).as_deref(), Some("One"));
    press(&mut h, Key::J);
    press(&mut h, Key::J);
    assert_eq!(current_section(&h).as_deref(), Some("Sub"));

    outline_to(&mut h, "Heading 39");
    click(&mut h, Role::Button, "Heading 39");
    assert_eq!(current(&h), "Heading 39");
    assert_eq!(current_section(&h).as_deref(), Some("Heading 39"));
    let r = current_rect(&h);
    assert!(in_view(&h, r));
    press(&mut h, Key::J);
    assert_eq!(
        current(&h),
        "Body 39.",
        "the document has the keys after choosing"
    );

    // Escape in the outline returns to the document.
    h.get_by_role_and_label(Role::Button, "Heading 38").focus();
    settle(&mut h);
    press(&mut h, Key::Escape);
    assert!(!focused(&h));
    press(&mut h, Key::K);
    assert_eq!(current(&h), "Heading 39");
    assert_eq!(h.file(), source);
}

#[test]
fn edit_keeps_the_outline_on_the_caret_and_moves_the_caret_to_a_chosen_section() {
    let mut h = still("outline.md", "# One\n\nBody one.\n\n# Two\n\nBody two.\n");
    edit_at(&mut h, "# One\n\nBody one.\n\n# Two\n\nBody two.\n".len());
    assert_eq!(current_section(&h).as_deref(), Some("Two"));
    click(&mut h, Role::Button, "One");
    assert_eq!(current_section(&h).as_deref(), Some("One"));
    press(&mut h, Key::End);
    type_text(&mut h, " first");
    assert_eq!(current_section(&h).as_deref(), Some("One first"));
    h.until_file("# One first\n\nBody one.\n\n# Two\n\nBody two.\n");
}

/// Searching must skip the preamble and return the keys to Review or Edit.
/// Taking a different jump after going back abandons the previous forward path.
#[test]
fn a_filtered_heading_jump_joins_outline_history_and_restores_focus() {
    let source = format!(
        "Before.\n\n# Plan\n\n## Cost now\n\n{}## Cost later\n\nLast.\n",
        filler()
    );
    let mut h = still("sections.md", &source);
    command(&mut h, Key::P);
    let search = h.get_by_role_and_label(Role::TextInput, "Go to heading");
    assert!(search.is_focused());
    search.type_text("COST");
    settle(&mut h);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert_eq!(current(&h), "Cost later");
    assert!(in_view(&h, current_rect(&h)));
    assert!(!focused(&h));
    command(&mut h, Key::OpenBracket);
    assert_eq!(current(&h), "Before.");
    click(&mut h, Role::Button, "Plan");
    command(&mut h, Key::CloseBracket);
    assert_eq!(current(&h), "Plan");

    command(&mut h, Key::E);
    command(&mut h, Key::P);
    type_text(&mut h, "later");
    press(&mut h, Key::Enter);
    press(&mut h, Key::End);
    type_text(&mut h, " updated");
    h.until_file(&source.replace("Cost later", "Cost later updated"));
}

#[test]
fn find_steps_through_drawn_matches_and_escape_returns_to_the_document() {
    let mut source = String::from("# Find\n\n");
    for i in 1..=80 {
        let paragraph = match i {
            3 => "Paragraph 3 holds a needle near the top.".to_owned(),
            40 => "Paragraph 40 holds a needle further down.".to_owned(),
            // Review markup splits the word in the source, not where it is drawn.
            75 => "Paragraph 75 holds a ne{==ed==}{>>Split.<<}le under a comment.".to_owned(),
            _ => format!("Paragraph {i} is filler."),
        };
        source.push_str(&paragraph);
        source.push_str("\n\n");
    }
    let mut h = still("find.md", &source);
    command(&mut h, Key::F);
    let field = h.get_by_role_and_label(Role::TextInput, "Find");
    assert!(field.is_focused());
    // Under the header, above the document it searches.
    let header = h.get_by_role_and_label(Role::Group, "Document mode").rect();
    assert!(field.rect().min.y >= header.max.y && field.rect().max.y <= view(&h).min.y);
    field.type_text("needle");
    settle(&mut h);
    assert!(h.query_by_label("3 matches").is_some());

    for expected in [
        "Paragraph 3 ",
        "Paragraph 40 ",
        "Paragraph 75 ",
        "Paragraph 3 ",
    ] {
        press(&mut h, Key::Enter);
        assert!(current(&h).starts_with(expected), "{expected}is current");
        assert!(in_view(&h, current_rect(&h)), "{expected}is in view");
    }
    press_with(&mut h, Modifiers::SHIFT, Key::Enter);
    assert!(current(&h).starts_with("Paragraph 75 "));
    assert!(in_view(&h, current_rect(&h)));
    assert!(h.query_by_label("3 of 3").is_some());

    press(&mut h, Key::Escape);
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Find").is_none(),
        "find closes"
    );
    assert!(!focused(&h), "focus returns to the document");
    press(&mut h, Key::J);
    assert!(current(&h).starts_with("Paragraph 76 "));

    // Cmd+F in the field closes find too.
    let closed = |h: &Window| h.query_by_role_and_label(Role::TextInput, "Find").is_none();
    command(&mut h, Key::F);
    assert!(
        h.get_by_role_and_label(Role::TextInput, "Find")
            .is_focused()
    );
    command(&mut h, Key::F);
    assert!(closed(&h), "Cmd+F closes find from its field");
    assert!(!focused(&h));

    // From the document, Escape closes it as well.
    command(&mut h, Key::F);
    h.query_all_by(|n| n.role() == Role::Label && n.data().aria_current().is_some())
        .next()
        .unwrap()
        .click();
    settle(&mut h);
    assert!(!focused(&h));
    press(&mut h, Key::Escape);
    assert!(closed(&h), "Escape closes find from the document");
    assert_eq!(h.file(), source);
}

#[test]
fn text_size_scales_the_document_and_keeps_the_place() {
    let paragraphs: Vec<String> = (0..80).map(|i| format!("Paragraph {i}.")).collect();
    let source = format!("# Title\n\n{}\n", paragraphs.join("\n\n"));
    let mut h = still("size.md", &source);
    let chrome = |h: &Window| {
        h.get_by_role_and_label(Role::Button, "Keyboard shortcuts")
            .rect()
            .size()
    };
    let paragraph = |h: &Window| {
        h.get_by_role_and_label(Role::Label, "Paragraph 0.")
            .rect()
            .height()
    };
    let (default, header) = (paragraph(&h), chrome(&h));
    // A block at the foot of the view.
    for _ in 0..31 {
        press(&mut h, Key::J);
    }
    assert_eq!(current(&h), "Paragraph 30.");

    // Cmd+= and, as a US layout sends it with Shift, Cmd++.
    command(&mut h, Key::Equals);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Plus);
    let bigger = current_rect(&h).height();
    assert!(bigger > default * 1.1, "{bigger} after {default}");
    assert_eq!(current(&h), "Paragraph 30.");
    assert!(
        in_view(&h, current_rect(&h)),
        "the current block stays in view"
    );
    assert_eq!(chrome(&h), header, "the chrome keeps its size");

    // Cmd+0 returns to the default size.
    #[cfg(target_os = "macos")]
    for event in readback_gui::platform::menu::Item::Key(readback_gui::shortcuts::TEXT_DEFAULT)
        .events(|| None)
    {
        h.event(event);
    }
    #[cfg(not(target_os = "macos"))]
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    settle(&mut h);
    assert!((current_rect(&h).height() - default).abs() < 0.5);

    // Reflow after reducing both dimensions must keep the selected text visible.
    press(&mut h, Key::S);
    h.set_size(egui::vec2(810.0, 450.0));
    settle(&mut h);
    assert_eq!(current(&h), "Paragraph 30.");
    assert!(in_view(&h, current_rect(&h)));
    assert_eq!(copy(&mut h), ["Paragraph 30."]);

    // In Edit, the caret stays in view.
    edit_at(&mut h, source.find("Paragraph 60.").unwrap());
    let shown = |h: &Window| {
        h.get_by_role(Role::MultilineTextInput)
            .accesskit_node()
            .value()
            .unwrap_or_default()
    };
    assert!(shown(&h).contains("Paragraph 60."));
    for _ in 0..4 {
        command(&mut h, Key::Equals);
    }
    assert!(shown(&h).contains("Paragraph 60."));
    assert_eq!(h.file(), source);
}

/// Paragraphs enough to push what follows them out of the first view.
fn filler() -> String {
    (1..=40)
        .map(|i| format!("Filler paragraph {i}.\n\n"))
        .collect()
}

#[test]
fn a_footnote_shows_its_text_and_its_definition_returns_to_the_reference() {
    let source = format!(
        "# Plan\n\nA claim.[^src] More text.\n\n{}[^src]: The source, page 4.\n",
        filler()
    );
    let mut s = open("doc.md", &source);
    s.get_by_role_and_label(Role::Link, "Footnote 1").hover();
    settle(&mut s);
    let note = s.get_by_role_and_label(Role::Tooltip, "Footnote 1");
    assert!(note.query_by_label("The source, page 4.").is_some());

    click(&mut s, Role::Link, "Footnote 1");
    assert_eq!(current(&s), "The source, page 4.");
    assert!(in_view(&s, current_rect(&s)));

    click(&mut s, Role::Button, "Back to reference 1");
    assert!(current(&s).starts_with("A claim."), "{}", current(&s));
    assert!(in_view(&s, current_rect(&s)));
    assert_eq!(s.file(), source);
}

#[test]
fn a_heading_link_goes_to_its_slug_and_back_returns() {
    let source = format!(
        "# Plan\n\nSee [the second design](#design-1) or [nowhere](#nowhere).\n\n## Design\n\nFirst.\n\n{}## Design!\n\nSecond.\n",
        filler()
    );
    let mut s = open("doc.md", &source);
    click(&mut s, Role::Link, "the second design");
    assert_eq!(current(&s), "Design!", "the duplicate's slug");
    assert!(in_view(&s, current_rect(&s)));

    press_with(&mut s, Modifiers::COMMAND, Key::OpenBracket);
    assert!(current(&s).starts_with("See the second design"));
    assert!(in_view(&s, current_rect(&s)));

    click(&mut s, Role::Link, "nowhere");
    assert!(current(&s).starts_with("See the second design"));
    assert_eq!(s.file(), source);

    // A change that adds a block above keeps the current block, and forgets the step
    // back, which would land a block off.
    click(&mut s, Role::Link, "the second design");
    let position = |h: &Window| {
        h.query_all_by_role(Role::Label)
            .map(|n| name(&n))
            .find(|l| l.starts_with("Block "))
    };
    let before = position(&s);
    std::fs::write(&s.path, format!("Inserted.\n\n{source}")).unwrap();
    until(&mut s, "the change on disk", |h| position(h) != before);
    assert_eq!(current(&s), "Design!");
    press_with(&mut s, Modifiers::COMMAND, Key::OpenBracket);
    assert_eq!(current(&s), "Design!");
}

#[test]
fn choosing_a_section_in_the_documents_sheet_closes_it_and_moves_there() {
    let source = "# One\n\nBody one.\n\n# Two\n\nBody two.\n";
    let mut h = crate::common::open_sized("sections.md", source, egui::vec2(1280.0, 860.0));
    motion::set_reduced(&h.ctx, true);
    let sheet_open = |h: &Window| {
        h.query_by_role_and_label(Role::Tab, "sections.md")
            .is_some()
    };
    assert!(!sheet_open(&h), "precondition: the sidebar is not docked");
    click(&mut h, Role::Button, "Documents");
    assert!(sheet_open(&h), "precondition: the sheet is open");
    click(&mut h, Role::Button, "Two");
    assert!(!sheet_open(&h), "the sheet closes once a section is chosen");
    assert_eq!(current(&h), "Two");

    // The picker replaces the sheet. Its Escape dismisses only the search.
    click(&mut h, Role::Button, "Documents");
    click(&mut h, Role::Button, "Go to heading");
    type_text(&mut h, "Absent");
    let picker = h.get_by_role_and_label(Role::Dialog, "Go to heading");
    assert!(picker.query_by_role(Role::Button).is_none());
    press(&mut h, Key::Escape);
    assert!(!sheet_open(&h));
    assert_eq!(current(&h), "Two");

    // In Edit the caret goes to the chosen heading and the editor takes the keys.
    edit_at(&mut h, source.len());
    click(&mut h, Role::Button, "Documents");
    click(&mut h, Role::Button, "One");
    assert!(
        !sheet_open(&h),
        "the sheet closes once a section is chosen in Edit"
    );
    press(&mut h, Key::End);
    type_text(&mut h, " first");
    h.until_file("# One first\n\nBody one.\n\n# Two\n\nBody two.\n");
}

use super::*;
use crossterm::event::KeyCode::*;

fn chord(reader: &mut Reader, code: KeyCode, modifiers: KeyModifiers) -> Result<()> {
    assert!(!reader.key(KeyEvent::new(code, modifiers))?);
    Ok(())
}

#[test]
fn contents_and_help_page_and_jump_to_both_ends() -> Result<()> {
    let source = (0..60)
        .map(|i| format!("## Part {i}\n\nText.\n\n"))
        .collect::<String>();
    // Keep the last visible row for context, except in the tiny panel.
    for (w, h, overlap) in [(80, 24, 1), (40, 12, 1), (22, 7, 0)] {
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, w, h);
        let place = r.place;
        r.key(Char('o').into())?;
        let contents = render(&mut r, w, h);
        let (_, entries) = contents.split_once("Contents").unwrap();
        let visible = entries.matches("Part ").count();
        assert!(visible > 1, "{contents}");
        mouse(&mut r, Mouse::ScrollDown, (3, 5))?;
        assert_eq!(r.outline.selected, 1);
        mouse(&mut r, Mouse::ScrollUp, (3, 5))?;
        assert_eq!(r.outline.selected, 0);
        assert_eq!(r.place, place);
        let page = visible - overlap;
        r.key(PageDown.into())?;
        assert_eq!(r.outline.selected, page, "{w}x{h}");
        let next = render(&mut r, w, h);
        let selected = next
            .lines()
            .find_map(|line| line.trim().strip_prefix('›'))
            .unwrap_or_else(|| panic!("No selected heading in\n{next}"));
        assert_eq!(selected.trim(), format!("Part {page}"), "{next}");
        r.key(Char(' ').into())?;
        assert_eq!(r.outline.selected, page * 2);
        for up in [PageUp, Char('b')] {
            r.key(up.into())?;
        }
        assert_eq!(r.outline.selected, 0);
        // Pages stop at the ends; single steps still wrap.
        r.key(PageUp.into())?;
        assert_eq!(r.outline.selected, 0);
        for (end, start) in [(End, Home), (Char('G'), Char('g'))] {
            r.key(end.into())?;
            assert_eq!(r.outline.selected, 59);
            assert!(render(&mut r, w, h).contains("Part 59"));
            r.key(PageDown.into())?;
            assert_eq!(r.outline.selected, 59);
            r.key(start.into())?;
            assert_eq!(r.outline.selected, 0);
        }
        r.key(Up.into())?;
        assert_eq!(r.outline.selected, 59);
        r.key(Esc.into())?;

        r.key(Char('?').into())?;
        render(&mut r, w, h);
        let page = r.panel_rows - overlap;
        r.key(PageDown.into())?;
        assert_eq!(r.scroll, page.min(r.max_scroll));
        r.key(Char('G').into())?;
        assert_eq!(r.scroll, r.max_scroll);
        r.key(Home.into())?;
        assert_eq!(r.scroll, 0);
    }
    Ok(())
}

#[test]
fn comment_and_search_boxes_share_line_editing_keys() -> Result<()> {
    let ctrl = KeyModifiers::CONTROL;
    for field in ["c", "/"] {
        let (_dir, mut r) = fixture("Text.")?;
        render(&mut r, 54, 16);
        keys(&mut r, field)?;
        r.paste("one two 🦊雪  ");
        chord(&mut r, Char('w'), ctrl)?;
        assert_eq!(r.input.text, "one two ");
        chord(&mut r, Backspace, KeyModifiers::ALT)?;
        assert_eq!(r.input.text, "one ");
        chord(&mut r, Char('a'), ctrl)?;
        r.paste("A ");
        chord(&mut r, Char('w'), ctrl)?;
        assert_eq!((r.input.text.as_str(), r.input.cursor), ("one ", 0));
        chord(&mut r, Char('w'), ctrl)?;
        chord(&mut r, Char('e'), ctrl)?;
        // An unknown chord does nothing.
        chord(&mut r, Char('x'), ctrl)?;
        r.paste("Z");
        assert_eq!(r.input.text, "one Z");
        chord(&mut r, Char('u'), ctrl)?;
        assert_eq!(r.input.text, "");
    }
    Ok(())
}

#[test]
fn word_shortcuts_replace_a_path_in_every_text_box() -> Result<()> {
    let alt = KeyModifiers::ALT;
    let ctrl = KeyModifiers::CONTROL;
    for (back, forward, modifier) in [
        (Char('b'), Char('f'), alt),
        (KeyCode::Left, Right, alt),
        (KeyCode::Left, Right, ctrl),
    ] {
        for field in ["c", "Q", "/", "e"] {
            let (_dir, mut r) = fixture("Check src/main.rs again.")?;
            render(&mut r, 54, 16);
            keys(&mut r, field)?;
            if field == "e" {
                chord(&mut r, Char('e'), ctrl)?;
            } else {
                r.paste("Check src/main.rs again.");
            }
            for at in ["Check src/main.rs ", "Check "] {
                chord(&mut r, back, modifier)?;
                assert_eq!(r.input.cursor, at.len(), "{field} {modifier:?} {back:?}");
            }
            chord(&mut r, Char('d'), alt)?;
            r.paste("src/lib.rs");
            chord(&mut r, forward, modifier)?;
            assert_eq!(r.input.text, "Check src/lib.rs again.");
            assert_eq!(r.input.cursor, r.input.text.len());
            assert_eq!(disk(&r)?, "Check src/main.rs again.");
        }
    }
    Ok(())
}

#[test]
fn reply_shortcuts_respect_graphemes_line_breaks_and_restore() -> Result<()> {
    let source = "{==Text.==}{>>@ai:test: Why?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    keys(&mut r, "c")?;
    let ctrl = KeyModifiers::CONTROL;
    chord(&mut r, Char('d'), ctrl)?;
    assert!(matches!(r.mode, Mode::Compose { reply: Some(_), .. }));
    r.paste("e\u{301}👩‍💻 delete this even if the line wraps\r\nKeep this?");
    render(&mut r, 22, 7);
    chord(&mut r, Char('a'), ctrl)?;
    chord(&mut r, Char('f'), ctrl)?;
    assert_eq!(r.input.cursor, "e\u{301}".len());
    chord(&mut r, Char('d'), ctrl)?;
    chord(&mut r, Char('b'), ctrl)?;
    assert_eq!(r.input.cursor, 0);
    assert!(r.input.text.starts_with("e\u{301} delete"));
    chord(&mut r, Char('f'), ctrl)?;
    for _ in 0..2 {
        chord(&mut r, Char('k'), ctrl)?;
        assert_eq!(r.input.text, "e\u{301}\nKeep this?");
    }
    keys(&mut r, "\x1bu")?;
    assert_eq!(r.input.cursor, "e\u{301}".len());
    assert_eq!(disk(&r)?, source);
    save(&mut r)?;
    assert_eq!(
        r.revision.doc().items[0].thread.last().unwrap().content,
        "e\u{301}\nKeep this?"
    );
    Ok(())
}

#[test]
fn word_deletion_matches_movement_from_inside_a_word_and_across_whitespace() -> Result<()> {
    let (_dir, mut r) = fixture("Text.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "c")?;
    let alt = KeyModifiers::ALT;
    r.paste("  🦊雪\n  one.two   ");
    chord(&mut r, Char('b'), alt)?;
    assert_eq!(r.input.cursor, "  🦊雪\n  ".len());
    chord(&mut r, Char('b'), alt)?;
    assert_eq!(r.input.cursor, 2);
    chord(&mut r, Char('f'), KeyModifiers::CONTROL)?;
    chord(&mut r, Char('d'), alt)?;
    assert_eq!(r.input.text, "  🦊\n  one.two   ");
    chord(&mut r, Char('d'), alt)?;
    assert_eq!(r.input.text, "  🦊   ");
    chord(&mut r, Char('d'), alt)?;
    chord(&mut r, Char('d'), alt)?;
    assert_eq!(r.input.text, "  🦊");
    // The spacing vowel sign forms one grapheme with the space before it.
    r.paste(" \u{93e}word");
    chord(&mut r, Char('w'), KeyModifiers::CONTROL)?;
    assert_eq!(r.input.text, "  🦊 \u{93e}");
    Ok(())
}

#[test]
fn an_edit_shares_the_line_editing_keys() -> Result<()> {
    let ctrl = KeyModifiers::CONTROL;
    let (_dir, mut r) = fixture("one two three")?;
    render(&mut r, 54, 16);
    keys(&mut r, "e")?;
    chord(&mut r, Char('e'), ctrl)?;
    chord(&mut r, Char('w'), ctrl)?;
    assert_eq!(r.input.text, "one two ");
    chord(&mut r, Backspace, KeyModifiers::ALT)?;
    assert_eq!(r.input.text, "one ");
    chord(&mut r, Char('a'), ctrl)?;
    r.paste("A ");
    assert_eq!(r.input.text, "A one ");
    // Only the text before the cursor goes.
    chord(&mut r, Char('u'), ctrl)?;
    assert_eq!((r.input.text.as_str(), r.input.cursor), ("one ", 0));
    for modifiers in [ctrl, KeyModifiers::ALT] {
        chord(&mut r, Char('x'), modifiers)?;
    }
    assert_eq!((r.mode, r.input.text.as_str()), (Mode::Edit, "one "));

    // A selected match counts as the word, and stays when the text before it goes.
    for (key, modifiers, left) in [
        ('w', ctrl, "one  three"),
        ('d', ctrl, "one  three"),
        ('d', KeyModifiers::ALT, "one  three"),
        ('k', ctrl, "one  three"),
        ('u', ctrl, "two three"),
    ] {
        let (_dir, mut r) = fixture("one two three")?;
        render(&mut r, 54, 16);
        keys(&mut r, "/two\ne")?;
        assert!(r.input.selected_to.is_some());
        chord(&mut r, Char(key), modifiers)?;
        assert_eq!((r.input.text.as_str(), r.input.selected_to), (left, None));
    }
    Ok(())
}

#[test]
fn moving_collapses_a_match_and_ctrl_k_preserves_crlf() -> Result<()> {
    // The match ends inside a word. Neither moving one letter nor skipping
    // the whole word should happen until the selection has collapsed.
    let source = "one twosome three\r\nfour.";
    for (key, modifiers, at) in [
        (KeyCode::Left, KeyModifiers::NONE, "one "),
        (Right, KeyModifiers::NONE, "one two"),
        (Char('b'), KeyModifiers::ALT, "one "),
        (Char('f'), KeyModifiers::ALT, "one two"),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 54, 16);
        keys(&mut r, "/two\ne")?;
        chord(&mut r, key, modifiers)?;
        assert_eq!((r.input.cursor, r.input.selected_to), (at.len(), None));
        chord(&mut r, Char('k'), KeyModifiers::CONTROL)?;
        assert_eq!(r.input.text, format!("{at}\r\nfour."));
    }
    Ok(())
}

#[test]
fn a_formatted_match_requires_a_move_before_shortcuts_can_delete() -> Result<()> {
    let source = "A **long** day.";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "/long day\ne")?;
    let ctrl = KeyModifiers::CONTROL;
    let alt = KeyModifiers::ALT;
    for (key, mods) in [('d', ctrl), ('d', alt), ('k', ctrl), ('x', ctrl)] {
        chord(&mut r, Char(key), mods)?;
        assert!(r.input.manual_pending);
        assert_eq!(r.input.text, source);
    }
    chord(&mut r, Right, ctrl)?;
    assert!(!r.input.manual_pending);
    chord(&mut r, Char('d'), alt)?;
    assert_eq!(r.input.text, "A **long**");
    Ok(())
}

#[test]
fn ctrl_c_closes_every_text_box_and_ctrl_y_keeps_a_draft_open() -> Result<()> {
    let ctrl = KeyModifiers::CONTROL;
    for open in ["/", "c", "e"] {
        let (_dir, mut r) = fixture("Text.")?;
        render(&mut r, 60, 16);
        let place = r.place;
        keys(&mut r, open)?;
        chord(&mut r, Char('c'), ctrl)?;
        assert_eq!((r.mode, r.place), (Mode::Read, place), "{open}");
    }
    for open in ["c", "e"] {
        let (_dir, mut r) = fixture("Text.")?;
        render(&mut r, 60, 16);
        keys(&mut r, open)?;
        r.paste("Draft ");
        let (mode, text) = (r.mode, r.input.text.clone());
        chord(&mut r, Char('y'), ctrl)?;
        assert!(render(&mut r, 60, 16).contains("Copy requested"), "{open}");
        assert_eq!((r.mode, &r.input.text), (mode, &text));
    }
    Ok(())
}

#[test]
fn pasted_line_breaks_survive_saving_and_undo_wherever_the_comment_lands() -> Result<()> {
    let paste = "First:\r\n- one\r- two\n\nLast\ttab.";
    let expected = "First:\n- one\n- two\n\nLast tab.";
    for source in [
        "Plain words.",
        "Plain words.\r\n\r\nMore.\r\n",
        "- List item\n- Another",
        "> Quoted words.\n\nAfter.",
        "{==Marked==}{>>@ai:test: Question: Why?<<}",
        "| A | B |\n| - | - |\n| c | d |\n\nAfter.",
        "```\ncode\n```\n\nAfter.",
        "# Heading\n\nAfter.",
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 60, 20);
        keys(&mut r, "c")?;
        r.paste(paste);
        assert_eq!(r.input.text, expected);
        let blocks = r.revision.doc().blocks.len();
        let screen = render(&mut r, 60, 20);
        assert!(
            screen.contains("- one\n") && screen.contains("- two\n"),
            "{screen}"
        );
        r.key(Enter.into())?;
        assert!(!r.revision.doc().has_errors(), "{source}");
        assert_eq!(r.revision.doc().blocks.len(), blocks, "{:?}", disk(&r)?);
        let saved = &r.revision.doc().items[0].thread.last().unwrap().content;
        assert_eq!(saved.replace("\r\n", "\n"), expected, "{source}");
        keys(&mut r, "u")?;
        assert_eq!(disk(&r)?, source);
    }
    // Search has one line, so a break there is still a space.
    let (_dir, mut r) = fixture("one two")?;
    render(&mut r, 60, 20);
    keys(&mut r, "/")?;
    r.paste("one\ntwo");
    assert_eq!(r.search.matches.len(), 1);
    Ok(())
}

#[test]
fn edit_arrows_keep_the_display_column_across_lines() -> Result<()> {
    let (_dir, mut r) = fixture("雪ab\r\ncdef")?;
    render(&mut r, 54, 16);
    keys(&mut r, "e")?;
    // One step across 雪 puts the caret two cells into the line.
    r.key(Right.into())?;
    r.key(Down.into())?;
    keys(&mut r, "!")?;
    r.key(Up.into())?;
    keys(&mut r, "?\n")?;
    assert_eq!(disk(&r)?, "雪a?b\r\ncd!ef");
    Ok(())
}

#[test]
fn arrows_move_between_comment_lines() -> Result<()> {
    let (_dir, mut r) = fixture("Text.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "c")?;
    r.paste("abcd\nef\nghij");
    r.key(Up.into())?;
    assert_eq!(r.input.cursor, "abcd\nef".len());
    r.key(Up.into())?;
    assert_eq!(r.input.cursor, "ab".len());
    r.key(Down.into())?;
    r.key(Down.into())?;
    assert_eq!(r.input.cursor, "abcd\nef\ngh".len());
    r.key(Down.into())?;
    assert_eq!(r.input.cursor, "abcd\nef\ngh".len());
    Ok(())
}

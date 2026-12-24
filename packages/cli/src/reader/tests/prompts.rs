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
    for (w, h) in [(80, 24), (40, 12), (22, 7)] {
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, w, h);
        let place = r.place;
        r.key(Char('o').into())?;
        render(&mut r, w, h);
        mouse(&mut r, Mouse::ScrollDown, (3, 5))?;
        assert_eq!(r.outline.selected, 1);
        mouse(&mut r, Mouse::ScrollUp, (3, 5))?;
        assert_eq!(r.outline.selected, 0);
        assert_eq!(r.place, place);
        let page = r.panel_page();
        r.key(PageDown.into())?;
        assert_eq!(r.outline.selected, page, "{w}x{h}");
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
        let page = r.panel_page();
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
    for (key, left) in [('w', "one  three"), ('u', "two three")] {
        let (_dir, mut r) = fixture("one two three")?;
        render(&mut r, 54, 16);
        keys(&mut r, "/two\ne")?;
        assert!(r.input.selected_to.is_some());
        chord(&mut r, Char(key), ctrl)?;
        assert_eq!((r.input.text.as_str(), r.input.selected_to), (left, None));
    }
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

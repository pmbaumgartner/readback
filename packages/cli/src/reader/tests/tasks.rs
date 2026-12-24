use super::*;

#[test]
fn removing_the_last_suggestion_restores_task_controls() -> Result<()> {
    let source = "- [ ] Ship\n\nWe {~~wait~>leave~~}{>>@ai:test<<}.\n";
    for (decision, verb) in [("a", "leave"), ("x", "wait")] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 39, 14);
        keys(&mut r, "p.")?;
        assert_eq!(r.side, Projection::Proposed);
        keys(&mut r, decision)?;
        keys(&mut r, "\ng")?;
        let saved = format!("- [ ] Ship\n\nWe {verb}.\n");
        assert_eq!(disk(&r)?, saved);
        assert_eq!(r.side, Projection::Original);
        assert!(phone(&mut r, &[KeyCode::Enter])?.contains("Check task"));
        keys(&mut r, "\x1bT")?;
        assert_eq!(disk(&r)?, saved.replace("[ ]", "[x]"));
        let page = render(&mut r, 80, 20);
        tap(&mut r, &page, "☑")?;
        assert_eq!(disk(&r)?, saved);
    }
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 39, 14);
    keys(&mut r, "p")?;
    fs::write(
        r.revision.snapshot().path.as_path(),
        "- [ ] Ship\n\nWe leave.\n",
    )?;
    r.reload()?;
    keys(&mut r, "gT")?;
    assert_eq!(disk(&r)?, "- [x] Ship\n\nWe leave.\n");
    Ok(())
}

#[test]
fn tap_the_box_and_undo_without_moving_the_passage() -> Result<()> {
    let source = "1. [ ] Print the site list.\r\n2. [X] Pick up the gate key.{>>Why?<<}\r\n3. [ ] Check the batteries in the recorder.\r\n";
    for width in [22, 38, 103, 104, 132] {
        let (_dir, mut r) = fixture(source)?;
        let before = render(&mut r, width, 11);
        let (x, y) = cell(&before, "☑");
        let hit = Some(pointer::Target::Task(1));
        assert_eq!(r.pointer.at((x, y).into()), hit);
        assert_eq!(r.pointer.at((x + 1, y).into()), hit);
        assert_ne!(r.pointer.at((x - 1, y).into()), hit);
        assert_ne!(r.pointer.at((x + 2, y).into()), hit);
        mouse(&mut r, Mouse::Down(Left), (x, y))?;
        mouse(&mut r, Mouse::Up(Left), (x + 1, y))?;
        let saved = render(&mut r, width, 11);
        assert!(saved.contains("Unchecked · saved"), "{saved}");
        assert_eq!(r.place.point.block, 1);
        assert!(r.place.marked);
        assert_eq!(cell(&saved, "☐ Pick"), (x, y));
        assert_eq!(disk(&r)?, source.replace("[X]", "[ ]"));
        let word = cell(&saved, "Pick");
        mouse(&mut r, Mouse::Down(Left), word)?;
        mouse(&mut r, Mouse::Drag(Left), (word.0 + 4, word.1))?;
        assert!(!mouse(&mut r, Mouse::Up(Left), word)?);
        assert_eq!(r.mode, Mode::Read);
        tap(&mut r, &saved, "Undo")?;
        assert_eq!(disk(&r)?, source);
        let undone = render(&mut r, width, 11);
        assert_eq!(cell(&undone, "☑"), (x, y));
        tap(&mut r, &undone, "Pick")?;
        assert_eq!(r.mode, Mode::Note(0));
        assert_eq!(r.revision.snapshot().content, source);
    }
    Ok(())
}

#[test]
fn shift_t_follows_the_tapped_box_unless_a_line_is_pinned() -> Result<()> {
    let source = "- [ ] Alpha\n- [ ] Beta\n";
    let (_dir, mut r) = fixture(source)?;
    // Start with no mark, then tap a different box while Alpha is marked.
    for (label, checked) in [
        ("☐ Alpha", "- [x] Alpha\n- [ ] Beta\n"),
        ("☐ Beta", "- [ ] Alpha\n- [x] Beta\n"),
    ] {
        let screen = render(&mut r, 54, 16);
        tap(&mut r, &screen, label)?;
        assert_eq!(disk(&r)?, checked);
        frame(&mut r, 54, 16);
        keys(&mut r, "T")?;
        assert_eq!(disk(&r)?, source, "{label}");
    }

    keys(&mut r, "gf")?;
    let before = render(&mut r, 54, 16);
    let mark = cell(&before, "▎");
    tap(&mut r, &before, "☐ Beta")?;
    let after = render(&mut r, 54, 16);
    assert_eq!(disk(&r)?, "- [ ] Alpha\n- [x] Beta\n");
    assert_eq!(cell(&after, "▎"), mark);
    assert_eq!(cell(&after, "Alpha").1, mark.1);
    keys(&mut r, "T")?;
    assert_eq!(disk(&r)?, "- [x] Alpha\n- [x] Beta\n");
    Ok(())
}

#[test]
fn only_the_marked_task_toggles_even_on_a_wrapped_duplicate() -> Result<()> {
    let source = "- [ ] same\n  - [ ] same same same same same same same same\n- [ ] same\n\n```md\n- [ ] sample\n```";
    let (_dir, mut r) = fixture(source)?;
    let key = KeyCode::Char;
    phone(&mut r, &[key('T')])?;
    assert_eq!(r.revision.snapshot().content, source);
    let before = phone(&mut r, &[key('j'), key('f'), KeyCode::Down])?;
    let place = r.place;
    assert_eq!(place.point.block, 1);
    assert!(place.point.byte > 0);
    assert!(before.contains("☐ same"), "{before}");
    let shifted = KeyEvent::new(key('T'), KeyModifiers::SHIFT);
    r.key(shifted)?;
    r.key(KeyEvent {
        kind: KeyEventKind::Repeat,
        ..shifted
    })?;
    let saved = render(&mut r, 38, 11);
    assert!(saved.contains("Checked · saved    u Undo"), "{saved}");
    assert_eq!(place, r.place);
    assert_eq!(cell(&saved, "▎"), cell(&before, "▎"));
    assert_eq!(
        r.revision.snapshot().content,
        source.replace("  - [ ]", "  - [x]")
    );
    phone(&mut r, &[key('T')])?;
    assert_eq!(r.revision.snapshot().content, source);
    phone(&mut r, &[key('f'), key('G'), key('T')])?;
    assert_eq!(r.place.point.block, 3);
    assert_eq!(r.revision.snapshot().content, source);
    Ok(())
}

#[test]
fn task_menu_and_help_share_the_shortcut_but_typing_and_held_keys_ignore_it() -> Result<()> {
    let source = "- [ ] task";
    let (_dir, mut r) = fixture(source)?;
    keys(&mut r, "g\n")?;
    for code in [KeyCode::Char('T'), KeyCode::Enter] {
        r.key(KeyEvent::new_with_kind(
            code,
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ))?;
    }
    let menu = render(&mut r, 38, 11);
    assert!(menu.contains("T Check task"), "{menu}");
    assert_eq!(r.revision.snapshot().content, source);
    tap(&mut r, &menu, "Check task")?;
    assert_eq!(r.revision.snapshot().content, "- [x] task");
    keys(&mut r, "\n")?;
    assert!(render(&mut r, 38, 11).contains("T Uncheck task"));
    // Some terminals send the shifted key as a lowercase letter with a modifier.
    r.key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::SHIFT))?;
    assert_eq!(r.revision.snapshot().content, source);
    keys(&mut r, "\nT")?;
    assert_eq!(r.revision.snapshot().content, "- [x] task");
    keys(&mut r, "u?T")?;
    assert!(render(&mut r, 38, 24).contains("Shift+T"));
    keys(&mut r, "\x1bcT")?;
    assert_eq!(r.input.text, "T");
    assert_eq!(r.revision.snapshot().content, source);
    Ok(())
}

#[test]
fn protected_task_markers_open_the_suggestion_and_preview_offers_original() -> Result<()> {
    let source = "- {~~[ ]~>[x]~~} one\n- [ ] two";
    let (_dir, mut r) = fixture(source)?;
    let screen = render(&mut r, 38, 11);
    tap(&mut r, &screen, "☐ one")?;
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "T\x1bp")?;
    let preview = render(&mut r, 38, 11);
    tap(&mut r, &preview, "☐ two")?;
    let message = render(&mut r, 38, 11);
    tap(&mut r, &message, "p Show original")?;
    assert_eq!(r.side, Projection::Original);
    assert_eq!(r.revision.snapshot().content, source);
    keys(&mut r, "gjTpu")?;
    assert_eq!(
        r.revision.snapshot().content,
        source.replace("[ ] two", "[x] two")
    );
    keys(&mut r, "pu")?;
    assert_eq!(r.revision.snapshot().content, source);
    Ok(())
}

#[test]
fn task_presses_do_not_survive_resize_or_reload() -> Result<()> {
    let source = "- [ ] task\n- [ ] other";
    let (_dir, mut r) = fixture(source)?;
    let point = cell(&render(&mut r, 38, 11), "☐ task");
    // Changing only the height keeps the same target and avoids a width reflow.
    mouse(&mut r, Mouse::Down(Left), point)?;
    assert_eq!(cell(&render(&mut r, 38, 12), "☐ task"), point);
    assert!(!mouse(&mut r, Mouse::Up(Left), point)?);
    assert_eq!(disk(&r)?, source);

    mouse(&mut r, Mouse::Down(Left), point)?;
    fs::write(r.revision.snapshot().path.as_path(), "- [ ] replacement")?;
    r.reload()?;
    // Keep the size. A resize would cancel the press on its own.
    render(&mut r, 38, 12);
    assert!(!mouse(&mut r, Mouse::Up(Left), point)?);
    assert_eq!(disk(&r)?, "- [ ] replacement");
    Ok(())
}

#[test]
fn an_unrelated_error_does_not_block_live_reload_or_taps() -> Result<()> {
    let (_dir, mut r) = fixture("# Draft\n\n- [ ] Old")?;
    frame(&mut r, 54, 16);
    r.notice = Notice::Error(keys(&mut r, "e").unwrap_err().to_string());
    fs::write(r.revision.snapshot().path.as_path(), "# Draft\n\n- [ ] New")?;
    r.file_event(None);
    assert!(r.should_reload());
    r.reload()?;
    let screen = render(&mut r, 54, 16);
    tap(&mut r, &screen, "☐ New")?;
    assert_eq!(disk(&r)?, "# Draft\n\n- [x] New");
    Ok(())
}

#[test]
fn conflicts_cancel_the_toggle_without_mutating_the_snapshot() -> Result<()> {
    let (_dir, mut r) = fixture("- [ ] original")?;
    render(&mut r, 38, 11);
    keys(&mut r, "g")?;
    let before = r.revision.snapshot().clone();
    fs::write(r.revision.snapshot().path.as_path(), "- [ ] newer")?;
    let error = keys(&mut r, "T").unwrap_err();
    assert!(error.to_string().contains("reload"));
    assert_eq!(r.revision.snapshot(), &before);
    assert_eq!(disk(&r)?, "- [ ] newer");
    r.file_event(None);
    assert!(!r.should_reload());
    r.key(KeyCode::Esc.into())?;
    assert!(r.should_reload());
    r.reload()?;
    assert_eq!(r.revision.snapshot().content, "- [ ] newer");
    Ok(())
}

#[test]
fn checking_a_partly_visible_task_keeps_its_box_where_it_was_tapped() -> Result<()> {
    let source = format!(
        "{}- [ ] A task that needs to wrap over two rows here.\n- [ ] Next",
        "- [ ] other\n".repeat(7)
    );
    let (_dir, mut r) = fixture(&source)?;
    let before = render(&mut r, 38, 11);
    let point = cell(&before, "☐ A task");
    tap(&mut r, &before, "☐ A task")?;
    let after = render(&mut r, 38, 11);
    assert_eq!(point, cell(&after, "☑ A task"), "{before}\n{after}");
    tap(&mut r, &after, "Undo")?;
    assert_eq!(point, cell(&render(&mut r, 38, 11), "☐ A task"));
    Ok(())
}

#[test]
fn quiet_focus_keeps_the_same_line_in_place_in_a_small_pane() -> Result<()> {
    let (_dir, mut r) = fixture("- [ ] first\n- [ ] second\n- [ ] third")?;
    for width in [22, 38] {
        for height in [7, 9, 11] {
            r.quiet = true;
            r.focus = true;
            r.place.marked = true;
            let before = render(&mut r, width, height);
            let point = cell(&before, "☐ first");
            r.key(KeyCode::Char('T').into())?;
            let saved = render(&mut r, width, height);
            assert_eq!(point, cell(&saved, "☑ first"), "{before}\n{saved}");
            tap(&mut r, &saved, "Undo")?;
            assert_eq!(point, cell(&render(&mut r, width, height), "☐ first"));
            r.notice = Notice::None;
        }
    }
    Ok(())
}

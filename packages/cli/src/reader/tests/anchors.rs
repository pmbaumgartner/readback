use super::*;
use jump::Reply;

#[test]
fn reply_requires_a_current_discussion_by_shortcut_menu_and_tap() -> Result<()> {
    let source = "First.\n\n{==Beta==}{>>Please comment<<}";
    let updated = "First.\n\nGamma.";
    for stale in [false, true] {
        for route in ["shortcut", "menu", "tap"] {
            let (_dir, mut r) = fixture(source)?;
            frame(&mut r, 54, 16);
            keys(&mut r, ".")?;
            let point = cell(&render(&mut r, 54, 16), "Reply");
            if route == "menu" {
                keys(&mut r, "\n")?;
            }
            if stale {
                fs::write(r.revision.snapshot().path.as_path(), updated)?;
                r.file_event(None);
            }
            let screen = render(&mut r, 54, 16);
            let before = r.mode;
            match route {
                "shortcut" => keys(&mut r, "c")?,
                "menu" => keys(&mut r, "\n")?,
                _ => {
                    mouse(&mut r, Mouse::Down(Left), point)?;
                    mouse(&mut r, Mouse::Up(Left), point)?;
                }
            }
            assert_eq!(screen.contains("Reply"), !stale, "{route}: {screen}");
            if stale {
                assert_eq!(r.mode, before, "{route}: {screen}");
                assert!(screen.contains("Esc reload"), "{screen}");
                keys(&mut r, "\x1b")?;
                assert!(r.should_reload());
                r.reload()?;
                assert!(r.revision.doc().items.is_empty());
            } else {
                assert!(
                    matches!(r.mode, Mode::Compose { reply: Some(0), .. }),
                    "{route}: {screen}"
                );
            }
            assert_eq!(disk(&r)?, if stale { updated } else { source });
        }
    }
    Ok(())
}

#[test]
fn a_stale_reply_shortcut_leaves_the_kept_draft_for_after_reload() -> Result<()> {
    let thread = "{==Beta==}{>>Please comment<<}";
    let (_dir, mut r) = fixture(thread)?;
    frame(&mut r, 54, 16);
    keys(&mut r, ".cMy reply")?;
    fs::write(
        r.revision.snapshot().path.as_path(),
        format!("First.\n\n{thread}"),
    )?;
    r.file_event(None);
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, ".")?;

    let updated = format!("Revised.\n\n{thread}");
    fs::write(r.revision.snapshot().path.as_path(), &updated)?;
    r.file_event(None);
    keys(&mut r, "c")?;
    assert_eq!(r.mode, Mode::Note(0));
    assert_eq!(r.draft.as_ref().unwrap().input.text, "My reply");
    keys(&mut r, "\x1b")?;
    assert!(r.should_reload());
    r.reload()?;
    keys(&mut r, ".c")?;
    assert_eq!(r.input.text, "My reply");
    assert_eq!(r.mode.item(), Some(0));
    assert_eq!(disk(&r)?, updated);
    Ok(())
}

#[test]
fn a_passage_draft_requires_a_unique_unchanged_target_in_both_revisions() -> Result<()> {
    for (before, after) in [
        ("Alpha.\n\nBeta.", "Beta."),
        ("Alpha.", "Alpha.\n\nAlpha."),
        ("Alpha.\n\nAlpha.", "Alpha."),
        ("[Alpha](old)", "[Alpha](new)"),
        ("Alpha.", "{==Alpha.==}{>>New discussion<<}"),
    ] {
        let (_dir, mut r) = fixture(before)?;
        frame(&mut r, 54, 16);
        keys(&mut r, "cAbout Alpha")?;
        fs::write(r.revision.snapshot().path.as_path(), after)?;
        r.file_event(None);
        keys(&mut r, "\x1b")?;
        r.reload()?;
        keys(&mut r, "c")?;
        let panel = render(&mut r, 22, 7);
        for label in ["Move draft here?", "From", "To"] {
            assert!(panel.contains(label), "{panel}");
        }
        keys(&mut r, "\x1bc\n")?;
        assert_eq!(r.input.text, "About Alpha");
        assert_eq!(disk(&r)?, after);
        keys(&mut r, "\n")?;
        assert!(disk(&r)?.contains("About Alpha"));
    }
    Ok(())
}

#[test]
fn a_second_change_invalidates_the_pending_draft_destination() -> Result<()> {
    let (_dir, mut r) = fixture("Alpha.\n\nBeta.\n\nGamma.")?;
    frame(&mut r, 54, 16);
    keys(&mut r, "cAbout Alpha")?;
    fs::write(r.revision.snapshot().path.as_path(), "Beta.\n\nGamma.")?;
    r.file_event(None);
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, "c")?;
    assert!(render(&mut r, 54, 16).contains("To “Beta.”"));

    fs::write(r.revision.snapshot().path.as_path(), "Gamma.")?;
    r.file_event(None);
    keys(&mut r, "\n")?;
    assert!(matches!(r.mode, Mode::Reattach { .. }));
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, "c")?;
    let panel = render(&mut r, 54, 16);
    assert!(
        panel.contains("From “Alpha.”") && panel.contains("To “Gamma.”"),
        "{panel}"
    );
    keys(&mut r, "\n")?;
    assert_eq!(r.input.text, "About Alpha");
    assert_eq!(disk(&r)?, "Gamma.");
    Ok(())
}

#[test]
fn a_passage_draft_follows_an_insertion_without_an_extra_prompt() -> Result<()> {
    let (_dir, mut r) = fixture("Alpha.\n\nBeta.")?;
    frame(&mut r, 54, 16);
    keys(&mut r, "cAbout Alpha")?;
    let after = "New.\n\nAlpha.\n\nBeta.";
    fs::write(r.revision.snapshot().path.as_path(), after)?;
    r.file_event(None);
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, "c")?;
    assert_eq!(r.input.text, "About Alpha");
    assert_eq!(disk(&r)?, after);
    keys(&mut r, "\n")?;
    assert_eq!(disk(&r)?, "New.\n\n{==Alpha.==}{>>About Alpha<<}\n\nBeta.");
    Ok(())
}

#[test]
fn opening_at_a_nested_duplicate_overrides_resume_once() -> Result<()> {
    let source = format!(
        "# Plan\n\n## Start\n\nSaved paragraph.\n\n{}### Café!\n\nFirst.\n\n### *Café*\n\nSecond.\n\n{}## End",
        "Intro.\n\n".repeat(30),
        "Text.\n\n".repeat(25)
    );
    let (dir, mut first) = fixture(&source)?;
    let store = Store::new(&dir.path().join("terminal"));
    frame(&mut first, 80, 24);
    keys(&mut first, "jj")?;
    first.remember(&store);

    for (w, h) in [(46, 18), (80, 24), (132, 30)] {
        let mut r = Reader::new(first.revision.snapshot().clone());
        r.start_at = Some(initial_heading(r.revision.doc(), "café-1")?);
        r.resume(&store);
        let screen = render(&mut r, w, h);
        assert!(
            screen.contains("Second.") && !screen.contains("First."),
            "{screen}"
        );
        assert_eq!(r.place.top, r.page.starts[r.place.point.block]);
        assert_eq!(r.current_heading(), Some(r.place.point.block));
        let mark = r.return_place.unwrap();
        assert_eq!(r.page.blocks[mark.point.block].text, "Saved paragraph.");
        assert_eq!(r.visit("café-1"), Reply::Landed);
        assert_eq!(r.return_place, Some(mark));
        frame(&mut r, 132, 30);
        r.key(KeyCode::Backspace.into())?;
        assert!(render(&mut r, 132, 30).contains("Saved paragraph."));
        assert_eq!(r.place.point, first.place.point);
        assert!(r.return_place.is_none());
    }
    Ok(())
}

#[test]
fn live_jump_preserves_focus_and_returns_to_the_wrapped_line_after_reflow() -> Result<()> {
    let source = format!(
        "# Plan\n\n{}\n\n## Later\n\nQuestions.\n\n{}",
        "Here is one more line of this long paragraph. ".repeat(35),
        "Filler.\n\n".repeat(30)
    );
    let (_dir, mut r) = fixture(&source)?;
    r.focus = true;
    frame(&mut r, 46, 18);
    for _ in 0..12 {
        r.key(KeyCode::Down.into())?;
        frame(&mut r, 46, 18);
    }
    let origin = r.place;
    assert!(origin.point.byte > 0);
    assert_eq!(r.visit("later"), Reply::Landed);
    frame(&mut r, 46, 18);
    assert!(r.focus && r.place.marked);
    assert_eq!(r.visit("later"), Reply::Landed);
    assert_eq!(r.return_place, Some(origin));
    let at_heading = r.place;
    assert_eq!(r.visit("unknown"), Reply::Missing);
    assert_eq!(r.place, at_heading);
    assert_eq!(r.return_place, Some(origin));
    frame(&mut r, 132, 30);
    r.key(KeyCode::Backspace.into())?;
    frame(&mut r, 132, 30);
    assert_eq!(r.place.point, origin.point);
    assert!(r.return_place.is_none());
    Ok(())
}

#[test]
fn live_jump_never_interrupts_input_or_follows_a_save() -> Result<()> {
    for action in ["e", "c", "/", "o", "i"] {
        let (_dir, mut r) = fixture("First paragraph.\n\n## Later\n\nLast.")?;
        frame(&mut r, 54, 16);
        keys(&mut r, action)?;
        r.paste("In progress");
        let screen = render(&mut r, 54, 16);
        let state = (r.mode, r.place, r.input.cursor, r.input.text.clone());
        assert_eq!(r.visit("later"), Reply::Busy);
        assert_eq!(
            state,
            (r.mode, r.place, r.input.cursor, r.input.text.clone())
        );
        assert_eq!(render(&mut r, 54, 16), screen);
        if action == "c" {
            keys(&mut r, "\n")?;
            assert!(disk(&r)?.contains("In progress"));
            assert_eq!(r.place.point.block, 0);
            assert!(r.return_place.is_none());
        }
    }
    Ok(())
}

#[test]
fn a_jump_cannot_redirect_restored_input_to_another_passage() -> Result<()> {
    let (_dir, mut r) = fixture("First paragraph.\n\n## Later\n\nLast.")?;
    frame(&mut r, 54, 16);
    keys(&mut r, "c")?;
    r.paste("For the first paragraph");
    keys(&mut r, "\x1b")?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(r.visit("later"), Reply::Busy);
    keys(&mut r, "u\n")?;
    assert_eq!(r.revision.doc().items[0].block, Some(0));
    Ok(())
}

#[test]
fn live_jump_checks_a_fresh_revision_and_leaves_conflicts_alone() -> Result<()> {
    let (_dir, mut r) = fixture("# Draft\n\nStart.")?;
    frame(&mut r, 54, 16);
    fs::write(
        r.revision.snapshot().path.as_path(),
        "# Draft\n\nStart.\n\n## New",
    )?;
    r.disk = DiskState::Conflict;
    r.notice = Notice::Error("Conflict".into());
    assert_eq!(r.visit("new"), Reply::Busy);
    assert!(matches!(&r.notice, Notice::Error(message) if message == "Conflict"));
    assert!(!r.revision.snapshot().content.contains("New"));
    r.disk = DiskState::Current;
    r.notice = Notice::None;
    assert_eq!(r.visit("new"), Reply::Landed);
    assert_eq!(r.page.blocks[r.place.point.block].text, "New");
    Ok(())
}

#[test]
fn hidden_heading_never_lands_on_the_next_visible_block() -> Result<()> {
    let source = "# Draft\n\n{++## Pending++}\n\nVisible paragraph.\n\n## End";
    let (_dir, mut r) = fixture(source)?;
    frame(&mut r, 54, 16);
    assert!(layout::heading_source(r.revision.doc(), "pending").is_some());
    assert!(initial_heading(r.revision.doc(), "pending").is_err());
    let origin = r.place;
    assert_eq!(r.visit("pending"), Reply::Missing);
    assert_eq!(r.place, origin);
    r.side = Projection::Proposed;
    r.layout(49);
    assert_eq!(r.visit("pending"), Reply::Landed);
    assert_eq!(r.page.blocks[r.place.point.block].text, "Pending");
    Ok(())
}

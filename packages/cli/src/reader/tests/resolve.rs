use super::*;

#[test]
fn resolving_a_thread_keeps_the_passage_and_continues_review() -> Result<()> {
    let discussion = "{==**Tuesday**==}{>>Q: Why?<<}{>>@ai:test: No trains on Monday.<<}";
    let source = format!(
        "# Plan\r\n\r\n{{==Leave==}}{{>>Check time<<}} on {discussion} for {{~~Rome~>Paris~~}}{{>>@ai:test<<}}.\r\n"
    );
    for (direction, next) in [('.', 1), (',', 0)] {
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, 54, 16);
        let place = r.place;
        keys(&mut r, "..ax")?;
        assert_eq!(r.mode, Mode::Note(1));
        keys(&mut r, "r")?;
        let preview = render(&mut r, 54, 16);
        assert!(
            preview.contains("Remove 2 comments from the file?"),
            "{preview}"
        );
        assert!(preview.contains("No trains on Monday."), "{preview}");
        r.key(KeyEvent::new_with_kind(
            KeyCode::Enter,
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ))?;
        assert_eq!(disk(&r)?, source);
        keys(&mut r, "\x1b")?;
        assert_eq!(r.mode, Mode::Note(1));
        assert_eq!(disk(&r)?, source);
        keys(&mut r, "r\n")?;
        assert_eq!(r.mode, Mode::Read);
        assert_eq!(r.place, place);
        assert_eq!(disk(&r)?, source.replace(discussion, "**Tuesday**"));
        let saved = render(&mut r, 80, 24);
        assert!(saved.contains("1 for you · 1 for agent"), "{saved}");
        keys(&mut r, &direction.to_string())?;
        assert_eq!(r.mode, Mode::Note(next));
        keys(&mut r, "\x1bu")?;
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn resolve_and_undo_are_tappable_in_a_panel_inline_and_in_the_margin() -> Result<()> {
    let source = "Keep this.{>>First<<}{>>@ai:test: Second<<}{>>Third<<}";
    for (width, height) in [
        (22, 7),
        (22, 11),
        (33, 11),
        (34, 11),
        (37, 11),
        (68, 38),
        (104, 24),
        (132, 24),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, width, height);
        r.key(KeyCode::Char('.').into())?;
        let mut screen = render(&mut r, width, height);
        if height == 7 {
            assert!(screen.contains("c Reply  ↵ Menu"), "{screen}");
            tap(&mut r, &screen, "↵ Menu")?;
            screen = render(&mut r, width, height);
        }
        let at = cell(&screen, "r Resolve");
        tap(&mut r, &screen, "r Resolve")?;
        let preview = render(&mut r, width, height);
        assert!(
            preview.contains("Remove 3 comments") || preview.contains("Remove all 3?"),
            "{preview}"
        );
        assert_ne!(at.1, cell(&preview, "Resolve & save").1, "{preview}");
        assert_eq!(disk(&r)?, source);
        tap(&mut r, &preview, "Resolve & save")?;
        assert_eq!(disk(&r)?, "Keep this.");
        assert!(r.revision.doc().items.is_empty());
        let saved = render(&mut r, width, height);
        tap(&mut r, &saved, "u Undo")?;
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn only_the_selected_comment_thread_can_be_resolved() -> Result<()> {
    let suggestion = "{~~one~>two~~}{>>@ai:test<<}{>>Keep this discussion<<}";
    let source = format!("{suggestion} or {{==three==}}{{>>@ai:test: Q: Which?<<}}");
    let (_dir, mut r) = fixture(&source)?;
    render(&mut r, 68, 26);
    keys(&mut r, ".r")?;
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "\nr")?;
    let menu = render(&mut r, 68, 26);
    assert!(
        menu.contains("Accept…") && !menu.contains("Resolve"),
        "{menu}"
    );
    keys(&mut r, "\x1b")?;
    let open = render(&mut r, 68, 26);
    tap(&mut r, &open, "Resolve…")?;
    let preview = render(&mut r, 68, 26);
    assert!(
        preview.contains("Remove 1 comment from the file?"),
        "{preview}"
    );
    tap(&mut r, &preview, "Cancel")?;
    assert_eq!(r.mode, Mode::Note(1));
    keys(&mut r, "\n")?;
    let menu = render(&mut r, 68, 26);
    tap(&mut r, &menu, "Resolve thread…")?;
    assert_eq!(disk(&r)?, source);
    keys(&mut r, "\n")?;
    assert_eq!(disk(&r)?, format!("{suggestion} or three"));
    Ok(())
}

#[test]
fn a_reply_arriving_during_confirmation_prevents_resolution() -> Result<()> {
    let source = "{==Draft==}{>>@ai:test: Ready?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, ".\nr")?;
    assert_eq!(r.mode, Mode::Decide(0, Decision::Resolve));
    let updated = format!("{source}{{>>New reply<<}}");
    fs::write(r.revision.snapshot().path.as_path(), &updated)?;
    assert!(r.key(KeyCode::Enter.into()).is_err());
    assert!(r.changed());
    assert_eq!(disk(&r)?, updated);
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, ".")?;
    assert_eq!(r.revision.doc().items[0].thread.len(), 2);
    Ok(())
}

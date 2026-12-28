use super::*;
use crate::reader::action::Action;
use ratatui_core::style::{Color, Modifier};

fn interrupt(reader: &mut Reader) -> Result<bool> {
    reader.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
}

#[test]
fn menu_and_shortcut_require_the_same_editable_text() -> Result<()> {
    for (source, editable) in [
        ("A [link](here.md) and **emphasis**.", true),
        ("See this[^a].\n\n[^a]: A note.", false),
        ("See ![image](missing.png) here.", false),
        ("{==Marked.==}{>>A note<<}", false),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 60, 16);
        keys(&mut r, "g")?;
        let offered = r.actions(None).iter().any(|a| matches!(a, Action::Edit));
        assert_eq!(offered, editable, "{source}");
        assert_eq!(keys(&mut r, "e").is_ok(), offered, "{source}");
        assert_eq!(r.mode == Mode::Edit, offered);
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn nearby_blocks_are_never_passage_write_targets() -> Result<()> {
    for (source, moves, selected) in [
        ("First[^1].\n\nSecond.\n\n[^1]: Third.\n", "jj", "Third."),
        ("- Parent\n  - Child\n\n  Child\n\nAfter.\n", "jj", "Child"),
        ("- Parent\n  - Child\n\n  Tail\n", "", "Parent"),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 54, 16);
        keys(&mut r, moves)?;
        assert!(r.page.blocks[r.place.point.block].text.contains(selected));
        assert!(r.actions(None).iter().all(|action| !matches!(
            action,
            Action::Edit | Action::Comment | Action::Question(None)
        )));
        assert!(keys(&mut r, "e").is_err());
        keys(&mut r, "c")?;
        assert_eq!(r.mode, Mode::Read);
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn the_nested_child_is_still_an_exact_target_between_parent_fragments() -> Result<()> {
    let source = "- Parent\n  - Child\n\n  Child\n\nAfter.\n";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "jeNew ")?;
    save(&mut r)?;
    assert_eq!(disk(&r)?, source.replacen("Child", "New Child", 1));
    keys(&mut r, "cWhy?\n")?;
    assert_eq!(
        disk(&r)?,
        source.replacen("Child", "{==New Child==}{>>Why?<<}", 1)
    );
    Ok(())
}

#[test]
fn edits_cannot_redefine_links_or_hide_metadata_outside_the_paragraph() -> Result<()> {
    let source =
        "{==See [site].==}{>>Must review<<}\n\nLast paragraph.\n\n[site]: https://old.example\n";
    for (source, open, paste) in [
        (source, "je", "[site]: https://new.example\n"),
        ("Text.", "e", "---\nextra: hidden\n---\n"),
        ("Text.", "e", "[unused]: /other\n"),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 54, 16);
        keys(&mut r, open)?;
        r.paste(paste);
        assert!(save(&mut r).is_err(), "{paste}");
        assert_eq!(r.mode, Mode::Edit);
        assert!(r.input.text.starts_with(paste));
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn edits_can_shift_task_markers_and_reviewed_links() -> Result<()> {
    let source = "Text.\n\n- [x] Done\n\n{==See [site].==}{>>Must review<<}\n\n[site]: /old\n";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "e")?;
    r.paste("More\n");
    save(&mut r)?;
    assert_eq!(disk(&r)?, format!("More\n{source}"));
    Ok(())
}

#[test]
fn conflicting_edits_require_visible_confirmation_to_discard() -> Result<()> {
    use KeyCode::*;
    use crossterm::event::KeyEventKind;
    for open in ["e", "\n\n"] {
        let (_dir, mut r) = fixture("Original.")?;
        render(&mut r, 39, 14);
        keys(&mut r, open)?;
        r.paste("雪 🦊 ");
        let cursor = r.input.cursor;
        fs::write(r.revision.snapshot().path.as_path(), "New on disk.")?;
        r.file_event(None);
        for width in [22, 39, 40, 41, 80] {
            let warning = render(&mut r, width, 7);
            assert!(
                warning.contains("^Y copy") && warning.contains("Esc discard"),
                "{warning}"
            );
            r.key(Esc.into())?;
            let confirm = render(&mut r, width, 7);
            for label in ["Discard edit", "Esc Keep editing"] {
                assert!(confirm.contains(label), "{confirm}");
            }
            assert!(
                confirm.contains("Enter Discard edit") || confirm.contains("↵ Discard edit"),
                "{confirm}"
            );
            r.key(Esc.into())?;
            assert_eq!(r.mode, Mode::Edit);
            assert_eq!(r.input.text, "雪 🦊 Original.");
            assert_eq!(r.input.cursor, cursor);
        }
        assert!(!interrupt(&mut r)?);
        assert!(render(&mut r, 22, 7).contains("↵ Discard edit"));
        render(&mut r, 39, 6);
        for key in [Enter, Esc, Enter] {
            assert!(!r.key(key.into())?);
        }
        assert!(!interrupt(&mut r)?);
        assert_eq!(r.mode, Mode::Edit);
        assert_eq!(r.input.text, "雪 🦊 Original.");
        assert!(render(&mut r, 39, 14).contains("^Y copy"));
        for key in [
            KeyEvent::new(Enter, KeyModifiers::ALT),
            KeyEvent::new_with_kind(Enter, KeyModifiers::NONE, KeyEventKind::Repeat),
        ] {
            r.key(Esc.into())?;
            assert!(render(&mut r, 39, 14).contains("Discard edit"));
            r.key(key)?;
            assert_eq!(r.mode, Mode::Edit);
            assert_eq!(r.input.text, "雪 🦊 Original.");
            assert_eq!(r.input.cursor, cursor);
            assert_eq!(disk(&r)?, "New on disk.");
        }
        assert!(!interrupt(&mut r)?);
        assert!(render(&mut r, 39, 14).contains("Discard edit"));
        r.key(Enter.into())?;
        assert_eq!(r.mode, Mode::Read);
        assert!(r.changed());
        r.reload()?;
        assert_eq!(disk(&r)?, "New on disk.");
        assert_eq!(r.revision.snapshot().content, "New on disk.");
    }
    Ok(())
}

#[test]
fn comment_shortcut_checks_the_destination_before_typing() -> Result<()> {
    let (_dir, mut r) = fixture("")?;
    let screen = phone(&mut r, &[KeyCode::Char('c')])?;
    assert_eq!(r.mode, Mode::Read);
    assert!(screen.contains("No passage"), "{screen}");

    let source = "Support will reply {~~quickly~>today~~}{>>@ai:test<<}{>>@ai:test: Deadline.<<}.";
    let (_dir, mut r) = fixture(source)?;
    let screen = phone(&mut r, &[KeyCode::Char('c')])?;
    assert!(
        screen.contains("Reply") && screen.contains("Deadline."),
        "{screen}"
    );
    keys(&mut r, "Which timezone?\n")?;
    assert_eq!(r.revision.doc().items.len(), 1);
    assert_eq!(
        r.revision.doc().items[0].thread[1].content,
        "Which timezone?"
    );

    let source = "The {==red==}{>>Why red?<<} {==cat==}{>>Why a cat?<<}.";
    let (_dir, mut r) = fixture(source)?;
    let screen = phone(&mut r, &[KeyCode::Char('c')])?;
    assert!(
        screen.contains("choose note") && screen.contains("c reply"),
        "{screen}"
    );
    assert_eq!(r.mode, Mode::Note(0));
    assert_eq!(disk(&r)?, source);
    phone(&mut r, &[KeyCode::Right, KeyCode::Char('c')])?;
    keys(&mut r, "A tabby.\n")?;
    assert_eq!(r.revision.doc().items[0].thread.len(), 1);
    assert_eq!(r.revision.doc().items[1].thread[1].content, "A tabby.");
    Ok(())
}

#[test]
fn ctrl_c_cancels_a_comment_and_offers_it_back() -> Result<()> {
    let source = "Opening.\n\n{==Target.==}{>>@ai:test: Question: Why?<<}";
    for open in ["c", ".c"] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 40, 12);
        keys(&mut r, open)?;
        let mode = r.mode;
        r.paste("Keep 🦊 this");
        assert!(!interrupt(&mut r)?);
        assert!(render(&mut r, 22, 7).contains("u restore draft"));
        keys(&mut r, "u")?;
        assert_eq!(r.mode, mode);
        assert_eq!(r.input.text, "Keep 🦊 this");
        assert_eq!(disk(&r)?, source);
    }
    // With nothing to lose, Ctrl+C still quits.
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    assert!(interrupt(&mut r)?);
    Ok(())
}

#[test]
fn quitting_with_a_kept_draft_needs_a_second_key() -> Result<()> {
    let kept = || -> Result<(TempDir, Reader)> {
        let (dir, mut r) = fixture("Original.")?;
        render(&mut r, 40, 12);
        keys(&mut r, "c")?;
        r.paste("Which version?");
        fs::write(r.revision.snapshot().path.as_path(), "Revised.")?;
        r.file_event(None);
        assert!(!interrupt(&mut r)?);
        r.reload()?;
        assert!(r.draft.is_some());
        Ok((dir, r))
    };
    let q = KeyCode::Char('q');
    for (width, height) in [(80, 24), (40, 12), (22, 7)] {
        let (_dir, mut r) = kept()?;
        render(&mut r, width, height);
        assert!(!r.key(q.into())?);
        let screen = render(&mut r, width, height);
        for hint in ["Draft not saved", "q quit", "c resume"] {
            assert!(screen.contains(hint), "{width}x{height}\n{screen}");
        }
        assert_eq!(r.pointer.at(cell(&screen, "q quit").into()), None);
        assert_eq!(
            r.pointer.at(cell(&screen, "c resume").into()),
            Some(pointer::Target::Key(KeyCode::Char('c')))
        );
        assert!(r.key(q.into())?);
    }

    let (_dir, mut r) = kept()?;
    // Another command withdraws the question.
    assert!(!r.key(q.into())?);
    keys(&mut r, "j")?;
    assert!(!r.key(q.into())?);
    keys(&mut r, "c")?;
    assert!(matches!(r.mode, Mode::Reattach { .. }));
    keys(&mut r, "\n")?;
    assert_eq!(r.input.text, "Which version?");

    // Ctrl+C works from every panel, so it returns to the page to ask.
    for panel in ["?", "i", "s", "/", "\n"] {
        let (_dir, mut r) = kept()?;
        keys(&mut r, panel)?;
        if panel == "/" {
            // It closes the search box first, like any text box.
            assert!(!interrupt(&mut r)?);
            assert_eq!(r.mode, Mode::Read);
        }
        assert!(!interrupt(&mut r)?);
        assert_eq!(r.mode, Mode::Read);
        assert!(render(&mut r, 40, 12).contains("Draft not saved"));
        assert!(interrupt(&mut r)?);
    }
    Ok(())
}

#[test]
fn an_empty_comment_does_not_block_quitting_at_the_resize_prompt() -> Result<()> {
    for text in ["", "   "] {
        let (_dir, mut r) = fixture("Start here.")?;
        frame(&mut r, 40, 12);
        keys(&mut r, "c")?;
        r.paste(text);
        assert!(render(&mut r, 40, 6).contains("^C quit"));
        assert!(interrupt(&mut r)?);
    }
    Ok(())
}

#[test]
fn a_pane_too_small_to_ask_keeps_the_draft_open() -> Result<()> {
    let (_dir, mut r) = fixture("Start here.")?;
    render(&mut r, 40, 12);
    keys(&mut r, "c")?;
    r.paste("Keep this");
    assert!(render(&mut r, 40, 6).contains("Draft open · enlarge pane"));
    assert!(!interrupt(&mut r)?);
    render(&mut r, 40, 12);
    assert_eq!(r.input.text, "Keep this");
    keys(&mut r, "\x1b")?;
    assert!(render(&mut r, 40, 6).contains("^C quit"));
    assert!(interrupt(&mut r)?);
    Ok(())
}

#[test]
fn color_depth_follows_the_environment() {
    let depth = |vars: &[(&str, &str)]| {
        Depth::detect(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    };
    let xterm = ("TERM", "xterm-256color");
    assert_eq!(depth(&[]), Depth::Indexed);
    assert_eq!(depth(&[xterm]), Depth::Indexed);
    assert_eq!(
        depth(&[xterm, ("TERM_PROGRAM", "Apple_Terminal")]),
        Depth::Indexed
    );
    for full in [
        ("COLORTERM", "truecolor"),
        ("COLORTERM", "24bit"),
        ("TERM_PROGRAM", "rex"),
        ("TERM_PROGRAM", "cmux"),
        ("TERM", "xterm-kitty"),
        ("TERM", "xterm-direct"),
    ] {
        assert_eq!(depth(&[full]), Depth::True, "{full:?}");
        assert_eq!(depth(&[full, ("NO_COLOR", "")]), Depth::True);
        assert_eq!(depth(&[full, ("NO_COLOR", "1")]), Depth::None);
    }
}

/// The RGB value xterm defines for a fixed palette index.
pub(super) fn xterm(color: Color) -> [u8; 3] {
    let Color::Indexed(i @ 16..) = color else {
        panic!("expected a fixed palette index, got {color:?}");
    };
    if i >= 232 {
        return [8 + 10 * (i - 232); 3];
    }
    let i = i - 16;
    [i / 36, i / 6 % 6, i % 6].map(|step| if step == 0 { 0 } else { 55 + 40 * step })
}

#[test]
fn indexed_colors_are_the_nearest_and_keep_text_readable() -> Result<()> {
    let (_dir, mut r) = fixture("Text.")?;
    r.depth = Depth::Indexed;
    let convert = |r: &Reader, color| {
        let mut cell = Buffer::empty(Rect::new(0, 0, 1, 1));
        cell[(0, 0)].fg = color;
        r.depth.apply(&r.palette, &mut cell);
        cell[(0, 0)].fg
    };
    let distance = |a: [u8; 3], b: [u8; 3]| -> u32 {
        a.iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .sum()
    };
    for rgb in (0..=255u8).step_by(15).flat_map(|r| {
        (0..=255u8)
            .step_by(15)
            .flat_map(move |g| (0..=255u8).step_by(15).map(move |b| [r, g, b]))
    }) {
        let found = convert(&r, Color::Rgb(rgb[0], rgb[1], rgb[2]));
        let best = (16..=255)
            .map(|i| distance(rgb, xterm(Color::Indexed(i))))
            .min()
            .unwrap();
        assert_eq!(distance(rgb, xterm(found)), best, "{rgb:?} -> {found:?}");
    }

    for theme in [Theme::Light, Theme::Dark] {
        r.palette = Palette::new(theme);
        let p = &r.palette;
        for (ink, paper) in [
            (p.text, p.surface),
            (p.text, p.selected),
            (p.text, p.find_match),
            (p.text, p.highlight),
            (p.text, p.addition),
            (p.text, p.deletion),
            (p.text, p.addition_active),
            (p.text, p.deletion_active),
            (p.selection_text, p.selection),
            (p.secondary, p.code),
            (p.muted, p.surface),
            (p.accent, p.selected),
            (p.heading, p.surface),
            (p.comment, p.surface),
            (p.reviewer, p.surface),
            (p.agent, p.surface),
            (p.success, p.surface),
            (p.danger, p.surface),
            (p.warning, p.surface),
        ] {
            let contrast = contrast(xterm(convert(&r, ink)), xterm(convert(&r, paper)));
            assert!(
                contrast >= 4.5,
                "{theme:?} {ink:?} on {paper:?}: {contrast}"
            );
        }
        for state in [
            p.selected,
            p.selection,
            p.find_match,
            p.highlight,
            p.code,
            p.addition_active,
            p.deletion_active,
        ] {
            assert_ne!(convert(&r, state), convert(&r, p.surface), "{theme:?}");
        }
    }
    Ok(())
}

#[test]
fn without_color_attributes_mark_matches_and_the_open_passage() -> Result<()> {
    let source = "Find **one** and one.\n\n{==Target.==}{>>@ai:test: Question: Why?<<}";
    for theme in [Theme::Light, Theme::Dark] {
        let (_dir, mut r) = fixture(source)?;
        r.palette = Palette::new(theme);
        r.depth = Depth::None;
        render(&mut r, 54, 16);
        keys(&mut r, "/one")?;
        let mut screen = Buffer::empty(Rect::new(0, 0, 54, 16));
        r.paint(&mut screen);
        let colorless = |screen: &Buffer| {
            screen
                .content
                .iter()
                .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
        };
        assert!(colorless(&screen));
        let marked = |screen: &Buffer, modifier| -> String {
            screen
                .content
                .iter()
                .filter(|c| c.modifier.contains(modifier))
                .map(|c| c.symbol())
                .collect()
        };
        assert_eq!(marked(&screen, Modifier::REVERSED), "one");
        assert_eq!(marked(&screen, Modifier::UNDERLINED), "one");

        keys(&mut r, "\x1b.")?;
        let mut screen = Buffer::empty(Rect::new(0, 0, 54, 16));
        r.paint(&mut screen);
        assert!(colorless(&screen));
        assert!(marked(&screen, Modifier::UNDERLINED).contains("Target."));
    }
    Ok(())
}

#[test]
fn changed_words_carry_their_own_mark_at_every_color_depth() -> Result<()> {
    let marks = [Modifier::CROSSED_OUT, Modifier::UNDERLINED];
    for depth in [Depth::True, Depth::Indexed, Depth::None] {
        let (_dir, mut r) = fixture("Reply {~~slowly~>fast~~}{>>@ai:test<<} today.")?;
        r.depth = depth;
        render(&mut r, 54, 16);
        keys(&mut r, ".")?;
        for (words, mark) in [("Reply slowly", 0), ("Reply fast", 1)] {
            let text = render(&mut r, 54, 16);
            let (x, y) = cell(&text, words);
            let mut screen = Buffer::empty(Rect::new(0, 0, 54, 16));
            r.paint(&mut screen);
            for col in 0..=words.len() as u16 {
                let found = screen[(x + col, y)].modifier;
                let changed = (6..words.len() as u16).contains(&col);
                assert_eq!(
                    found.contains(marks[mark]),
                    changed,
                    "{depth:?} {col}\n{text}"
                );
                assert!(!found.contains(marks[1 - mark]), "{depth:?}\n{text}");
            }
            keys(&mut r, "p")?;
        }
    }
    Ok(())
}

#[test]
fn a_rewritten_original_stays_readable() -> Result<()> {
    let (_dir, mut r) = fixture(
        "{~~Boats leave whenever the harbour master feels ready.~>Every hour, six ferries depart on a fixed timetable.~~}{>>@ai:test<<}",
    )?;
    render(&mut r, 80, 24);
    keys(&mut r, ".")?;
    assert_eq!(
        r.comparison(0).map(|c| c.kind),
        Some(readback_core::ComparisonKind::Rewrite)
    );
    let screen = frame(&mut r, 80, 24);
    let filled = |color| screen.content.iter().any(|c| c.bg == color);
    assert!(filled(r.palette.deletion_active));
    assert!(
        !screen
            .content
            .iter()
            .any(|c| c.modifier.contains(Modifier::CROSSED_OUT))
    );
    Ok(())
}

#[test]
fn amber_text_is_readable_on_its_tint_and_in_code() -> Result<()> {
    let source = "> [!WARNING]\n> Fuel may rise.\n\n```rust\nlet boats = 42;\n```";
    let (_dir, mut r) = fixture(source)?;
    for theme in [Theme::Light, Theme::Dark] {
        r.palette = Palette::new(theme);
        let text = render(&mut r, 60, 16);
        let screen = frame(&mut r, 60, 16);
        for label in ["Warning", "42"] {
            let found = &screen[cell(&text, label)];
            let contrast = contrast(rgb(found.fg), rgb(found.bg));
            assert!(contrast >= 4.5, "{theme:?} {label}: {contrast:.2}:1");
        }
    }
    Ok(())
}

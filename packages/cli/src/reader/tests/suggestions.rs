use super::*;
use Decision::{Accept, Reject};
use pointer::Target;

const TOUR: &str = "{~~Support will reply quickly.~>Support will reply within one business day.~~}{>>@ai:tour<<}{>>@ai:tour: Now testers know when to expect a reply.<<}";

fn press(reader: &mut Reader, key: KeyCode) -> Result<()> {
    assert!(!reader.key(key.into())?);
    Ok(())
}

#[test]
fn the_field_guide_opens_on_the_same_decision_as_desktop() -> Result<()> {
    let (_dir, mut reader) = fixture(readback_backend::tour::TEXT)?;
    let first = render(&mut reader, 80, 24);
    assert!(first.contains("A field guide to the salt marsh"), "{first}");
    assert!(first.contains("Count for a while"), "{first}");
    keys(&mut reader, ".a\n")?;
    assert!(disk(&reader)?.contains("Count for ten minutes at each stop."));
    keys(&mut reader, "u")?;
    assert_eq!(disk(&reader)?, readback_backend::tour::TEXT);
    Ok(())
}

#[test]
fn quiet_reading_names_the_visible_version_without_taking_a_text_row() -> Result<()> {
    let source = "# Plan\n\n## Start\n\nA {~~slow~>fast~~}{>>@ai:test<<} reply.\n\n\
                  ## End\n\n{==Done.==}{>>Who signs off?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 39, 14);
    keys(&mut r, "z")?;
    for (width, height) in [(39, 14), (22, 7), (80, 24), (132, 28)] {
        for (version, text) in [("Original", "slow"), ("Proposed", "fast")] {
            let page = render(&mut r, width, height);
            let bar = page.lines().next().unwrap();
            assert!(bar.contains('━') && bar.ends_with(version), "{page}");
            assert_eq!(r.height, usize::from(height - 1));
            assert!(page.contains(text) && !page.contains("for you"), "{page}");
            let (x, _) = cell(&page, version);
            for col in x..x + version.width() as u16 {
                assert_eq!(r.pointer.at((col, 0).into()), None, "{page}");
            }
            press(&mut r, KeyCode::Char('p'))?;
        }
    }
    keys(&mut r, "p]")?;
    let jumped = render(&mut r, 39, 14);
    assert!(
        jumped.lines().next().unwrap().ends_with("Proposed"),
        "{jumped}"
    );
    tap(&mut r, &jumped, "◆")?;
    assert!(render(&mut r, 39, 14).contains("fast"));
    keys(&mut r, ".a\ng")?;
    let accepted = render(&mut r, 39, 14);
    assert_eq!(r.revision.doc().summary().comment_threads, 1);
    assert!(
        accepted.lines().next().unwrap().ends_with('━'),
        "{accepted}"
    );
    assert!(
        !accepted.contains("Original") && !accepted.contains("Proposed"),
        "{accepted}"
    );
    Ok(())
}

#[test]
fn quiet_version_leaves_task_controls_usable() -> Result<()> {
    let source = "- [ ] Ship\n\nA {~~slow~>fast~~}{>>@ai:test<<} reply.";
    for width in [22, 30, 39, 80] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, width, 9);
        keys(&mut r, "zf")?;
        let before = render(&mut r, width, 9);
        let task = cell(&before, "☐ Ship");
        press(&mut r, KeyCode::Char('T'))?;
        let saved = render(&mut r, width, 9);
        assert!(
            saved.lines().next().unwrap().ends_with("Original"),
            "{saved}"
        );
        assert_eq!(cell(&saved, "☑ Ship"), task);
        tap(&mut r, &saved, "u Undo")?;
        let undone = render(&mut r, width, 9);
        assert!(
            undone.lines().next().unwrap().ends_with("Original"),
            "{undone}"
        );
        assert_eq!(cell(&undone, "☐ Ship"), task);
        keys(&mut r, "pT")?;
        let blocked = render(&mut r, width, 9);
        assert!(
            blocked.lines().next().unwrap().ends_with("Proposed"),
            "{blocked}"
        );
        tap(&mut r, &blocked, "p Show original")?;
        assert_eq!(render(&mut r, width, 9), before);
    }
    Ok(())
}

#[test]
fn decisions_are_local_at_each_breakpoint_and_fall_back_to_a_short_footer() -> Result<()> {
    for width in [22, 26, 27, 38, 43, 44, 103, 104, 132] {
        for height in [11, 24] {
            let (_dir, mut r) = fixture(TOUR)?;
            render(&mut r, width, height);
            let place = r.place;
            press(&mut r, KeyCode::Char('.'))?;
            let screen = render(&mut r, width, height);
            if width >= 104 {
                assert_eq!(screen.matches("Support will reply").count(), 1, "{screen}");
            }
            if width == 38 && height == 11 {
                assert!(
                    screen.contains("p Show proposed") && screen.contains("Esc back"),
                    "{screen}"
                );
            }
            if width < 27 && height == 11 {
                assert!(screen.contains("↵ Menu  Esc back"), "{screen}");
                tap(&mut r, &screen, "↵ Menu")?;
                let menu = render(&mut r, width, height);
                assert!(
                    menu.contains("a Accept…") && menu.contains("x Reject…"),
                    "{menu}"
                );
                press(&mut r, KeyCode::Char('x'))?;
                assert_eq!(r.mode, Mode::Decide(0, Reject));
                continue;
            }
            let at = cell(&screen, "a Accept…");
            let reject = cell(&screen, "x Reject…");
            let reply = cell(&screen, "c Reply");
            assert_eq!(screen.matches("a Accept…").count(), 1, "{screen}");
            if height == 24 {
                let rows = match width {
                    22..=26 => 3,
                    27..=43 | 104 | 132 => 2,
                    _ => 1,
                };
                assert_eq!(reply.1 - at.1 + 1, rows, "{screen}");
                assert_eq!(reject.1 - at.1, u16::from(rows == 3), "{screen}");
                assert!(reply.1 < height - 1);
            } else {
                assert_eq!(reply.1, height - 1, "{screen}");
            }
            let image = frame(&mut r, width, height);
            assert_eq!(image[at].fg, r.palette.accent);
            assert_eq!(image[(at.0 + 2, at.1)].fg, r.palette.text);
            for (label, target) in [
                ("a Accept…", Target::Decide(0, Accept)),
                ("x Reject…", Target::Decide(0, Reject)),
                ("c Reply", Target::Reply(0)),
                ("↵ Menu", Target::Thread(0)),
            ] {
                let (x, y) = cell(&screen, label);
                for col in x..x + label.width() as u16 {
                    assert_eq!(r.pointer.at((col, y).into()), Some(target), "{screen}");
                }
                assert_eq!(r.pointer.at((x - 1, y).into()), None, "{screen}");
                assert_eq!(
                    r.pointer.at((x + label.width() as u16, y).into()),
                    None,
                    "{screen}"
                );
            }
            tap(&mut r, &screen, "a Accept…")?;
            let preview = render(&mut r, width, height);
            assert_eq!(r.mode, Mode::Decide(0, Accept));
            assert!(preview.contains("Accept & save"), "{preview}");
            assert_ne!(at.1, cell(&preview, "Accept & save").1, "{preview}");
            mouse(&mut r, Mouse::Down(Left), at)?;
            mouse(&mut r, Mouse::Up(Left), at)?;
            assert_eq!(disk(&r)?, TOUR);
            if r.mode == Mode::Decide(0, Accept) {
                tap(&mut r, &preview, "Cancel")?;
            }
            assert_eq!(r.mode, Mode::Note(0));
            press(&mut r, KeyCode::Esc)?;
            render(&mut r, width, height);
            assert_eq!(r.place, place);
        }
    }
    Ok(())
}

#[test]
fn narrow_decisions_keep_the_scope_and_show_both_sides_of_the_first_edit() -> Result<()> {
    let source = "{~~Arrive Friday by train.~>Arrive Monday by bus.~~}{>>@ai:test<<}";
    for (key, verb) in [('a', "Accept"), ('x', "Reject")] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 22, 7);
        press(&mut r, KeyCode::Char('.'))?;
        render(&mut r, 22, 7);
        press(&mut r, KeyCode::Char(key))?;
        for (w, h) in [(22, 7), (28, 9), (40, 12), (22, 7)] {
            let screen = render(&mut r, w, h);
            let scope = if w == 40 {
                format!("{verb} both changes?")
            } else {
                "2 edits".into()
            };
            assert!(screen.contains(&scope), "{screen}");
            assert!(screen.contains(&format!("{verb} & save")), "{screen}");
            if w == 22 {
                assert!(
                    screen.contains("− Friday") && screen.contains("+ Monday"),
                    "{screen}"
                );
            }
        }
        press(&mut r, KeyCode::PageDown)?;
        let last = render(&mut r, 22, 7);
        assert!(last.contains("2 edits") && last.contains("bus"), "{last}");
        press(&mut r, KeyCode::Esc)?;
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn comparing_in_a_compact_discussion_keeps_the_view_and_controls_visible() -> Result<()> {
    let (_dir, mut r) = fixture(TOUR)?;
    render(&mut r, 22, 7);
    press(&mut r, KeyCode::Char('.'))?;
    for (w, h) in [(22, 7), (28, 9), (40, 12), (40, 14), (104, 24)] {
        for version in ["Original", "Proposed"] {
            let screen = render(&mut r, w, h);
            let point = cell(&screen, version);
            assert_eq!(r.pointer.at(point.into()), None, "{screen}");
            assert!(screen.contains("Menu"), "{screen}");
            if w >= 40 {
                assert!(
                    screen.contains("Accept…") && screen.contains("Reject…"),
                    "{screen}"
                );
            }
            press(&mut r, KeyCode::Char('p'))?;
        }
    }
    Ok(())
}

#[test]
fn narrow_decisions_preserve_single_and_multiple_edit_counts_with_long_threads() -> Result<()> {
    for (change, count) in [
        ("{~~Friday~>Monday~~}", "1 edit"),
        (
            "{~~Arrive Friday by train at noon.~>Arrive Monday by bus at dawn.~~}",
            "3 edits",
        ),
    ] {
        let source = format!(
            "{change}{{>>@ai:test<<}}{{>>@ai:test: {}<<}}",
            "More context. ".repeat(150)
        );
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, 40, 12);
        keys(&mut r, ".a")?;
        let screen = render(&mut r, 22, 7);
        assert!(screen.contains(count) && screen.contains('↕'), "{screen}");
        assert!(!screen.contains('…'), "{screen}");
    }
    Ok(())
}

#[test]
fn phrase_highlighting_and_scope_match_confirmation_and_raw_source() -> Result<()> {
    let (_dir, mut r) = fixture(TOUR)?;
    render(&mut r, 75, 25);
    press(&mut r, KeyCode::Char('.'))?;
    for (side, value, switch, fill) in [
        (
            Projection::Original,
            "quickly",
            "p Show proposed",
            r.palette.deletion_active,
        ),
        (
            Projection::Proposed,
            "within one business day",
            "p Show original",
            r.palette.addition_active,
        ),
    ] {
        let screen = render(&mut r, 75, 25);
        assert_eq!(r.side, side);
        assert_eq!(screen.matches("Support will reply").count(), 1, "{screen}");
        assert!(
            screen.contains("− quickly") && screen.contains("+ within one business day"),
            "{screen}"
        );
        let img = frame(&mut r, 75, 25);
        let (x, y) = cell(&screen, value);
        for column in x..x + value.width() as u16 {
            assert_eq!(img[(column, y)].bg, fill, "{screen}");
        }
        assert_ne!(img[(x - 1, y)].bg, fill);
        assert_ne!(img[(x + value.width() as u16, y)].bg, fill);
        tap(&mut r, &screen, switch)?;
    }
    press(&mut r, KeyCode::Enter)?;
    let menu = render(&mut r, 75, 25);
    assert!(
        menu.contains("Q Ask a question") && menu.contains("v Exact Markdown"),
        "{menu}"
    );
    tap(&mut r, &menu, "Exact Markdown")?;
    let source = render(&mut r, 75, 25);
    assert!(
        source.contains("{~~Support will reply quickly.~>Support will reply within one"),
        "{source}"
    );
    assert_eq!(r.mode, Mode::Markdown(0));
    press(&mut r, KeyCode::Esc)?;
    assert_eq!(r.mode, Mode::Note(0));
    let (_dir, mut r) =
        fixture("{~~Arrive Friday by train.~>Arrive Monday by bus.~~}{>>@ai:test<<}")?;
    render(&mut r, 54, 22);
    press(&mut r, KeyCode::Char('.'))?;
    let screen = render(&mut r, 54, 22);
    assert_eq!(screen.matches("a Accept…").count(), 1, "{screen}");
    let highlights = r
        .highlights(0)
        .into_iter()
        .map(|(p, to)| &r.page.blocks[p.block].text[p.byte..to])
        .collect::<Vec<_>>();
    assert_eq!(highlights, ["Friday", "train"]);
    for action in ["Accept", "Reject"] {
        tap(&mut r, &screen, action)?;
        let decision = render(&mut r, 54, 22);
        assert!(
            decision.contains(&format!("{action} both changes?")),
            "{decision}"
        );
        assert!(
            cell(&decision, "Friday by").1 < cell(&decision, "by bus").1,
            "{decision}"
        );
        tap(&mut r, &decision, "Cancel")?;
        render(&mut r, 54, 22);
    }
    tap(&mut r, &screen, "Accept")?;
    let decision = render(&mut r, 54, 22);
    tap(&mut r, &decision, "Accept & save")?;
    assert_eq!(disk(&r)?, "Arrive Monday by bus.");
    Ok(())
}

#[test]
fn inactive_controls_dispatch_to_their_own_thread_and_drag_cancels() -> Result<()> {
    let source = "{==First==}{>>Explain<<} and {~~slow~>fast~~}{>>@ai:test<<}.";
    for width in [38, 104, 132] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, width, 28);
        press(&mut r, KeyCode::Char('.'))?;
        let screen = render(&mut r, width, 28);
        assert_eq!(screen.matches("c Reply").count(), 1, "{screen}");
        assert!(!screen.contains("a Accept…"));
        let at = cell(&screen, "Accept…");
        mouse(&mut r, Mouse::Down(Left), at)?;
        mouse(&mut r, Mouse::Drag(Left), (at.0 + 1, at.1))?;
        assert!(!mouse(&mut r, Mouse::Up(Left), at)?);
        assert_eq!(r.mode, Mode::Note(0));
        tap(&mut r, &screen, "Reject…")?;
        assert_eq!(r.mode, Mode::Decide(1, Reject));
        press(&mut r, KeyCode::Esc)?;
        let open = render(&mut r, width, 28);
        tap(&mut r, &open, "c Reply")?;
        assert!(matches!(r.mode, Mode::Compose { reply: Some(1), .. }));
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn long_discussions_move_controls_back_from_the_footer_as_they_scroll_into_view() -> Result<()> {
    let source = format!("{TOUR}{{>>{}Last line.<<}}", "More context. ".repeat(70));
    for width in [38, 103, 104, 132] {
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, width, 20);
        press(&mut r, KeyCode::Char('.'))?;
        let start = render(&mut r, width, 20);
        assert!(cell(&start, "a Accept…").1 >= 18, "{start}");
        for _ in 0..10 {
            press(&mut r, KeyCode::PageDown)?;
            frame(&mut r, width, 20);
        }
        let end = render(&mut r, width, 20);
        assert!(cell(&end, "c Reply").1 < 18, "{end}");
        assert_eq!(end.matches("x Reject…").count(), 1, "{end}");
        assert!(end.contains("p Show proposed"), "{end}");
    }
    Ok(())
}

#[test]
fn formatted_changes_map_to_their_own_rendered_bytes_and_show_hidden_source() -> Result<()> {
    let source = "See {~~simple~>longer wording~~}{>>@ai:test<<} and {~~Use `--no-setup` here.~>Use `--setup` here.~~}{>>@ai:test<<} {~~[site](a)~>[site](b)~~}{>>@ai:test<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 78, 30);
    keys(&mut r, "..")?;
    for (i, word) in [(1, "--no-setup"), (1, "--setup"), (2, "site")] {
        let screen = render(&mut r, 78, 30);
        let hits = r.highlights(i);
        let [(p, end)] = hits.as_slice() else {
            panic!("{hits:?} in {screen}")
        };
        assert_eq!(&r.page.blocks[p.block].text[p.byte..*end], word, "{screen}");
        assert!(
            screen.contains("− `--no-setup`") && screen.contains("+ `--setup`"),
            "{screen}"
        );
        assert!(
            screen.contains("− [site](a)") && screen.contains("+ [site](b)"),
            "{screen}"
        );
        press(
            &mut r,
            KeyCode::Char(if word == "--no-setup" { 'p' } else { '.' }),
        )?;
    }
    let (_dir, mut r) = fixture("{~~first  \nsecond~>first\nsecond~~}{>>@ai:test<<}")?;
    render(&mut r, 54, 20);
    press(&mut r, KeyCode::Char('.'))?;
    let screen = render(&mut r, 54, 20);
    assert!(
        screen.contains("− first··↵") && screen.contains("+ first↵"),
        "{screen}"
    );
    assert_eq!(screen.matches('−').count(), 1, "{screen}");
    assert_eq!(screen.matches('+').count(), 1, "{screen}");
    Ok(())
}

#[test]
fn a_rewrite_reuses_the_visible_paragraph_but_shows_both_when_clipped() -> Result<()> {
    let old = "It takes many steps for a reader to tell what the author is proposing.";
    let new = "The revised opening gives reviewers a deadline and explains the consequences.";
    let source = format!("{{~~{old}~>{new}~~}}{{>>@ai:test<<}}");
    let (_dir, mut r) = fixture(&source)?;
    render(&mut r, 50, 24);
    press(&mut r, KeyCode::Char('.'))?;
    for width in [38, 103, 104, 132] {
        let screen = render(&mut r, width, 24);
        assert!(
            screen.contains("Original ↑") && screen.contains("Proposed"),
            "{screen}"
        );
        assert_eq!(screen.matches("It takes").count(), 1, "{screen}");
        press(&mut r, KeyCode::Char('p'))?;
        let screen = render(&mut r, width, 24);
        assert!(
            screen.contains("Proposed ↑") && screen.contains("Original"),
            "{screen}"
        );
        assert_eq!(screen.matches("The revised").count(), 1, "{screen}");
        press(&mut r, KeyCode::Char('p'))?;
    }
    let clipped = format!("{{~~{}~>{new}~~}}{{>>@ai:test<<}}", old.repeat(10));
    let (_dir, mut r) = fixture(&clipped)?;
    render(&mut r, 38, 16);
    press(&mut r, KeyCode::Char('.'))?;
    let screen = render(&mut r, 38, 16);
    assert!(
        !screen.contains("Original ↑") && screen.contains("− It takes"),
        "{screen}"
    );
    Ok(())
}

#[test]
fn question_menu_and_cancel_return_to_the_selected_suggestion() -> Result<()> {
    let (_dir, mut r) = fixture(&format!("{{==Discuss==}}{{>>Why?<<}} {TOUR}"))?;
    render(&mut r, 38, 11);
    keys(&mut r, "..")?;
    let point = r.place.point;
    for key in ['a', 'x', 'v', 'Q'] {
        press(&mut r, KeyCode::Enter)?;
        let menu = render(&mut r, 38, 11);
        assert!(menu.contains("Ask a question"), "{menu}");
        press(&mut r, KeyCode::Char(key))?;
        match key {
            'a' => assert_eq!(r.mode, Mode::Decide(1, Accept)),
            'x' => assert_eq!(r.mode, Mode::Decide(1, Reject)),
            'v' => assert_eq!(r.mode, Mode::Markdown(1)),
            _ => assert_eq!(
                r.mode,
                Mode::Compose {
                    reply: Some(1),
                    question: true
                }
            ),
        }
        press(&mut r, KeyCode::Esc)?;
        assert_eq!(r.mode, Mode::Note(1));
        assert_eq!(r.place.point, point);
    }
    press(&mut r, KeyCode::Enter)?;
    let menu = render(&mut r, 38, 11);
    tap(&mut r, &menu, "Esc back")?;
    assert_eq!(r.mode, Mode::Note(1));
    assert_eq!(r.place.point, point);
    Ok(())
}

#[test]
fn short_confirmations_do_not_insert_the_next_section_between_the_sentence_and_the_decision()
-> Result<()> {
    let (_dir, mut r) = fixture(&format!("{TOUR}\n\n## Packing list\n\nMore text."))?;
    let decision = phone(&mut r, &[KeyCode::Char('.'), KeyCode::Char('a')])?;
    assert!(
        decision.contains("Support will reply") && decision.contains("Accept change?"),
        "{decision}"
    );
    assert!(!decision.contains("Packing list"), "{decision}");
    Ok(())
}

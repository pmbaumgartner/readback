//! Every panel scrolls, closes and opens Help with the same keys.
use super::*;

fn press(r: &mut Reader, code: KeyCode, modifiers: KeyModifiers) -> Result<()> {
    assert!(!r.key(KeyEvent::new(code, modifiers))?);
    render(r, 60, 16);
    Ok(())
}

fn chars(r: &mut Reader, keys: &str) -> Result<()> {
    for c in keys.chars() {
        press(r, key_code(c), KeyModifiers::NONE)?;
    }
    Ok(())
}

/// Text, a heading, a link, a footnote and a table, so every panel can open.
const PANELS: &str = "# One\n\n{==Claim==}{>>@ai:test: Why?<<} [site](https://example.com) and a note.[^a]\n\n## Two\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n[^a]: Detail.";

#[test]
fn the_key_that_opens_a_panel_closes_it() -> Result<()> {
    for key in ['?', 'o', 's', 'l', 'n', 'i'] {
        let (_dir, mut r) = fixture(PANELS)?;
        render(&mut r, 60, 16);
        let place = r.place;
        chars(&mut r, &key.to_string())?;
        assert!(
            r.mode != Mode::Read || r.file_scroll.is_some(),
            "{key} opens nothing"
        );
        chars(&mut r, &key.to_string())?;
        assert_eq!(r.mode, Mode::Read, "{key}");
        assert!(r.file_scroll.is_none());
        assert_eq!(r.place, place, "{key}");
    }
    // Exact Markdown opens with v from a note's menu, so v returns to the note.
    let (_dir, mut r) = fixture("{~~slow~>fast~~}{>>@ai:test<<}")?;
    render(&mut r, 60, 16);
    chars(&mut r, ".")?;
    assert_eq!(r.mode, Mode::Note(0));
    press(&mut r, KeyCode::Enter, KeyModifiers::NONE)?;
    chars(&mut r, "v")?;
    assert_eq!(r.mode, Mode::Markdown(0));
    chars(&mut r, "v")?;
    assert_eq!(r.mode, Mode::Note(0));
    Ok(())
}

#[test]
fn help_opens_over_a_panel_and_returns_to_it() -> Result<()> {
    for open in [".", "n", "o", "s", "l"] {
        for close in [KeyCode::Char('?'), KeyCode::Char('q'), KeyCode::Esc] {
            let (_dir, mut r) = fixture(PANELS)?;
            render(&mut r, 60, 16);
            let place = r.place;
            chars(&mut r, open)?;
            let mode = r.mode;
            assert_ne!(mode, Mode::Read, "{open}");
            chars(&mut r, "?")?;
            assert_eq!(r.mode, Mode::Help, "{open}");
            press(&mut r, close, KeyModifiers::NONE)?;
            assert_eq!(r.mode, mode, "{open} {close:?}");
            // Help doesn't replace the place that closing the panel returns to.
            press(&mut r, KeyCode::Esc, KeyModifiers::NONE)?;
            assert_eq!(r.mode, Mode::Read, "{open} {close:?}");
            if open != "." && open != "n" {
                assert_eq!(r.place, place, "{open}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_long_discussion_pages_and_jumps_to_its_ends() -> Result<()> {
    use KeyCode::{Char, End, Home};
    let body: String = (1..=150)
        .map(|i| format!("Point {i} of the reply. "))
        .collect();
    let source =
        format!("# One\n\n{{==Claim==}}{{>>@ai:test: Opening. {body}Closing.<<}}\n\nAfter.");
    // In a panel below a short page, inline below the passage, then in the margin.
    for (width, height) in [(50, 14), (50, 24), (150, 24)] {
        let (_dir, mut r) = fixture(&source)?;
        render(&mut r, width, height);
        r.key(Char('.').into())?;
        render(&mut r, width, height);
        // A short page opens at the latest reply.
        r.key(Char('g').into())?;
        let top = render(&mut r, width, height);
        assert!(top.contains("Opening."), "{top}");
        for (end, start) in [(Char('G'), Char('g')), (End, Home)] {
            r.key(end.into())?;
            let screen = render(&mut r, width, height);
            assert!(screen.contains("Closing."), "{width}x{height}\n{screen}");
            r.key(start.into())?;
            assert_eq!(render(&mut r, width, height), top, "{width}");
        }
        r.key(Char(' ').into())?;
        let next = render(&mut r, width, height);
        assert_ne!(next, top);
        r.key(Char(' ').into())?;
        assert_ne!(render(&mut r, width, height), next);
        r.key(Char('b').into())?;
        assert_eq!(render(&mut r, width, height), next, "{width}");
        assert_eq!(r.mode, Mode::Note(0));
    }
    Ok(())
}

#[test]
fn comments_and_edits_save_and_break_lines_with_the_same_keys() -> Result<()> {
    let ctrl = KeyModifiers::CONTROL;
    for (save, with) in [
        (KeyCode::Enter, KeyModifiers::NONE),
        (KeyCode::Char('s'), ctrl),
    ] {
        for (line, held) in [
            (KeyCode::Enter, KeyModifiers::ALT),
            (KeyCode::Enter, KeyModifiers::SHIFT),
            (KeyCode::Char('j'), ctrl),
        ] {
            for open in ["c", "e"] {
                let (_dir, mut r) = fixture("End.")?;
                render(&mut r, 60, 16);
                chars(&mut r, open)?;
                r.paste("First");
                press(&mut r, line, held)?;
                r.paste("Second ");
                assert!(r.input.text.starts_with("First\nSecond "), "{open}");
                assert_eq!(disk(&r)?, "End.");
                press(&mut r, save, with)?;
                assert_ne!(r.mode, Mode::Edit, "{save:?}");
                assert!(disk(&r)?.contains("First\nSecond"), "{}", disk(&r)?);
            }
        }
    }
    Ok(())
}

#[test]
fn reload_and_resolve_have_their_own_keys() -> Result<()> {
    let (_dir, mut r) = fixture("{==Claim==}{>>@ai:test: Done.<<}")?;
    render(&mut r, 60, 16);
    let path = r.revision.snapshot().path.clone();
    let source = disk(&r)?;
    fs::write(path.as_path(), format!("{source}\n\nAdded."))?;
    // Outside a note, r does nothing. It used to reload.
    chars(&mut r, "r")?;
    assert_eq!(r.revision.snapshot().content, source);
    chars(&mut r, "R")?;
    assert!(r.revision.snapshot().content.ends_with("Added."));
    Ok(())
}

#[test]
fn an_action_has_the_same_key_on_the_page_and_in_its_menu() -> Result<()> {
    let source = "See [first](first.md).\n\nRead [this](second.md).\n\n\
                  ~~~\ncode\n~~~\n\nA {~~slow~>fast~~}{>>@ai:test: Check timing.<<} reply.";
    for key in ['e', 'c', 'Q', 'v', 'l', '.', 'p', 'm', 't', 'z'] {
        for menu in [false, true] {
            let (_dir, mut r) = fixture(source)?;
            render(&mut r, 60, 24);
            // Mark the second link, or the code block for Expand.
            chars(&mut r, if key == 'v' { "jj" } else { "j" })?;
            if menu {
                chars(&mut r, "\n")?;
                assert!(matches!(r.mode, Mode::Actions { note: None, .. }));
            }
            let theme = r.palette.theme;
            press(&mut r, KeyCode::Char(key), KeyModifiers::NONE)?;
            let expected = match key {
                'e' => Mode::Edit,
                'c' | 'Q' => Mode::Compose {
                    reply: None,
                    question: key == 'Q',
                },
                'v' => Mode::Inspect {
                    block: 2,
                    source: false,
                },
                'l' => Mode::Links(1),
                '.' => Mode::Note(0),
                _ => Mode::Read,
            };
            assert_eq!(r.mode, expected, "{key} menu={menu}");
            match key {
                'l' => assert!(render(&mut r, 60, 24).contains("second.md")),
                'p' => assert_eq!(r.side, Projection::Proposed),
                'm' => assert!(render(&mut r, 60, 24).contains("Check timing.")),
                't' => assert_ne!(r.palette.theme, theme),
                'z' => assert!(r.quiet),
                _ => {}
            }
        }
    }
    Ok(())
}

#[test]
fn an_open_discussion_takes_every_key_in_its_menu() -> Result<()> {
    let source = "A {~~slow~>fast~~}{>>@ai:test<<} reply.";
    for (key, mode) in [
        (
            'c',
            Mode::Compose {
                reply: Some(0),
                question: false,
            },
        ),
        (
            'Q',
            Mode::Compose {
                reply: Some(0),
                question: true,
            },
        ),
        ('a', Mode::Read),
        ('x', Mode::Read),
        ('v', Mode::Markdown(0)),
    ] {
        for open in [".", ".\n"] {
            let (_dir, mut r) = fixture(source)?;
            render(&mut r, 60, 24);
            chars(&mut r, open)?;
            if open == "." {
                assert_eq!(r.mode, Mode::Note(0));
            } else {
                assert!(matches!(r.mode, Mode::Actions { note: Some(0), .. }));
            }
            if matches!(key, 'a' | 'x') {
                let before = r.mode;
                for modifier in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
                    press(&mut r, KeyCode::Char(key), modifier)?;
                    assert_eq!(r.mode, before);
                    assert_eq!(disk(&r)?, source);
                }
            }
            press(&mut r, KeyCode::Char(key), KeyModifiers::NONE)?;
            assert_eq!(r.mode, mode, "{open:?} {key}");
            if mode == Mode::Read {
                let word = if key == 'a' { "fast" } else { "slow" };
                assert_eq!(disk(&r)?, format!("A {word} reply."));
                continue;
            }
            press(&mut r, KeyCode::Esc, KeyModifiers::NONE)?;
            assert_eq!(r.mode, Mode::Note(0), "{open:?} {key}");
        }
    }
    Ok(())
}

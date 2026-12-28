use super::*;
use crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton::Left, MouseEvent, MouseEventKind as Mouse,
};
use ratatui_core::{buffer::Buffer, layout::Rect};
use readback_backend::paths::DocumentPath;
use std::fs;
use tempfile::TempDir;
use unicode_width::UnicodeWidthStr;

mod anchors;
mod hardening;
mod links;
mod panels;
mod prompts;
mod resolve;
mod suggestions;
mod system_theme;
mod tasks;

fn fixture(source: &str) -> Result<(TempDir, Reader)> {
    named_fixture("draft.md", source)
}

fn named_fixture(name: &str, source: &str) -> Result<(TempDir, Reader)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(name);
    fs::write(&path, source)?;
    let snapshot = files::read_document(&DocumentPath::resolve(&path)?)?;
    Ok((dir, Reader::new(snapshot)))
}

fn frame(reader: &mut Reader, width: u16, height: u16) -> Buffer {
    let mut screen = Buffer::empty(Rect::new(0, 0, width, height));
    reader.draw(&mut screen);
    screen
}

fn rgb(color: ratatui_core::style::Color) -> [u8; 3] {
    let ratatui_core::style::Color::Rgb(r, g, b) = color else {
        panic!("expected RGB, got {color:?}");
    };
    [r, g, b]
}

/// WCAG contrast ratio.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |color: [u8; 3]| {
        let [r, g, b] = color.map(|channel| {
            let v = f64::from(channel) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn disk(reader: &Reader) -> Result<String> {
    Ok(fs::read_to_string(
        reader.revision.snapshot().path.as_path(),
    )?)
}

fn render(reader: &mut Reader, width: u16, height: u16) -> String {
    let screen = frame(reader, width, height);
    let mut output = String::new();
    for y in 0..height {
        let line: String = (0..width).map(|x| screen[(x, y)].symbol()).collect();
        output.push_str(line.trim_end());
        output.push('\n');
    }
    output
}

#[test]
fn themes_repaint_the_same_page_and_distinguish_focus_from_comments() -> Result<()> {
    use ratatui_core::style::{Color, Modifier};
    let source = "## Heading\n\n{==Retry **twice**.==}{>>Question: Why?<<}{>>@ai:fox: OK.<<}\n\n> Quote\n\nUse `Z`.";
    let (_dir, mut r) = fixture(source)?;
    r.palette = Palette::new(Theme::Dark);
    render(&mut r, 45, 20);
    keys(&mut r, "j")?;
    frame(&mut r, 45, 20);
    let place = r.place;
    for (theme, paper, heading) in [
        (Theme::Dark, 0x171714, 0x5cbfd6),
        (Theme::Light, 0xfbfaf6, 0x0e6a80),
    ] {
        let screen = frame(&mut r, 45, 20);
        let p = &r.palette;
        assert_eq!(p.theme, theme);
        assert_eq!(screen[(0, 0)].bg, Color::from_u32(paper));
        assert_eq!(screen[(2, 1)].fg, Color::from_u32(heading));
        assert_eq!(screen[(0, 3)].symbol(), "●");
        assert_eq!(screen[(0, 3)].fg, p.comment);
        assert_eq!(screen[(1, 3)].symbol(), "▎");
        assert_eq!(screen[(1, 3)].fg, p.focus);
        assert_eq!(screen[(2, 3)].bg, p.selected);
        assert_eq!(screen[(2, 5)].fg, p.rule);
        assert_eq!(screen[(6, 7)].bg, p.code);
        assert!(screen[(8, 3)].modifier.contains(Modifier::BOLD));
        assert_eq!(r.place, place);
        r.key(KeyCode::Enter.into())?;
        r.key(KeyCode::Char('t').into())?;
    }
    r.key(KeyCode::Enter.into())?;
    let menu = frame(&mut r, 38, 11);
    let chosen = menu.content.iter().find(|c| c.symbol() == "›").unwrap();
    assert_eq!(
        (chosen.fg, chosen.bg),
        (r.palette.accent, r.palette.selected)
    );
    r.key(KeyCode::Enter.into())?;
    let discussion = frame(&mut r, 38, 11);
    let p = &r.palette;
    for (symbol, color) in [("Y", p.reviewer), ("@", p.agent)] {
        assert!(
            discussion
                .content
                .iter()
                .any(|c| c.symbol() == symbol && c.fg == color)
        );
    }
    assert!(
        discussion
            .content
            .iter()
            .any(|c| c.symbol() == "R" && c.bg == p.highlight)
    );
    assert!(!discussion.content.iter().any(|c| c.bg == p.selected));
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn comment_toggle_and_upcoming_sections_meet_contrast_targets() -> Result<()> {
    use comments::Visibility;

    let source = format!(
        "# Plan\n\n## One\n\n{{==Text==}}{{>>A note<<}}\n\n{}## Two\n\nEnd.",
        "More.\n\n".repeat(24)
    );
    let (_dir, mut r) = fixture(&source)?;
    for theme in [Theme::Light, Theme::Dark] {
        r.palette = Palette::new(theme);
        for visibility in [Visibility::Auto, Visibility::All, Visibility::Hidden] {
            r.comments.visibility = visibility;
            let screen = frame(&mut r, 80, 24);
            for (row, symbol, minimum) in [(1, "↻", 4.5), (2, "─", 3.0)] {
                let cell = (0..80)
                    .map(|x| &screen[(x, row)])
                    .find(|c| c.symbol() == symbol)
                    .unwrap();
                let ratio = contrast(rgb(cell.fg), rgb(cell.bg));
                assert!(ratio >= minimum, "{symbol} {theme:?} {ratio:.2}:1");
            }
        }
    }
    Ok(())
}

#[test]
fn alerts_keep_their_straight_bar_and_title_when_selected() -> Result<()> {
    let (_dir, mut r) = fixture(
        "Intro.\n\n> [!IMPORTANT]\n> Keep the first observation even if a second observer disagrees.",
    )?;
    let normal = frame(&mut r, 45, 16);
    keys(&mut r, "j")?;
    let selected = frame(&mut r, 45, 16);

    for screen in [&normal, &selected] {
        let title: String = (4..13).map(|x| screen[(x, 3)].symbol()).collect();
        assert_eq!(title, "Important");
        for y in 3..=5 {
            assert_eq!(screen[(2, y)].symbol(), "▌");
            assert_eq!(screen[(2, y)].fg, screen[(4, 3)].fg);
        }
    }
    assert_eq!(selected[(1, 3)].symbol(), "▎");
    assert_eq!(selected[(2, 3)].bg, r.palette.selected);
    assert_ne!(normal[(2, 3)].bg, r.palette.selected);
    Ok(())
}

#[test]
fn selection_and_save_feedback_follow_the_theme_without_changing_input() -> Result<()> {
    for theme in [Theme::Light, Theme::Dark] {
        let (_dir, mut r) =
            fixture("Retry **three** times.\n\nA {~~slow~>fast~~}{>>@ai:test<<} change.")?;
        r.palette = Palette::new(theme);
        render(&mut r, 54, 16);
        keys(&mut r, "/three\ne")?;
        let editor = frame(&mut r, 38, 11);
        assert!(
            editor
                .content
                .iter()
                .any(|c| c.symbol() == "t" && c.bg == r.palette.selection)
        );
        keys(&mut r, "twice")?;
        assert_eq!(r.palette.theme, theme);
        save(&mut r)?;
        let saved = frame(&mut r, 38, 11);
        assert_eq!(saved[(2, 10)].fg, r.palette.success);
        assert_eq!(saved[(8, 10)].fg, r.palette.muted);
        assert_eq!(saved[(10, 10)].fg, r.palette.accent);
        assert!(r.revision.snapshot().content.contains("**twice**"));
        keys(&mut r, ".")?;
        let change = frame(&mut r, 38, 11);
        for (symbol, ink, fill) in [
            ("−", r.palette.danger, r.palette.deletion),
            ("+", r.palette.success, r.palette.addition),
        ] {
            assert!(
                change
                    .content
                    .iter()
                    .any(|c| c.symbol() == symbol && c.fg == ink && c.bg == fill)
            );
        }
    }
    Ok(())
}

#[test]
fn theme_preference_is_independent_of_bookmarks_and_other_readers() -> Result<()> {
    assert_eq!(Theme::detect(None), Theme::Dark);
    assert_eq!(Theme::detect(Some("15;0")), Theme::Dark);
    assert_eq!(Theme::detect(Some("0;default;15")), Theme::Light);
    assert_eq!(Theme::detect(Some("0;7")), Theme::Light);
    assert_eq!(Theme::detect(Some("oops")), Theme::Dark);
    let (dir, mut r) = fixture("First.\n\nSecond.")?;
    let store = Store::new(&dir.path().join("terminal"));
    r.palette = Palette::new(Theme::Dark);
    phone(&mut r, &[KeyCode::Tab])?;
    assert_eq!(r.theme_change, None);
    phone(&mut r, &[KeyCode::Char('t')])?;
    r.remember(&store);
    let state = store.read()?;
    assert_eq!(state.preferences.appearance, Appearance::Light);
    assert!(state.reading.is_empty());
    let mut other = Reader::new(r.revision.snapshot().clone());
    other.resume(&store);
    assert_eq!(other.palette.theme, Theme::Light);
    // A one-off palette override can update the bookmark without changing the preference.
    other.palette = Palette::new(Theme::Dark);
    phone(&mut other, &[KeyCode::Right])?;
    other.remember(&store);
    assert_eq!(store.read()?.preferences.appearance, Appearance::Light);
    assert_eq!(store.read()?.reading.len(), 1);
    Ok(())
}

fn key_code(c: char) -> KeyCode {
    match c {
        '\n' => KeyCode::Enter,
        '\x1b' => KeyCode::Esc,
        _ => KeyCode::Char(c),
    }
}

fn keys(reader: &mut Reader, seq: &str) -> Result<()> {
    for c in seq.chars() {
        assert!(!reader.key(KeyEvent::new(key_code(c), KeyModifiers::NONE))?);
        render(reader, 54, 16);
    }
    Ok(())
}

fn save(reader: &mut Reader) -> Result<()> {
    let key = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(!reader.key(key)?);
    Ok(())
}

fn phone(reader: &mut Reader, buttons: &[KeyCode]) -> Result<String> {
    let mut screen = render(reader, 38, 11);
    for &key in buttons {
        assert!(!reader.key(key.into())?);
        screen = render(reader, 38, 11);
    }
    Ok(screen)
}

#[test]
fn arrow_navigation_and_actions_keep_the_reader_in_place() -> Result<()> {
    use KeyCode::*;
    let source = format!(
        "# Draft\n\nRetry **three** times.\n\n{}",
        "More.\n\n".repeat(24)
    );
    let (_dir, mut r) = fixture(&source)?;
    let initial = render(&mut r, 38, 28);
    assert!(
        initial.contains("/draft.md") && initial.contains("←→") && initial.contains("↵ menu"),
        "{initial}"
    );
    phone(&mut r, &[Down])?;
    assert_eq!(r.place.top, 1);
    phone(&mut r, &[Up, Home, Right, Right, Left])?;
    assert_eq!(r.place.point.block, 1);
    let place = r.place;
    let menu = phone(&mut r, &[Enter])?;
    assert!(
        menu.contains("› e Edit paragraph") && menu.contains("Q Ask a question"),
        "{menu}"
    );
    mouse(&mut r, Mouse::ScrollDown, (3, 5))?;
    assert!(render(&mut r, 38, 11).contains("› c Leave a comment"));
    mouse(&mut r, Mouse::ScrollUp, (3, 5))?;
    assert_eq!(render(&mut r, 38, 11), menu);
    phone(&mut r, &[Down, Esc])?;
    assert_eq!(r.place, place);
    assert_eq!(r.mode, Mode::Read);
    let editor = phone(&mut r, &[Enter, Enter])?;
    assert!(
        editor.contains("↵ save") && editor.contains("**three**"),
        "{editor}"
    );
    r.paste("Please ");
    phone(&mut r, &[Right, Left])?;
    assert_eq!(r.input.cursor, "Please ".len());
    assert_eq!(disk(&r)?, source);
    phone(&mut r, &[Enter])?;
    assert_eq!(
        r.revision.snapshot().content,
        source.replace("Retry", "Please Retry")
    );
    assert_eq!(r.mode, Mode::Read);
    phone(&mut r, &[Char('u'), Char('e'), Home])?;
    r.paste("Please ");
    // However the edit was opened, Enter saves it.
    phone(&mut r, &[Enter])?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(
        r.revision.snapshot().content,
        source.replace("Retry", "Please Retry")
    );
    Ok(())
}

#[test]
fn narrow_action_menus_align_shortcuts_and_keep_the_selection_legible() -> Result<()> {
    use pointer::Target;
    use ratatui_core::style::Modifier;
    let (_dir, mut r) = fixture("{~~slow~>fast~~}{>>@ai:test<<}")?;
    frame(&mut r, 22, 14);
    keys(&mut r, ".\nj")?;
    for theme in [Theme::Dark, Theme::Light] {
        r.palette = Palette::new(theme);
        for w in [22, 23, 40, 104] {
            let menu = render(&mut r, w, 14);
            let buf = frame(&mut r, w, 14);
            let column = cell(&menu, "c Reply").0;
            for (i, label) in [
                "c Reply",
                "Q Ask a question",
                "a Accept",
                "x Reject",
                "v Exact Markdown",
            ]
            .iter()
            .enumerate()
            {
                let (x, y) = cell(&menu, label);
                assert_eq!(x, column, "{menu}");
                assert_eq!(buf[(x, y)].fg, r.palette.accent);
                let verb = &buf[(x + 2, y)];
                if i == 1 {
                    assert_eq!(verb.fg, r.palette.accent);
                    assert_eq!(verb.bg, r.palette.selected);
                    assert!(verb.modifier.contains(Modifier::BOLD));
                } else {
                    assert_eq!(verb.fg, r.palette.text);
                }
                let end = x + label.width() as u16;
                assert_eq!(r.pointer.at((end - 1, y).into()), Some(Target::Choice(i)));
                assert_eq!(r.pointer.at((end, y).into()), None);
            }
        }
    }
    let (_dir, mut r) = fixture("~~~rust\nlet n = 1;\n~~~")?;
    frame(&mut r, 22, 16);
    keys(&mut r, "\n")?;
    for w in 22..=29 {
        let menu = render(&mut r, w, 16);
        let label = menu
            .lines()
            .find(|line| line.contains("Expand"))
            .unwrap()
            .trim();
        assert_eq!(
            label.replacen("›v", "› v", 1),
            if w < 29 {
                "› v Expand"
            } else {
                "› v Expand · view source"
            },
            "{w}"
        );
    }
    Ok(())
}

#[test]
fn smallest_menu_scrolls_to_the_selection_and_blocks_stale_actions() -> Result<()> {
    use KeyCode::*;
    let (_dir, mut r) = fixture("Read me.\n\n{==Next.==}{>>Details<<}")?;
    render(&mut r, 22, 7);
    for k in [Enter, Down, Down, Down] {
        r.key(k.into())?;
        render(&mut r, 22, 7);
    }
    let screen = render(&mut r, 22, 7);
    assert!(
        screen.contains("›. Next note") && screen.contains("↵ choose"),
        "{screen}"
    );
    render(&mut r, 0, 0);
    assert!(render(&mut r, 38, 11).contains("› . Next note"));
    phone(&mut r, &[Enter])?;
    assert_eq!(r.mode, Mode::Note(0));
    phone(&mut r, &[Enter])?;
    r.file_event(None);
    let screen = phone(&mut r, &[Enter])?;
    assert!(matches!(r.mode, Mode::Actions { note: Some(0), .. }));
    assert!(screen.contains("Esc reload"));
    phone(&mut r, &[Esc])?;
    assert_eq!(r.mode, Mode::Read);
    Ok(())
}

#[test]
fn question_survives_an_agent_change_and_reattaches_once() -> Result<()> {
    use KeyCode::*;
    let (_dir, mut r) = fixture("Original.")?;
    phone(&mut r, &[Enter, Down, Down, Enter])?;
    r.paste("Which version?");
    fs::write(r.revision.snapshot().path.as_path(), "Revised.")?;
    assert!(r.key(Enter.into()).is_err());
    phone(&mut r, &[Esc])?;
    r.reload()?;
    assert!(!r.changed());
    let draft = r.draft.as_ref().unwrap();
    assert!(draft.question);
    assert_eq!(draft.input.text, "Which version?");
    let confirm = phone(&mut r, &[Enter, Down, Down, Enter])?;
    assert!(confirm.contains("Move draft here?"), "{confirm}");
    phone(&mut r, &[Enter])?;
    assert_eq!(r.input.text, "Which version?");
    assert_eq!(disk(&r)?, "Revised.");
    phone(&mut r, &[Enter])?;
    let item = &r.revision.doc().items[0];
    assert_eq!(item.markup.anchor_text(), Some("Revised."));
    assert_eq!(item.thread[0].content, "Question: Which version?");
    Ok(())
}

#[test]
fn interrupted_reply_follows_its_thread_across_insertions_and_new_replies() -> Result<()> {
    use KeyCode::*;
    let question = "{==The beta opens in March.==}{>>@ai:test: Question: How many?<<}";
    let source = format!("Opening.\n\n{{==One==}}{{>>Note<<}}\n\n{question}");
    let (_dir, mut r) = fixture(&source)?;
    phone(&mut r, &[Char('.'), Char('.'), Char('c')])?;
    r.paste("Invite 50.");
    r.key(Left.into())?;
    let cursor = r.input.cursor;
    let updated = format!("{{==Earlier==}}{{>>New<<}}\n\n{source}{{>>@ai:test: Still open.<<}}");
    fs::write(r.revision.snapshot().path.as_path(), &updated)?;
    assert!(r.key(Enter.into()).is_err());
    phone(&mut r, &[Esc])?;
    r.reload()?;
    let kept = render(&mut r, 22, 7);
    tap(&mut r, &kept, "c resume")?;
    let screen = phone(&mut r, &[])?;
    assert!(screen.contains("Still open."), "{screen}");
    assert_eq!(r.mode.item(), Some(2));
    assert_eq!(r.input.cursor, cursor);
    phone(&mut r, &[Enter])?;
    assert_eq!(r.revision.doc().items.len(), 3);
    assert_eq!(r.revision.doc().items[2].thread[2].content, "Invite 50.");
    assert!(r.revision.snapshot().content.starts_with(&updated));
    Ok(())
}

#[test]
fn direct_comment_on_a_highlighted_paragraph_recovers_as_a_reply() -> Result<()> {
    let source = "{==Today.==}{>>@ai:test: When?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    keys(&mut r, "cAt noon.")?;
    fs::write(
        r.revision.snapshot().path.as_path(),
        format!("Earlier.\n\n{source}"),
    )?;
    r.file_event(None);
    keys(&mut r, "\x1b")?;
    r.reload()?;
    keys(&mut r, "c")?;
    assert_eq!(r.mode.item(), Some(0));
    keys(&mut r, "\n")?;
    assert_eq!(r.revision.doc().items.len(), 1);
    assert_eq!(r.revision.doc().items[0].thread[1].content, "At noon.");
    Ok(())
}

#[test]
fn resuming_a_reply_requires_an_unambiguous_thread() -> Result<()> {
    use KeyCode::*;
    let thread = "{==Original.==}{>>@ai:test: Question: Which?<<}";
    let one = format!("Opening.\n\n{thread}");
    let changed = one.replace("Which?", "When?");
    let two = format!("{one}\n\n{thread}");
    for (before, after) in [
        (one.as_str(), "Opening.\n\nReplaced."),
        (&one, &changed),
        (&one, two.as_str()),
        (&two, &one),
    ] {
        let (_dir, mut r) = fixture(before)?;
        phone(&mut r, &[Char('.'), Char('c')])?;
        r.paste("My reply");
        fs::write(r.revision.snapshot().path.as_path(), after)?;
        r.file_event(None);
        phone(&mut r, &[Esc])?;
        r.reload()?;
        let screen = phone(&mut r, &[Char('c')])?;
        assert!(
            screen.contains("Move reply here?") && screen.contains("Original."),
            "{screen}"
        );
        phone(&mut r, &[Esc, Right, Char('c')])?;
        assert!(matches!(r.mode, Mode::Reattach { .. }));
        phone(&mut r, &[Enter])?;
        assert_eq!(r.input.text, "My reply");
        assert_eq!(disk(&r)?, after);
        phone(&mut r, &[Enter])?;
        assert!(r.revision.snapshot().content.starts_with("Opening.\n\n"));
        assert_eq!(
            r.revision.doc().items[0].thread.last().unwrap().content,
            "My reply"
        );
    }
    Ok(())
}

#[test]
fn recovered_reply_uses_the_thread_menu_on_a_partially_marked_block() -> Result<()> {
    use KeyCode::*;
    let remaining = "Use {~~one~>two~~}{>>@ai:test<<} examples.";
    let source = format!("{remaining}\n\n{{==Original.==}}{{>>@ai:test: Which?<<}}");
    let (_dir, mut r) = fixture(&source)?;
    phone(&mut r, &[Char('.'), Right, Enter, Down, Enter])?;
    r.paste("Why two?");
    fs::write(r.revision.snapshot().path.as_path(), remaining)?;
    assert!(r.key(Enter.into()).is_err());
    phone(&mut r, &[Esc])?;
    r.reload()?;
    let screen = phone(&mut r, &[Char('c')])?;
    assert!(screen.contains("View discussion"), "{screen}");
    phone(&mut r, &[Down, Enter])?;
    assert!(matches!(r.mode, Mode::Reattach { reply: Some(0), .. }));
    phone(&mut r, &[Enter])?;
    assert_eq!(r.input.text, "Why two?");
    assert_eq!(disk(&r)?, remaining);
    phone(&mut r, &[Enter])?;
    assert_eq!(r.revision.doc().items.len(), 1);
    assert!(r.revision.doc().items[0].is_question());
    Ok(())
}

#[test]
fn canceled_comments_and_replies_restore_before_undoing_a_save() -> Result<()> {
    use KeyCode::*;
    for reply in [false, true] {
        let original =
            "Opening.\n\nAnother paragraph.\n\n{==Target.==}{>>@ai:test: Question: Why?<<}";
        let (_dir, mut r) = fixture(original)?;
        render(&mut r, 40, 12);
        keys(&mut r, "cEarlier save\n")?;
        let saved = r.revision.snapshot().content.clone();
        if reply {
            keys(&mut r, "..c")?;
        } else {
            keys(&mut r, "jc")?;
        }
        let mode = r.mode;
        r.paste("Second 🦊 draft");
        r.key(Left.into())?;
        let cursor = r.input.cursor;
        phone(&mut r, &[Esc])?;
        assert!(render(&mut r, 22, 7).contains("u restore draft"));
        phone(&mut r, &[Char('u')])?;
        assert_eq!(r.mode, mode);
        assert_eq!(r.input.text, "Second 🦊 draft");
        assert_eq!(r.input.cursor, cursor);
        assert_eq!(disk(&r)?, saved);
        phone(&mut r, &[Esc, Esc, Char('u')])?;
        assert_eq!(disk(&r)?, original);
    }
    Ok(())
}

#[test]
fn actions_target_the_selected_block_and_mark_questions_only_on_save() -> Result<()> {
    use KeyCode::*;
    let source = "# Draft\n\nA new **plan**.\n\nOther.";
    for question in [false, true] {
        let (_dir, mut r) = fixture(source)?;
        phone(&mut r, &[Right, Enter, Down])?;
        if question {
            phone(&mut r, &[Down])?;
        }
        let screen = phone(&mut r, &[Enter])?;
        assert!(screen.contains(if question {
            "Ask a question"
        } else {
            "Comment on block"
        }));
        assert!(r.input.text.is_empty());
        assert!(r.key(Enter.into()).is_err());
        r.paste("What changes?");
        assert_eq!(disk(&r)?, source);
        phone(&mut r, &[Enter])?;
        assert_eq!(r.revision.doc().items[0].block, Some(1));
        assert_eq!(r.revision.doc().items[0].is_question(), question);
        assert_eq!(r.revision.doc().items[0].thread.len(), 1);
        assert!(r.revision.snapshot().content.contains("**plan**"));
    }
    Ok(())
}

#[test]
fn compact_question_title_replaces_only_the_latest_question_marker() -> Result<()> {
    let source = "{==Today.==}{>>Q: When?<<}{>>@ai:test: Ask: Why?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    r.key(KeyCode::Char('.').into())?;
    let screen = render(&mut r, 40, 12);
    assert_eq!(screen.matches("Question").count(), 1, "{screen}");
    assert!(screen.contains("Q: When?"), "{screen}");
    assert!(screen.contains("@ai:test  Why?"), "{screen}");
    let inline = render(&mut r, 40, 24);
    assert!(inline.contains("Q: When?"), "{inline}");
    assert!(inline.contains("@ai:test  ·  Question"), "{inline}");
    assert!(inline.contains("▏ Why?"), "{inline}");
    assert_eq!(r.revision.doc().items[0].thread[1].content, "Ask: Why?");
    let (_dir, mut r) = fixture("{~~old~>new~~}{>>@ai:test<<}{>>Q: Why?<<}")?;
    let screen = phone(&mut r, &[KeyCode::Char('.')])?;
    assert!(
        screen.contains("Suggestion") && screen.contains("Q: Why?"),
        "{screen}"
    );
    Ok(())
}

#[test]
fn compact_panels_keep_the_note_number_and_separate_a_reply_from_its_quote() -> Result<()> {
    let source = format!(
        "{{==Today.==}}{{>>{}<<}}{{>>@ai:sample: Is Friday OK?<<}}\n\n## Next section",
        "Earlier notes. ".repeat(40)
    );
    let (_dir, mut r) = fixture(&source)?;
    frame(&mut r, 22, 7);
    keys(&mut r, ".")?;
    let small = render(&mut r, 22, 7);
    assert!(
        small.contains("Comment 1/1") && small.contains('↕'),
        "{small}"
    );
    let wide = render(&mut r, 64, 14);
    let title = wide.lines().find(|line| line.contains("Comment")).unwrap();
    assert!(
        title.contains("Comment   1 / 1") && title.contains('─') && title.contains('↕'),
        "{wide}"
    );
    assert_eq!(title.width(), 2 + r.page.width);
    keys(&mut r, "\n")?;
    assert!(!render(&mut r, 40, 12).contains("Next section"));
    keys(&mut r, "cYes")?;
    for theme in [Theme::Light, Theme::Dark] {
        r.palette = Palette::new(theme);
        let screen = render(&mut r, 40, 12);
        assert!(!screen.contains("Next section"), "{screen}");
        let (x, y) = cell(&screen, "› Yes");
        assert_eq!(cell(&screen, "│ Is Friday OK?"), (x, y - 1));
        let buf = frame(&mut r, 40, 12);
        assert_eq!(buf[(x, y)].fg, r.palette.focus);
        assert_eq!(buf[(x, y - 1)].bg, r.palette.surface);
        assert_eq!(buf[(x + 34, y)].bg, r.palette.inset);
    }
    r.paste(", that works well for everyone here.");
    let tiny = render(&mut r, 22, 7);
    assert!(
        tiny.contains("Reply @ai:sample") && tiny.contains("↳ "),
        "{tiny}"
    );
    r.key(KeyCode::Home.into())?;
    let start = render(&mut r, 22, 7);
    assert!(start.contains("› Yes") && !start.contains('↳'), "{start}");
    Ok(())
}

#[test]
fn compact_discussion_keeps_the_latest_reply_and_draft_through_resizes() -> Result<()> {
    use KeyCode::*;
    let source = format!(
        "Before.\n\n{{==Start counting here.==}}{{>>Earlier: {}<<}}{{>>@ai:sample: Look for the green roof.<<}}\n\nAfter.",
        "Many earlier details. ".repeat(12)
    );
    let (_dir, mut r) = fixture(&source)?;
    let menu = phone(&mut r, &[Right, Enter])?;
    assert!(menu.contains("›   View discussion") && !menu.contains("Edit paragraph"));
    let note = phone(&mut r, &[Enter])?;
    assert_eq!(note.matches("Start counting here.").count(), 1);
    assert!(
        note.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains("Look for the green roof."),
        "{note}"
    );
    assert!(r.max_scroll > 0);
    phone(&mut r, &[Up])?;
    assert!(r.scroll < r.max_scroll);
    phone(&mut r, &[Down, Enter, Enter])?;
    r.paste("Please include that detail for people coming from the east.");
    let draft = r.input.text.clone();
    for (w, h) in [(38, 28), (38, 11), (22, 7), (38, 11)] {
        let screen = render(&mut r, w, h);
        assert!(
            screen.contains("Start counting") && screen.contains("Look for"),
            "{screen}"
        );
        assert!(screen.contains("save"), "{screen}");
        let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
        let (x, y) = r.draw(&mut buf).expect("visible reply cursor");
        assert_eq!(buf[(x - 1, y)].symbol(), ".", "{screen}");
        assert_eq!(r.input.text, draft);
    }
    phone(&mut r, &[Esc, Esc])?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(r.place.point.block, 1);
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn saving_a_reply_continues_review_independently_of_the_reading_position() -> Result<()> {
    let source = "# Plan\n\n{==One==}{>>@ai:test: Why?<<} and {==Two==}{>>@ai:test: How?<<}\n\n\
                  {==Three==}{>>@ai:test: When?<<}\n\n{==Four==}{>>@ai:test: Who?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    let origin = r.place;
    keys(&mut r, "..\x1b")?;
    assert_eq!(r.place, origin);
    keys(&mut r, ".")?;
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, ".cTomorrow.\n")?;
    assert_eq!(r.revision.doc().items[1].thread[1].content, "Tomorrow.");
    assert_eq!(r.place, origin);
    // Previewing, resizing and peeking at a note leave the saved position alone.
    keys(&mut r, "s\x1b")?;
    render(&mut r, 132, 24);
    keys(&mut r, ".")?;
    assert_eq!(r.mode, Mode::Note(2));
    keys(&mut r, "\x1b,")?;
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "\x1b.\x1b")?;
    assert_eq!(r.place, origin);
    // Moving away and back starts from the passage again.
    keys(&mut r, "jk.")?;
    assert_eq!(r.mode, Mode::Note(0));
    Ok(())
}

#[test]
fn review_wraps_after_the_last_reply_and_a_reload_prioritizes_changed_notes() -> Result<()> {
    let source = "# Plan\n\n{==One==}{>>@ai:test: Why?<<}\n\n{==Two==}{>>@ai:test: Where?<<}\n\n\
                  {==Three==}{>>@ai:test: When?<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    keys(&mut r, ",cTomorrow.\n.")?;
    assert_eq!(r.revision.doc().items[2].thread[1].content, "Tomorrow.");
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "\x1b,")?;
    assert_eq!(r.mode, Mode::Note(1));
    keys(&mut r, "\x1b")?;
    let updated = r
        .revision
        .snapshot()
        .content
        .replace("Where?", "Which city?");
    fs::write(r.revision.snapshot().path.as_path(), updated)?;
    r.reload()?;
    keys(&mut r, ".")?;
    assert_eq!(r.mode, Mode::Note(1));
    Ok(())
}

#[test]
fn decisions_continue_on_either_side_of_the_removed_suggestion() -> Result<()> {
    let source = "# Plan\n\n{==One==}{>>First<<} then {~~slow~>fast~~}{>>@ai:test<<} \
                  and {==Three==}{>>Third<<}.\n\n{==Four==}{>>Fourth<<}";
    for decision in ['a', 'x'] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 40, 12);
        keys(&mut r, &format!("..{decision}"))?;
        assert_eq!(r.revision.doc().items.len(), 3);
        assert_eq!(r.mode, Mode::Note(1));
        keys(&mut r, ",")?;
        assert_eq!(r.mode, Mode::Note(0));
        keys(&mut r, "..")?;
        assert_eq!(r.mode, Mode::Note(2));
        keys(&mut r, "\x1bu.")?;
        assert_eq!(r.revision.snapshot().content, source);
        assert_eq!(r.mode, Mode::Note(0));
    }
    Ok(())
}

#[test]
fn note_arrows_and_actions_save_only_the_selected_suggestion() -> Result<()> {
    use KeyCode::*;
    let source = "{==One==}{>>First<<} and {==two==}{>>Second<<}.\n\nA {~~slow~>fast~~}{>>@ai:test<<} change.";
    let (_dir, mut r) = fixture(source)?;
    let menu = phone(&mut r, &[Enter])?;
    assert!(menu.contains("View discussion") && !menu.contains("Reply"));
    phone(&mut r, &[Enter, Right, Right, Left])?;
    assert_eq!(r.mode, Mode::Note(1));
    phone(&mut r, &[Enter, Enter])?;
    r.paste("My reply");
    phone(&mut r, &[Enter])?;
    assert_eq!(r.revision.doc().items[0].thread.len(), 1);
    assert_eq!(r.revision.doc().items[1].thread[1].content, "My reply");
    let before = r.revision.snapshot().content.clone();
    phone(&mut r, &[Right, Enter, Enter, Enter, Down, Down, Enter])?;
    assert_eq!(r.mode, Mode::Note(0));
    assert!(disk(&r)?.ends_with("A fast change."));
    phone(&mut r, &[Char('u')])?;
    assert_eq!(disk(&r)?, before);
    phone(
        &mut r,
        &[Right, Enter, Enter, Enter, Down, Down, Down, Enter],
    )?;
    assert_eq!(r.mode, Mode::Note(0));
    assert!(r.revision.snapshot().content.ends_with("A slow change."));
    Ok(())
}

#[test]
fn edit_in_place_keeps_neighbors_rendered_cancel_restores_and_save_undoes() -> Result<()> {
    let original =
        "# Draft\r\n\r\n**Earlier.**\r\n\r\nRetry up to **three** times.  \r\n\r\n_Later._";
    let (_dir, mut r) = fixture(original)?;
    render(&mut r, 54, 16);
    keys(&mut r, "jj")?;
    let before = render(&mut r, 54, 16);
    let place = r.place;
    keys(&mut r, "e")?;
    let editing = render(&mut r, 54, 16);
    assert!(editing.contains("**three**"), "{editing}");
    assert!(!editing.contains("**Earlier") && !editing.contains("_Later"));
    assert_eq!(
        before.lines().position(|l| l.contains("Retry")),
        editing.lines().position(|l| l.contains("Retry"))
    );
    keys(&mut r, "qjku./?ce ")?;
    assert_eq!(r.mode, Mode::Edit);
    assert_eq!(disk(&r)?, original);
    keys(&mut r, "\x1b")?;
    assert_eq!(r.place, place);
    let canceled = render(&mut r, 54, 16);
    assert!(canceled.lines().take(15).eq(before.lines().take(15)));
    assert!(canceled.contains("Edit canceled · u restore draft"));
    keys(&mut r, "e**Please** ")?;
    save(&mut r)?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(r.place.point.block, place.point.block);
    assert!(render(&mut r, 54, 16).contains("Please Retry up to three times."));
    assert_eq!(disk(&r)?, original.replace("Retry", "**Please** Retry"));
    keys(&mut r, "e")?;
    save(&mut r)?; // An unchanged paragraph must not displace undo.
    keys(&mut r, "u")?;
    assert_eq!(disk(&r)?, original);
    Ok(())
}

#[test]
fn save_actions_fit_and_work_on_both_lines_of_a_narrow_footer() -> Result<()> {
    for (width, quiet) in [(22, false), (22, true), (39, false), (80, true)] {
        let source = "We {~~wait~>leave~~}{>>@ai:test<<}.";
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, width, 12);
        if quiet {
            keys(&mut r, "z")?;
        }
        for action in ["s Preview", "u Undo"] {
            keys(&mut r, ".cWhen?\n")?;
            for w in 22..=40 {
                let page = render(&mut r, w, 12);
                assert!(
                    page.contains("Saved") && page.contains("s Preview  u Undo"),
                    "{page}"
                );
                for (label, key) in [("s Preview", 's'), ("u Undo", 'u')] {
                    let (x, y) = cell(&page, label);
                    for col in x..x + label.width() as u16 {
                        assert_eq!(
                            r.pointer.at((col, y).into()),
                            Some(pointer::Target::Key(KeyCode::Char(key))),
                            "{page}"
                        );
                    }
                    assert_eq!(r.pointer.at((x - 1, y).into()), None, "{page}");
                }
            }
            let page = render(&mut r, width, 12);
            tap(&mut r, &page, action)?;
            if action == "s Preview" {
                assert!(matches!(r.mode, Mode::Feedback { .. }));
                assert!(disk(&r)?.contains("When?"));
                keys(&mut r, "\x1bu")?;
            }
            assert_eq!(disk(&r)?, source);
        }
    }
    Ok(())
}

#[test]
fn a_press_survives_the_saved_version_notification_only() -> Result<()> {
    let (_dir, mut r) = fixture("Start.")?;
    render(&mut r, 22, 7);
    keys(&mut r, "cWhen?\n")?;
    let saved = render(&mut r, 22, 7);
    let version = r.revision.snapshot().version.clone();
    let point = cell(&saved, "s Preview");
    for notification in [None, Some("another revision"), Some(version.as_str())] {
        mouse(&mut r, Mouse::Down(Left), point)?;
        r.file_event(notification);
        if r.changed() {
            // Even if the original version reappears, that press is stale.
            r.file_event(Some(&version));
        }
        render(&mut r, 22, 7);
        let activated = mouse(&mut r, Mouse::Up(Left), point)?;
        assert_eq!(activated, notification == Some(version.as_str()));
    }
    assert!(matches!(r.mode, Mode::Feedback { .. }));
    Ok(())
}

#[test]
fn tapping_restore_recovers_the_draft_before_undoing_a_saved_edit() -> Result<()> {
    let (_dir, mut r) = fixture("One.")?;
    render(&mut r, 39, 14);
    keys(&mut r, "eFirst ")?;
    save(&mut r)?;
    for width in [22, 26, 39, 80] {
        keys(&mut r, "eNext ")?;
        let draft = r.input.text.clone();
        let cursor = r.input.cursor;
        keys(&mut r, "\x1b")?;
        let canceled = render(&mut r, width, 9);
        tap(&mut r, &canceled, "draft")?;
        assert_eq!(r.mode, Mode::Edit);
        assert_eq!(r.input.text, draft);
        assert_eq!(r.input.cursor, cursor);
        assert_eq!(disk(&r)?, "First One.");
        keys(&mut r, "\x1bg")?;
    }
    keys(&mut r, "eLast ")?;
    save(&mut r)?;
    let saved = render(&mut r, 22, 7);
    tap(&mut r, &saved, "u Undo")?;
    assert_eq!(disk(&r)?, "First One.");
    Ok(())
}

#[test]
fn immediate_undo_restores_the_draft_without_touching_the_last_save() -> Result<()> {
    let original = "Retry **three** times.\n\nKeep the file.";
    let (_dir, mut r) = fixture(original)?;
    render(&mut r, 54, 16);
    keys(&mut r, "/three\nefive")?;
    save(&mut r)?;
    let saved = original.replace("three", "five");
    keys(&mut r, "jePlease ")?;
    r.key(KeyCode::Left.into())?;
    let cursor = r.input.cursor;
    keys(&mut r, "\x1b")?;
    assert!(render(&mut r, 30, 11).contains("u restore"));
    keys(&mut r, "u")?;
    assert_eq!(r.mode, Mode::Edit);
    assert_eq!(r.place.point.block, 1);
    assert_eq!(r.input.text, "Please Keep the file.");
    assert_eq!(r.input.cursor, cursor);
    assert_eq!(disk(&r)?, saved);
    // Once we move on, 'u' can undo the save again.
    keys(&mut r, "\x1bku")?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(disk(&r)?, original);
    Ok(())
}

#[test]
fn canceled_edit_expires_on_reload_and_unchanged_edits_offer_no_restore() -> Result<()> {
    let (_dir, mut r) = fixture("Original.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "e\x1b")?;
    assert!(!render(&mut r, 22, 7).contains("u restore"));
    keys(&mut r, "zeDraft \x1b")?;
    assert!(render(&mut r, 22, 7).contains("u restore draft"));
    fs::write(r.revision.snapshot().path.as_path(), "New on disk.")?;
    r.reload()?;
    keys(&mut r, "u")?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(r.revision.snapshot().content, "New on disk.");
    Ok(())
}

#[test]
fn compact_footer_prioritizes_complete_actions_and_wraps_notices() -> Result<()> {
    let (_dir, mut r) = fixture("# Title\n\nRetry **three** times.")?;
    render(&mut r, 30, 11);
    keys(&mut r, "j")?;
    for w in [22, 30, 46] {
        let screen = render(&mut r, w, 11);
        assert!(screen.contains("e edit  c comment"), "{screen}");
    }
    keys(&mut r, "/three\n")?;
    for w in [22, 30, 46] {
        let screen = render(&mut r, w, 11);
        assert!(
            screen.contains("e edit") && screen.contains("n N"),
            "{screen}"
        );
    }
    keys(&mut r, "e")?;
    assert!(render(&mut r, 30, 11).contains("Replace"));
    assert!(render(&mut r, 70, 14).contains("Type to replace"));
    keys(&mut r, "five")?;
    assert!(render(&mut r, 30, 11).contains("↵ save  Esc cancel"));
    fs::write(r.revision.snapshot().path.as_path(), "Agent update.")?;
    r.notice = Notice::Error(save(&mut r).unwrap_err().to_string());
    for width in [22, 30, 46] {
        let screen = render(&mut r, width, 11);
        assert!(
            screen.contains("^Y copy") && screen.contains("Esc discard"),
            "{screen}"
        );
        assert!(screen.contains("**five**"));
    }
    Ok(())
}

#[test]
fn search_comments_and_paragraphs_edit_whole_graphemes() -> Result<()> {
    for command in ["e", "c", "/"] {
        let (_dir, mut r) = fixture("雪山.")?;
        render(&mut r, 54, 16);
        keys(&mut r, command)?;
        let suffix = r.input.text.clone();
        r.key(KeyCode::Backspace.into())?;
        assert_eq!(r.input.cursor, 0);
        assert_eq!(r.input.text, suffix);
        r.paste("雪");
        // Delete one grapheme on each side, including a base plus a spacing vowel sign.
        for pair in ["a\u{0301}👨‍👩‍👧‍👦", "किकि"] {
            r.paste(pair);
            for key in [KeyCode::Left, KeyCode::Backspace, KeyCode::Delete] {
                r.key(key.into())?;
            }
            assert_eq!(r.input.text, format!("雪{suffix}"), "{command} {pair}");
            assert_eq!(r.input.cursor, "雪".len());
        }
        assert_eq!(disk(&r)?, "雪山.");
    }
    Ok(())
}

#[test]
fn editing_a_search_match_uses_source_spans_in_quotes_lists_and_links() -> Result<()> {
    let before = "# Tour\r\n\r\n{~~old~>new~~}{>>@ai:test<<}\r\n\r\n";
    for (source, query, expected) in [
        (
            "> This sentance has one typo.",
            "/sentance\ne",
            "> This FIX has one typo.",
        ),
        (
            "- [x] **Word** and Word",
            "/word\ne",
            "- [x] **FIX** and Word",
        ),
        (
            "👩‍💻 &amp; [Word](Word) _wORD_.",
            "/word\nne",
            "👩‍💻 &amp; [Word](Word) _FIX_.",
        ),
        ("[Word](Word)", "/word\ne", "[FIX](Word)"),
        ("See  \r\nWord below", "/word\ne", "See  \r\nFIX below"),
        ("See\r\n`Word` below", "/word\ne", "See\r\n`FIX` below"),
    ] {
        let (_dir, mut r) = fixture(&format!("{before}{source}"))?;
        render(&mut r, 54, 16);
        keys(&mut r, "p")?;
        keys(&mut r, query)?;
        assert!(r.input.selected_to.is_some(), "{source}");
        r.paste("FIX");
        save(&mut r)?;
        assert_eq!(r.revision.snapshot().content, format!("{before}{expected}"));
        assert_eq!(r.side, Projection::Proposed);
        assert_eq!(r.revision.doc().items.len(), 1);
    }
    Ok(())
}

#[test]
fn editing_from_a_tap_elsewhere_in_the_paragraph_spares_the_search_match() -> Result<()> {
    let (_dir, mut r) = fixture("Before needle after.")?;
    frame(&mut r, 54, 16);
    keys(&mut r, "/needle\n")?;
    let page = render(&mut r, 54, 16);
    tap(&mut r, &page, "Before")?;
    let actions = render(&mut r, 54, 16);
    tap(&mut r, &actions, "Edit paragraph")?;
    r.paste("New ");
    save(&mut r)?;
    assert_eq!(disk(&r)?, "New Before needle after.");
    Ok(())
}

#[test]
fn search_across_markup_does_not_select_hidden_source() -> Result<()> {
    let (_dir, mut r) = fixture("A **long** day.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "/long day\ne")?;
    assert_eq!(r.input.selected_to, None);
    assert_eq!(&r.input.text[r.input.cursor..], "long** day.");
    assert!(render(&mut r, 30, 11).contains("No selection"));
    keys(&mut r, "new day")?;
    r.paste("new day");
    r.key(KeyCode::Delete.into())?;
    save(&mut r)?;
    assert_eq!(r.input.text, "A **long** day.");
    assert!(render(&mut r, 46, 16).contains("Enter to edit manually"));
    keys(&mut r, "\nvery ")?;
    save(&mut r)?;
    assert_eq!(r.revision.snapshot().content, "A **very long** day.");
    let source = "A &amp; B or e\u{301} or का.";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    for query in ["/&\ne", "/e\ne", "/क\ne", "/ा\ne"] {
        keys(&mut r, query)?;
        assert_eq!(r.input.selected_to, None);
        assert!(r.input.manual_pending);
        r.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT))?;
        keys(&mut r, "X")?;
        assert_eq!(r.input.text, source, "{query:?}");
        r.key(KeyCode::Right.into())?;
        assert!(!r.input.manual_pending);
        keys(&mut r, "\x1b")?;
    }
    Ok(())
}

#[test]
fn editing_to_match_another_paragraph_keeps_the_right_place_even_on_undo() -> Result<()> {
    let (_dir, mut r) = fixture("First.\n\nFirst.\n\nLast.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "/first\nneLast")?;
    save(&mut r)?;
    assert_eq!(r.revision.snapshot().content, "First.\n\nLast.\n\nLast.");
    assert_eq!(r.place.point.block, 1);
    keys(&mut r, "u")?;
    assert_eq!(r.revision.snapshot().content, "First.\n\nFirst.\n\nLast.");
    assert_eq!(r.place.point.block, 1);
    Ok(())
}

#[test]
fn editing_keeps_the_caret_in_view_through_reflow_and_multiline_paste() -> Result<()> {
    let source = format!(
        "{}\r\n\r\n{}**typo** here.\r\n\r\nNext.",
        "Intro.\r\n\r\n".repeat(10),
        "Before. ".repeat(55)
    );
    let (_dir, mut r) = fixture(&source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "/typo\n")?;
    let row = cell(&render(&mut r, 54, 16), "typo").1;
    keys(&mut r, "e")?;
    assert_eq!(cell(&render(&mut r, 54, 16), "**typo**").1, row);
    r.paste("revised\nwords");
    for (width, height) in [(24, 7), (108, 12), (42, 10)] {
        let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
        let (x, y) = r.draw(&mut buf).unwrap();
        assert!(x < width && y < height - 1);
        assert_eq!(buf[(x - 1, y)].symbol(), "s");
    }
    keys(&mut r, "👨‍👩‍👧‍👦")?;
    r.key(KeyCode::Backspace.into())?;
    save(&mut r)?;
    assert_eq!(
        r.revision.snapshot().content,
        source.replace("typo", "revised\r\nwords")
    );
    assert!(render(&mut r, 42, 10).contains("words"));
    Ok(())
}

#[test]
fn edit_rejects_structural_changes_and_never_overwrites_an_agent_revision() -> Result<()> {
    let source = "Current.\n\n{==Reviewed.==}{>>Keep me.<<}\n\n~~~\nexample\n~~~";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "j")?;
    assert!(keys(&mut r, "e").is_err());
    assert_eq!(r.mode, Mode::Read);
    keys(&mut r, "j")?;
    assert!(keys(&mut r, "e").is_err());
    keys(&mut r, "g")?;
    for paste in ["Other\n\n", "~~~\n", "{++new++}", "{>>Note<<}"] {
        keys(&mut r, "e")?;
        r.paste(paste);
        assert!(save(&mut r).is_err(), "{paste}");
        assert_eq!(r.mode, Mode::Edit);
        assert_eq!(r.input.text, format!("{paste}Current."));
        assert_eq!(disk(&r)?, source);
        keys(&mut r, "\x1b")?;
    }
    keys(&mut r, "eStill ")?;
    fs::write(r.revision.snapshot().path.as_path(), "Agent revision.")?;
    assert!(save(&mut r).is_err());
    assert!(r.changed());
    assert_eq!(r.mode, Mode::Edit);
    assert_eq!(r.input.text, "Still Current.");
    assert_eq!(disk(&r)?, "Agent revision.");
    keys(&mut r, "\x1b\n")?;
    assert_eq!(r.mode, Mode::Read);
    r.reload()?;
    assert_eq!(r.revision.snapshot().content, "Agent revision.");
    Ok(())
}

#[test]
fn reading_uses_rendered_text_and_respects_code_and_literal_control_bytes() -> Result<()> {
    let s = "---\nkey: value\n---\n# Hello\n\n**Some** {~~old~>new~~}{>>@ai:test<<} _words_.\n\n~~~md\n{--literal--}\n~~~\n\n\u{1b}[31mRed\n";
    let (_dir, mut r) = fixture(s)?;
    let original = render(&mut r, 110, 24);
    assert_eq!(r.page.width, 105);
    assert!(original.contains("Some old words."), "{original}");
    assert!(original.contains("{--literal--}"));
    assert!(!original.contains("key: value"));
    assert!(!original.contains('\x1b'));
    keys(&mut r, "p")?;
    let proposed = render(&mut r, 80, 24);
    assert!(proposed.contains("Some new words."));
    assert!(proposed.contains("Proposed"));
    keys(&mut r, "z")?;
    let quiet = render(&mut r, 80, 24);
    assert!(
        quiet.lines().next().unwrap().ends_with("Proposed"),
        "{quiet}"
    );
    assert!(quiet.contains("Some new words.") && !quiet.contains('●'));
    assert_eq!(disk(&r)?, s);
    Ok(())
}

#[test]
fn clipped_labels_fit_even_when_no_cells_remain() {
    let label = "雪a\u{0301}bc";
    for (width, expected) in ["", "…", "…", "雪…", "雪a\u{0301}…", label]
        .iter()
        .enumerate()
    {
        assert_eq!(&text::fit(label, width), expected);
    }
}

#[test]
fn wraps_graphemes_and_long_words_without_dropping_text() {
    let text = "a\u{0301}👨‍👩‍👧‍👦漢字 long-word-with-no-breaks\n\n📕 foo  \nend";
    for w in 2..70 {
        let ranges = text::wrap(text, w);
        let rows: Vec<_> = ranges.iter().map(|r| &text[r.clone()]).collect();
        assert!(rows.iter().all(|s| s.width() <= w), "{w}: {rows:?}");
        assert!(rows.contains(&""));
        assert!(rows.iter().any(|s| s.contains("👨‍👩‍👧‍👦")));
        assert_eq!(
            rows.concat().replace(' ', ""),
            text.replace([' ', '\n'], "")
        );
    }
}

#[test]
fn lists_keep_their_indent_and_tables_stack_in_a_split() -> Result<()> {
    let (_dir, mut r) = fixture(
        "- [x] Along the water\n  - A very long nested item that takes several lines to display\n\n| Location | Best time |\n| --- | --- |\n| Observation platform | Falling tide |",
    )?;
    let wide = render(&mut r, 96, 30);
    assert!(wide.contains("☑ Along the water"), "{wide}");
    assert!(
        wide.contains("Observation platform   Falling tide"),
        "{wide}"
    );
    let narrow = render(&mut r, 34, 25);
    assert!(narrow.contains("  • A very long nested item"), "{narrow}");
    assert!(narrow.contains("Best time  Falling tide"), "{narrow}");
    for (cols, rows) in [(1, 1), (0, 0), (22, 7), (42, 12), (160, 40)] {
        render(&mut r, cols, rows);
        keys(&mut r, "?")?;
        render(&mut r, cols, rows);
        keys(&mut r, "\x1b")?;
    }
    Ok(())
}

#[test]
fn search_status_shares_a_narrow_footer_with_pending_feedback() -> Result<()> {
    let (_dir, mut r) = fixture("bird bird bird\n\n{==More==}{>>Please clarify.<<}")?;
    frame(&mut r, 22, 12);
    keys(&mut r, "/missing\n")?;
    for w in 22..=44 {
        let screen = render(&mut r, w, 12);
        let footer = screen.lines().last().unwrap();
        assert!(
            footer.contains(if w < 26 { "0 hits" } else { "No matches" }),
            "{footer}"
        );
        assert!(
            footer.contains("s preview") && !footer.contains("n N"),
            "{footer}"
        );
    }
    keys(&mut r, "/bird\nn")?;
    for w in 22..=44 {
        let screen = render(&mut r, w, 12);
        let footer = screen.lines().last().unwrap();
        assert!(footer.replace(' ', "").contains("2/3"), "{footer}");
        assert!(
            footer.contains("s preview") && !footer.contains('…'),
            "{footer}"
        );
    }
    Ok(())
}

#[test]
fn search_spans_styles_rows_and_multiple_matches_in_the_same_block() -> Result<()> {
    let s = format!(
        "{}\n\n{}**Needle**. [a] needle. [a] {}",
        "Words. ".repeat(50),
        "words ".repeat(130),
        "last ".repeat(80)
    );
    let (_dir, mut r) = fixture(&s)?;
    render(&mut r, 54, 16);
    keys(&mut r, "/needle. [a] l")?;
    assert_eq!(r.search.matches.len(), 1);
    let later = r.place.point;
    // Removing the last letter makes the earlier match eligible again.
    r.key(KeyCode::Backspace.into())?;
    keys(&mut r, "\n")?;
    assert_eq!(r.search.matches.len(), 2);
    let first = r.search.matches[0].0;
    assert_eq!(r.place.point, first);
    keys(&mut r, "n")?;
    let second = r.search.matches[1].0;
    assert_eq!(second, later);
    assert_eq!(r.place.point, second);
    for w in [30, 118, 42] {
        let screen = render(&mut r, w, 14);
        assert!(screen.contains("needle."), "{screen}");
        assert_eq!(r.place.point, second);
    }
    keys(&mut r, "N")?;
    assert_eq!(r.place.point, first);
    // Wrap in both directions, including backwards from the first match.
    keys(&mut r, "N")?;
    assert_eq!(r.place.point, second);
    keys(&mut r, "n")?;
    assert_eq!(r.place.point, first);
    Ok(())
}

#[test]
fn n_opens_a_footnote_after_canceling_search_or_replacing_the_last_hit() -> Result<()> {
    let source = "A typo.\n\nThe marsh.[^one]\n\n[^one]: Reed beds.";
    for (search, expected) in [("/typo\x1b", "typo"), ("/typo\nefix\n", "fix")] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 54, 16);
        keys(&mut r, search)?;
        assert_eq!(disk(&r)?, source.replace("typo", expected));
        keys(&mut r, "n")?;
        assert!(matches!(r.mode, Mode::Footnote(_)));
        assert!(render(&mut r, 54, 16).contains("Reed beds."));
    }
    Ok(())
}

#[test]
fn panels_restore_the_page_and_heading_jumps_survive_reopen() -> Result<()> {
    let s = format!(
        "# Start\n\n{}## Here\n\n{}## End\n\n{{==Marked words==}}{{>>why?<<}}\n\n{}",
        "First.\n\n".repeat(30),
        "Here.\n\n".repeat(20),
        "Last.\n\n".repeat(30)
    );
    let (dir, mut r) = fixture(&s)?;
    render(&mut r, 54, 16);
    keys(&mut r, "oj\n")?;
    assert_eq!(r.page.blocks[r.place.point.block].text, "Here");
    keys(&mut r, "jj")?;
    let start = r.place;
    for modal in ["?", "o", "/marked", "s", ".", "c"] {
        keys(&mut r, modal)?;
        keys(&mut r, "\x1b")?;
        assert_eq!(r.place, start, "panel {modal}");
    }
    let store = Store::new(&dir.path().join("terminal"));
    r.remember(&store);
    let mut reopened = Reader::new(r.revision.snapshot().clone());
    reopened.resume(&store);
    render(&mut reopened, 35, 14);
    assert_eq!(reopened.place.point.block, start.point.block);
    keys(&mut reopened, "g")?;
    reopened.remember(&store);
    assert!(store.read()?.reading.is_empty());
    Ok(())
}

#[test]
fn new_comment_and_reply_are_compatible_with_file_feedback() -> Result<()> {
    let source = "# A draft\r\n\r\nA small **bird**.\r\n";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "jc")?;
    r.paste("Q: Which species?");
    assert_eq!(disk(&r)?, source);
    keys(&mut r, "\ns")?;
    let markdown = disk(&r)?;
    let saved = readback_core::review_document(&markdown);
    let message = r.feedback_for_copy()?;
    assert_eq!(saved.summary().waiting_on_agent, 1);
    assert_eq!(
        message,
        readback_core::feedback_message(&saved, &r.revision.snapshot().path)
    );
    assert!(message.contains("Which species?"));
    assert!(saved.items[0].is_question());
    assert!(markdown.contains("**bird**"));
    keys(&mut r, "\x1bu")?;
    assert_eq!(disk(&r)?, source);
    let revision = "# A draft\n\n{==A small bird.==}{>>@ai:test: Question: A rail?<<}";
    fs::write(r.revision.snapshot().path.as_path(), revision)?;
    r.reload()?;
    keys(&mut r, ".cYes.\n")?;
    let saved = readback_core::review_document(&disk(&r)?);
    assert_eq!(saved.items.len(), 1);
    assert_eq!(saved.items[0].thread.len(), 2);
    assert_eq!(saved.items[0].thread[1].content, "Yes.");
    assert!(r.feedback_for_copy()?.contains("Yes."));
    Ok(())
}

#[test]
fn feedback_tracks_reloads_replies_and_undo() -> Result<()> {
    let (_dir, mut r) = fixture("{==Text==}{>>Original note.<<}")?;
    render(&mut r, 80, 25);
    assert!(r.feedback_for_copy()?.contains("Original note."));

    fs::write(
        r.revision.snapshot().path.as_path(),
        "{==Text==}{>>Replacement note.<<}\n\n{~~old~>new~~}{>>@ai:test<<}",
    )?;
    r.reload()?;
    let screen = render(&mut r, 80, 25);
    assert!(
        screen.contains("1 for you") && screen.contains("1 for agent"),
        "{screen}"
    );
    let replacement = r.feedback_for_copy()?;
    assert!(replacement.contains("Replacement note."));
    assert!(!replacement.contains("Original note."));

    // The second note should highlight the suggestion after the comment.
    keys(&mut r, "..")?;
    let screen = render(&mut r, 80, 25);
    let (x, y) = cell(&screen, "old");
    let painted = frame(&mut r, 80, 25);
    for col in x..x + 3 {
        assert_eq!(painted[(col, y)].bg, r.palette.deletion_active, "{screen}");
    }

    keys(&mut r, ",cFollow up!\n")?;
    assert!(r.feedback_for_copy()?.contains("Follow up!"));
    r.undo()?;
    assert_eq!(r.feedback_for_copy()?, replacement);
    Ok(())
}

#[test]
fn failed_undo_keeps_the_saved_revision_available_for_retry() -> Result<()> {
    let (_dir, mut r) = fixture("Original.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "eStill ")?;
    save(&mut r)?;
    let saved = r.revision.snapshot().clone();
    fs::write(saved.path.as_path(), "Agent revision.")?;
    assert!(keys(&mut r, "u").is_err());
    assert_eq!(r.revision.snapshot(), &saved);
    assert_eq!(fs::read_to_string(saved.path.as_path())?, "Agent revision.");

    // The writer restores our version before the reader reloads it.
    fs::write(saved.path.as_path(), &saved.content)?;
    r.reload()?;
    keys(&mut r, "u")?;
    assert_eq!(fs::read_to_string(saved.path.as_path())?, "Original.");
    keys(&mut r, "u")?;
    assert!(matches!(r.notice, Notice::Info("Nothing to undo")));
    Ok(())
}

#[test]
fn empty_feedback_offers_a_next_step_without_agent_instructions() -> Result<()> {
    for (source, hint) in [
        ("", "Add text to the file first."),
        ("A paragraph.", "Esc, then c to comment."),
        (
            "{==Text==}{>>@ai:test: Why?<<}",
            "Esc, then . to review a note.",
        ),
    ] {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 40, 12);
        let place = r.place;
        keys(&mut r, "s")?;
        for (w, h) in [(40, 12), (22, 7), (80, 24)] {
            let screen = render(&mut r, w, h);
            let text = screen.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                text.contains("Nothing to copy.") && text.contains(hint),
                "{screen}"
            );
            assert!(!text.contains("Address the pending") && !text.contains("y copy"));
            assert_eq!(r.max_scroll, 0);
        }
        assert_eq!(
            r.feedback_for_copy().unwrap_err().to_string(),
            "No pending feedback"
        );
        keys(&mut r, "\x1b")?;
        assert_eq!(r.place, place);
        assert_eq!(disk(&r)?, source);
    }
    Ok(())
}

#[test]
fn empty_feedback_keeps_errors_and_warnings_with_their_locations() -> Result<()> {
    let source = "| A | B |\n| - | - |\n| {==a==}{>>@ai:test: x | y<<} | b |\n\n😀 {++incomplete";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 40, 12);
    keys(&mut r, "s")?;
    let screen = render(&mut r, 80, 24);
    assert!(
        screen.contains("Error 5:3") && screen.contains("Warning 3:3"),
        "{screen}"
    );
    assert!(!screen.contains("Nothing to copy.") && !screen.contains("y copy"));
    assert!(!screen.contains("Address the pending"));
    assert_eq!(r.revision.doc().diagnostics.len(), 2);
    let text = screen.split_whitespace().collect::<Vec<_>>().join(" ");
    for diagnostic in &r.revision.doc().diagnostics {
        assert!(text.contains(&diagnostic.message), "{screen}");
    }
    Ok(())
}

#[test]
fn feedback_opens_on_the_first_reply_and_scrolls_through_the_full_message() -> Result<()> {
    use KeyCode::*;
    let source = format!(
        "# Plan\n\n{{==One==}}{{>>@ai:test: For the reviewer<<}}\n\n\
         {{==Two==}}{{>>Earlier.<<}}{{>>@ai:test: {}<<}}\n\n{{==Three==}}{{>>Another item.<<}}",
        "A long question. ".repeat(24),
    );
    let (_dir, mut r) = named_fixture(&format!("{}.md", "résumé-".repeat(16)), &source)?;
    render(&mut r, 40, 12);
    keys(&mut r, "..cOnly on weekdays.\ns")?;
    let copied = r.feedback_for_copy()?;
    assert!(copied.contains("Earlier.") && copied.contains("Another item."));
    assert!(copied.contains("reviewer: \"Only on weekdays.\""));
    for (w, h) in [(40, 12), (80, 24), (22, 7), (40, 12)] {
        let screen = render(&mut r, w, h);
        assert!(
            screen
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains("Only on weekdays."),
            "{screen}"
        );
        assert!(
            screen.contains("y copy") && screen.contains("↑↓"),
            "{screen}"
        );
    }
    let start = r.scroll;
    assert!(start > 0);
    r.key(Char('?').into())?;
    assert!(render(&mut r, 40, 12).contains("Next / previous note"));
    r.key(Esc.into())?;
    render(&mut r, 40, 12);
    assert_eq!(r.scroll, start);
    mouse(&mut r, Mouse::ScrollUp, (3, 5))?;
    render(&mut r, 40, 12);
    assert!(r.scroll < start);
    // Compare every screen row with the wrapped message used for copying.
    let rows = text::wrap(&copied, r.page.width);
    assert_eq!(r.max_scroll + 8, rows.len());
    for _ in 0..rows.len() {
        if r.scroll == 0 {
            break;
        }
        r.key(PageUp.into())?;
        render(&mut r, 40, 12);
    }
    assert_eq!(r.scroll, 0);
    for (i, chunk) in rows.windows(8).enumerate() {
        let screen = render(&mut r, 40, 12);
        assert_eq!(r.scroll, i);
        for (line, range) in screen.lines().skip(2).zip(chunk) {
            assert_eq!(line.trim(), copied[range.clone()].trim());
        }
        r.key(Down.into())?;
    }
    assert_eq!(r.feedback_for_copy()?, copied);
    keys(&mut r, "\x1bs")?;
    assert!(render(&mut r, 40, 12).contains("Only on weekdays."));
    assert_eq!(r.scroll, start);
    Ok(())
}

#[test]
fn feedback_starts_at_the_beginning_of_a_long_reply_and_flags_partial_results() -> Result<()> {
    let source = format!(
        "{{==Plan==}}{{>>@ai:test: Which date?<<}}{{>>@alex: Start here. {}End here.<<}}\n\n{{++broken",
        "More detail. ".repeat(60)
    );
    let (_dir, mut r) = fixture(&source)?;
    render(&mut r, 40, 12);
    keys(&mut r, "s")?;
    let screen = render(&mut r, 40, 12);
    assert!(
        screen.contains("Markup errors") && screen.contains("Start here."),
        "{screen}"
    );
    assert!(!screen.contains("End here."));
    r.key(KeyCode::Up.into())?;
    let screen = render(&mut r, 40, 12);
    assert!(screen.contains("Which date?"), "{screen}");
    let copied = r.feedback_for_copy()?;
    assert!(copied.contains("could not read all feedback") && copied.contains("End here."));
    Ok(())
}

#[test]
fn prompts_position_the_native_cursor_by_grapheme_without_reflowing_text() -> Result<()> {
    for command in ["/", "c", ".c"] {
        let (_dir, mut r) = fixture("End.\n\n{==Text==}{>>@ai:test: something<<}")?;
        render(&mut r, 40, 12);
        keys(&mut r, command)?;
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 12));
        let (x, y) = r.draw(&mut buf).expect("empty input cursor");
        assert_eq!(buf[(x - 2, y)].symbol(), "›");
        r.paste("雪e\u{301}a");
        let mut typed = Buffer::empty(buf.area);
        assert_eq!(r.draw(&mut typed), Some((x + 4, y)));
        assert!(!typed.content.iter().any(|c| c.symbol() == "▏"));
        for offset in [3, 2, 0] {
            r.key(KeyCode::Left.into())?;
            let mut moved = Buffer::empty(buf.area);
            assert_eq!(r.draw(&mut moved), Some((x + offset, y)));
            assert_eq!(moved, typed);
        }
        r.key(KeyCode::Esc.into())?;
        assert_eq!(r.draw(&mut buf), None);
    }
    Ok(())
}

#[test]
fn prompt_cursor_follows_wrapped_input_and_trailing_spaces_across_resizes() -> Result<()> {
    let (_dir, mut r) = fixture("Text.")?;
    render(&mut r, 22, 7);
    keys(&mut r, "c")?;
    let mut buf = Buffer::empty(Rect::new(0, 0, 22, 7));
    let (x, y) = r.draw(&mut buf).unwrap();
    // 15 input cells beside the prompt. The double-width character starts a new row.
    r.paste("12345678901234雪e\u{301}");
    assert_eq!(r.draw(&mut buf), Some((x + 3, y)));
    r.key(KeyCode::Left.into())?;
    r.key(KeyCode::Left.into())?;
    assert_eq!(r.draw(&mut buf), Some((x, y)));
    assert_eq!(buf[(x, y)].symbol(), "雪");
    r.key(KeyCode::Left.into())?;
    assert_eq!(r.draw(&mut buf), Some((x + 13, y - 1)));
    r.key(KeyCode::End.into())?;
    r.paste("123456789012 ");
    assert_eq!(r.draw(&mut buf), Some((x, y)));
    assert_eq!(r.draw(&mut Buffer::empty(Rect::new(0, 0, 21, 7))), None);
    let mut wide = Buffer::empty(Rect::new(0, 0, 40, 12));
    let (end, row) = r.draw(&mut wide).unwrap();
    assert_eq!(wide[(end - 2, row)].symbol(), "2");
    r.key(KeyCode::Home.into())?;
    assert_eq!(r.draw(&mut wide), Some((end - 30, row)));
    Ok(())
}

#[test]
fn feedback_copy_is_tappable_only_on_the_complete_label_and_checks_the_version() -> Result<()> {
    let (_dir, mut r) = fixture("{==Text==}{>>A note<<}")?;
    render(&mut r, 80, 24);
    keys(&mut r, "s")?;
    for (w, h, label) in [
        (80, 40, "y copy message"),
        (22, 100, "y copy"),
        (80, 10, "y copy message"),
        (32, 12, "y copy"),
        (22, 7, "y copy"),
    ] {
        let screen = render(&mut r, w, h);
        let (start, y) = cell(&screen, label);
        let end = start + label.width() as u16;
        for col in start..end {
            assert_eq!(
                r.pointer.at((col, y).into()),
                Some(pointer::Target::Key(KeyCode::Char('y'))),
                "{screen}"
            );
        }
        assert_eq!(r.pointer.at((start - 1, y).into()), None, "{screen}");
        let (back, _) = cell(&screen, "Esc");
        for col in end..back {
            assert_eq!(r.pointer.at((col, y).into()), None, "{screen}");
        }
        assert_eq!(r.pointer.at((back, y).into()), Some(pointer::Target::Back));
        assert!(!mouse(&mut r, Mouse::Down(Left), (end - 1, y))?);
        assert!(!mouse(&mut r, Mouse::Up(Left), (end, y))?);
    }
    let screen = render(&mut r, 80, 24);
    fs::write(r.revision.snapshot().path.as_path(), "Revised.")?;
    let error = tap(&mut r, &screen, "y copy").unwrap_err();
    assert_eq!(error.to_string(), "File changed · Esc to reload");
    assert!(r.changed());
    assert!(matches!(r.mode, Mode::Feedback { .. }));
    Ok(())
}

#[test]
fn agent_revision_and_suggestion_decisions_keep_the_reading_position() -> Result<()> {
    let old = "{==Old note==}{>>First<<}\n\n";
    let body = format!(
        "{}My reading spot.\n\n{}",
        "Earlier.\n\n".repeat(18),
        "Later.\n\n".repeat(18)
    );
    let (_dir, mut r) = fixture(&format!("{old}{body}"))?;
    render(&mut r, 54, 16);
    keys(&mut r, "/reading spot\n\x1b")?;
    let updated = format!("Added.\n\n{old}A {{~~slow~>fast~~}}{{>>@ai:test<<}} change.\n\n{body}");
    fs::write(r.revision.snapshot().path.as_path(), &updated)?;
    r.reload()?;
    assert_eq!(r.page.blocks[r.place.point.block].text, "My reading spot.");
    keys(&mut r, ".")?;
    assert_eq!(disk(&r)?, updated);
    keys(&mut r, "a")?;
    assert!(disk(&r)?.contains("A fast change."));
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "\x1b")?;
    assert_eq!(r.page.blocks[r.place.point.block].text, "My reading spot.");
    keys(&mut r, "u,x")?;
    assert!(disk(&r)?.contains("A slow change."));
    Ok(())
}

#[test]
fn empty_projection_and_empty_document_are_readable() -> Result<()> {
    for s in [
        "",
        "\n",
        "{++Only added++}{>>@ai:test<<}",
        "{>>Entire file<<}",
    ] {
        let (_dir, mut r) = fixture(s)?;
        render(&mut r, 50, 16);
        keys(&mut r, "Gg.,\x1bpz")?;
        assert_eq!(disk(&r)?, s);
    }
    Ok(())
}

#[test]
fn margin_excerpt_follows_the_edit_in_both_projections() -> Result<()> {
    let source = "Support will reply {~~quickly~>within one business day~~}{>>@ai:test<<}.";
    for prefix in ["", &"Earlier words. ".repeat(180)] {
        let (_dir, mut r) = fixture(&format!("{prefix}{source}"))?;
        render(&mut r, 103, 24);
        keys(&mut r, ".")?;
        for expected in ["quickly.", "within one business day."] {
            for width in [104, 132] {
                let screen = render(&mut r, width, 24);
                let quote = screen
                    .lines()
                    .filter_map(|line| line.split_once("▏ ").map(|(_, text)| text))
                    .take_while(|text| !text.starts_with('−'))
                    .collect::<Vec<_>>()
                    .join(" ");
                if prefix.is_empty() {
                    assert!(quote.is_empty(), "{screen}");
                } else {
                    assert!(quote.ends_with(expected), "{screen}");
                }
            }
            assert!(!render(&mut r, 103, 24).contains("DISCUSSION"));
            keys(&mut r, "p")?;
        }
    }
    Ok(())
}

#[test]
fn margin_excerpt_adds_a_second_row_only_for_a_long_edit() -> Result<()> {
    let source = "Earlier details. 通知 {~~cafe\u{301} hours~>updated cafe\u{301} opening hours~~}{>>@ai:test<<} to the wider community.";
    let (_dir, mut r) = fixture(&format!("{}{source}", "Details. ".repeat(200)))?;
    render(&mut r, 104, 24);
    keys(&mut r, ".")?;
    let screen = render(&mut r, 104, 24);
    let mut margin = screen.lines().filter_map(|line| line.split_once("▏ "));
    let (_, quote) = margin.next().unwrap();
    assert!(quote.starts_with('…') && quote.ends_with('…'), "{screen}");
    assert!(quote.contains("cafe\u{301} hours"), "{screen}");
    assert_eq!(margin.next().unwrap().1, "2 edits together");
    assert!(margin.next().unwrap().1.starts_with('+'), "{screen}");
    keys(&mut r, "p")?;
    let screen = render(&mut r, 104, 24);
    assert!(
        screen.contains("▏ …updated cafe\u{301} opening"),
        "{screen}"
    );
    assert!(screen.contains("▏ hours…"), "{screen}");
    Ok(())
}

#[test]
fn compare_in_context_finds_the_phrase_in_a_long_paragraph() -> Result<()> {
    let s = format!(
        "{}{{~~quickly~>within a day~~}}{{>>@ai:test<<}}.",
        "Many words. ".repeat(100)
    );
    let (_dir, mut r) = fixture(&s)?;
    render(&mut r, 54, 16);
    let start = r.place;
    keys(&mut r, ".")?;
    assert!(r.place.point.byte > 1000);
    assert!(render(&mut r, 54, 16).contains("quickly."));
    keys(&mut r, "p")?;
    assert_eq!(r.mode, Mode::Note(0));
    assert!(render(&mut r, 54, 16).contains("within a day."));
    keys(&mut r, "\x1b")?;
    assert_eq!(r.place, start);
    assert_eq!(disk(&r)?, s);
    Ok(())
}

#[test]
fn repeated_text_highlights_and_changes_only_the_suggested_occurrence() -> Result<()> {
    let (_dir, mut r) = fixture("Slow, {~~Slow~>fast~~}{>>@ai:test<<}.")?;
    render(&mut r, 54, 16);
    keys(&mut r, ".")?;
    let screen = render(&mut r, 54, 16);
    let (x, y) = cell(&screen, "Slow, Slow");
    let painted = frame(&mut r, 54, 16);
    for col in 0..10 {
        let highlighted = painted[(x + col, y)].bg == r.palette.deletion_active;
        assert_eq!(highlighted, col >= 6, "{col}\n{screen}");
    }
    keys(&mut r, "a")?;
    assert_eq!(disk(&r)?, "Slow, fast.");
    Ok(())
}

#[test]
fn comments_on_code_leave_the_fence_and_its_contents_unchanged() -> Result<()> {
    let s = "~~~rs\nlet n = 3;\n~~~\n";
    let (_dir, mut r) = fixture(s)?;
    render(&mut r, 54, 16);
    keys(&mut r, "cName the limit.\n")?;
    assert!(r.revision.snapshot().content.starts_with(s));
    assert!(r.revision.doc().items[0].block_anchor.is_some());
    assert_eq!(r.revision.doc().summary().waiting_on_agent, 1);
    Ok(())
}

#[test]
fn wide_panes_lend_space_only_to_visible_sidebars() -> Result<()> {
    let source = format!(
        "# Journey\n\n## Outbound\n\n{} {{==Gate==}}{{>>Which platform?<<}}\n\n## Return\n\nHome.",
        (0..600).map(|i| format!("train-{i} ")).collect::<String>()
    );
    let (_dir, mut r) = fixture(&source)?;
    for w in [80, 103, 104, 114, 132, 180] {
        let initial = render(&mut r, w, 24);
        assert!(!initial.contains("CONTENTS"));
        assert_eq!(r.page.width, usize::from(w) - 5);
        assert!(initial.lines().any(|l| l.width() >= usize::from(w) - 10));
    }
    for w in [114, 152] {
        render(&mut r, w, 24);
        for _ in 0..12 {
            r.key(KeyCode::Down.into())?;
            frame(&mut r, w, 24);
        }
        let before = render(&mut r, w, 24);
        let place = r.place;
        r.key(KeyCode::Char('.').into())?;
        let discussion = render(&mut r, w, 24);
        assert!(
            discussion.contains("DISCUSSION") && discussion.contains("Which platform?"),
            "{discussion}"
        );
        assert!(!discussion.contains("CONTENTS"));
        r.key(KeyCode::Esc.into())?;
        let after = render(&mut r, w, 24);
        assert_eq!(r.place, place);
        assert_eq!(after, before);
        for pinned in [true, false] {
            r.key(KeyCode::Char('O').into())?;
            let screen = render(&mut r, w, 24);
            assert_eq!(screen.contains("CONTENTS"), pinned);
            assert_eq!(r.page.width < usize::from(w) - 5, pinned);
        }
        assert_eq!(r.place, place);
    }
    frame(&mut r, 104, 19);
    let full_width = r.page.width;
    r.key(KeyCode::Char('O').into())?;
    assert!(render(&mut r, 104, 20).contains("CONTENTS"));
    assert!(r.page.width < full_width);
    assert!(!render(&mut r, 104, 19).contains("CONTENTS"));
    assert_eq!(r.page.width, full_width);
    Ok(())
}

#[test]
fn the_pinned_outline_marks_only_the_current_subheading() -> Result<()> {
    let doc =
        "# Guide\n\n## Shore\n\n### Reeds\n\nGrass\n\n### Dunes\n\nSand\n\n## Inland\n\nA pond";
    let (_dir, mut r) = fixture(doc)?;
    render(&mut r, 120, 32);
    r.key(KeyCode::Char('O').into())?;
    let start = render(&mut r, 120, 32);
    assert!(!start.contains("╰ Shore"), "{start}");
    assert!(start.contains("╰ Reeds"), "{start}");
    tap(&mut r, &start, "╰ Dunes")?;
    let jumped = render(&mut r, 120, 32);
    let buf = frame(&mut r, 120, 32);
    assert_eq!(buf[cell(&jumped, "╰ Reeds")].fg, r.palette.muted);
    assert_eq!(buf[cell(&jumped, "› Dunes")].fg, r.palette.heading);
    Ok(())
}

#[test]
fn section_navigation_follows_headings_and_gives_space_back_to_small_panes() -> Result<()> {
    let doc = "# Guide\n\n## Shore\n\nIntro\n\n### Reeds\n\nGrass\n\n## Inland\n\nA pond\n\n## Log\n\nEnd";
    let (_dir, mut r) = fixture(doc)?;
    let desktop = render(&mut r, 120, 32);
    assert!(!desktop.contains("CONTENTS"), "{desktop}");
    r.key(KeyCode::Char('O').into())?;
    let desktop = render(&mut r, 120, 32);
    assert!(
        desktop.contains("CONTENTS") && desktop.contains("01  /  03"),
        "{desktop}"
    );
    assert_eq!(r.page.headings.len(), 5);
    for width in [131, 132, 133] {
        let screen = render(&mut r, width, 24);
        let outline = cell(&screen, "CONTENTS").0;
        let body = cell(&screen, "Intro").0;
        assert_eq!(outline < body, width >= 132, "{width} columns\n{screen}");
    }
    let phone = render(&mut r, 46, 31);
    assert!(!phone.contains("CONTENTS"));
    assert!(phone.contains("/draft.md  SHORE"), "{phone}");
    r.key(KeyCode::Char(']').into())?;
    let second = render(&mut r, 46, 31);
    assert!(
        second.contains("02  /  03") && second.lines().nth(4).unwrap().contains("Inland"),
        "{second}"
    );
    let before = (r.place, r.return_place);
    assert!(!r.key(KeyCode::Char('4').into())?);
    assert_eq!((r.place, r.return_place), before);
    let block = r.place.point.block;
    assert!(!render(&mut r, 46, 12).contains("02  /  03"));
    assert_eq!(r.place.point.block, block);
    keys(&mut r, "]")?;
    let last = render(&mut r, 120, 32);
    assert!(
        last.contains("03  /  03") && last.lines().nth(4).unwrap().contains("Log"),
        "{last}"
    );
    // Advancing from inside the final section should never wrap to the first.
    keys(&mut r, "j]")?;
    let end = render(&mut r, 120, 32);
    assert!(end.contains("03  /  03") && end.contains("End"), "{end}");
    keys(&mut r, "z")?;
    let quiet = render(&mut r, 120, 32);
    assert!(!quiet.contains("CONTENTS") && !quiet.contains("/  03") && quiet.contains("End"));
    keys(&mut r, "z[[")?;
    assert_eq!(r.place.top, 0);
    Ok(())
}

#[test]
fn chart_uses_the_fence_data_and_is_readable_at_phone_widths() -> Result<()> {
    let doc = "~~~mermaid\npie showData title Birds by species\n\"Sandpipers\":42\n\"Blackbirds\":18\n\"Gulls\":15\n\"Egrets\":5\n~~~";
    let (_dir, mut r) = fixture(doc)?;
    for width in [46, 120, 38, 22] {
        let screen = render(&mut r, width, 36);
        for text in [
            "Sandpipers",
            "52.5%",
            "22.5%",
            "18.75%",
            "6.25%",
            "Total  80",
        ] {
            assert!(screen.contains(text), "{width}: {screen}");
        }
        assert!(!screen.contains("mermaid"));
        let data: Vec<_> = screen
            .lines()
            .enumerate()
            .filter(|(_, s)| s.contains('█'))
            .collect();
        assert_eq!(data.len(), 4, "{screen}");
        assert!(data.windows(2).all(|pair| pair[0].0 + 1 < pair[1].0));
        if width >= 46 {
            let end: Vec<_> = data.iter().map(|(_, s)| s.width()).collect();
            assert!(end.iter().all(|n| *n == end[0]), "{screen}");
            assert!(data[0].1.matches('█').count() > data[1].1.matches('█').count());
        }
    }
    let other = figures::render("pie\n\"雪\": 0.25\n\"水\": 0.75", 40).unwrap();
    assert!(
        other.text.contains("25%")
            && other.text.contains("75%")
            && other.text.ends_with("Total  1")
    );
    for invalid in [
        "pie\n\"A\":0",
        "pie\n\"A\": -1",
        "pie\n\"A\":1\nbad",
        "pie\n\"A\":NaN",
    ] {
        assert!(figures::render(invalid, 40).is_none());
    }
    Ok(())
}

#[test]
fn diagrams_adapt_to_columns_and_keep_unrecognized_source() -> Result<()> {
    let flow = "flowchart LR\nA[Draft report] --> B{Check count}\nB -->|Comments| C[Revise report]\nC --> B\nB -->|Approved| D([Publish])";
    for w in 16..=120 {
        let figure = figures::render(flow, w).unwrap();
        for label in [
            "Draft report",
            "Check count",
            "Comments",
            "Revise report",
            "Approved",
            "Publish",
        ] {
            assert!(figure.text.contains(label), "{w}: {}", figure.text);
        }
        if w == 41 {
            assert!(figure.text.contains("◀") && figure.text.contains("▼"));
        }
        if w == 68 {
            assert!(figure.text.contains("▲") && figure.text.contains("▶"));
        }
        if w >= 30 {
            assert!(figure.text.lines().all(|s| s.width() <= w));
        }
    }
    let sequence = "sequenceDiagram\naccTitle: Review\naccDescr: Note\nparticipant A as Reader\nactor B\nA->>B: Hello\nB-->>A: Thank you";
    let diagram = figures::render(sequence, 42).unwrap();
    assert!(
        diagram.text.contains("Reader ──▶ B")
            && diagram.text.contains("B ┄┄▶ Reader")
            && diagram.text.contains("Thank you")
    );
    let (_dir, mut r) =
        fixture("~~~mermaid\nflowchart TD\nA[Unclosed --> B\n~~~\n\n~~~mermaid\npie\n\"A\":1")?;
    let screen = render(&mut r, 46, 32);
    assert!(
        screen.contains("A[Unclosed --> B") && screen.contains("\"A\":1"),
        "{screen}"
    );
    assert!(!screen.contains("Total"));
    Ok(())
}

#[test]
fn expanding_reflows_only_the_selected_block_in_the_current_projection() -> Result<()> {
    let document = format!(
        "- Intro\n  - Nested\n\n| Location | Best time |\n| --- | --- |\n| Observation platform | {{~~Low tide~>Falling tide~~}} |\n\n{}",
        "Unrelated text.\n\n".repeat(200)
    );
    let (_dir, mut r) = fixture(&document)?;
    render(&mut r, 34, 25);
    keys(&mut r, "p")?;
    let narrow = render(&mut r, 34, 25);
    assert!(narrow.contains("Best time  Falling tide"), "{narrow}");
    let reading_width = r.page.width;
    r.inspect(2);
    let wide = render(&mut r, 96, 30);
    assert!(
        wide.contains("Observation platform   Falling tide"),
        "{wide}"
    );
    assert_eq!(r.page.width, reading_width);
    let expanded = r.expanded.as_ref().unwrap();
    assert_eq!(expanded.rows.len(), 3);
    assert!(expanded.rows.iter().all(|row| row.block == 2));

    r.inspect(1);
    let list = render(&mut r, 96, 30);
    assert!(
        list.contains("• Nested") && !list.contains("Intro"),
        "{list}"
    );
    assert!(r.expanded.as_ref().unwrap().replacement.is_none());
    Ok(())
}

#[test]
fn viewer_resizes_switches_between_figures_and_preserves_the_reading_position() -> Result<()> {
    use KeyCode::*;
    let doc = "# Example\n\n~~~mermaid\npie\n\"Red\":9\n\"Green\":1\n~~~\n\n~~~js\nfunction answer() { return 42; }\n~~~\n\nEnd";
    let (_dir, mut r) = fixture(doc)?;
    render(&mut r, 45, 30);
    r.key(Right.into())?;
    let at = r.place;
    let menu = phone(&mut r, &[Enter])?;
    assert!(menu.contains("› v Expand"));
    phone(&mut r, &[Enter])?;
    assert!(render(&mut r, 110, 22).contains("90%"));
    r.key(Enter.into())?;
    let raw = render(&mut r, 45, 18);
    assert!(
        raw.contains("~~~mermaid") && raw.contains("\"Red\":9") && !raw.contains("90%"),
        "{raw}"
    );
    r.key(Right.into())?;
    let wide = render(&mut r, 120, 31);
    assert!(
        wide.contains("JavaScript") && wide.contains("return 42;") && !wide.contains("Green"),
        "{wide}"
    );
    let small = render(&mut r, 22, 9);
    assert!(small.contains('↳'), "{small}");
    r.key(Esc.into())?;
    render(&mut r, 45, 30);
    assert_eq!(r.place, at);
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(disk(&r)?, doc);
    Ok(())
}

#[test]
fn previews_require_local_images_and_g_toggles_full_resolution() -> Result<()> {
    let doc = "![Dawn](dawn.png)\n\n![Web](https://example.com/a.png)\n\n![Missing](bad.jpg)\n\n![Outside](../dawn.png)";
    let dir = tempfile::tempdir()?;
    let folder = dir.path().join("docs");
    fs::create_dir(&folder)?;
    let path = folder.join("draft.md");
    fs::write(&path, doc)?;
    let mut r = Reader::new(files::read_document(&DocumentPath::resolve(&path)?)?);
    let image = image::RgbaImage::from_pixel(60, 20, image::Rgba([90, 100, 220, 255]));
    // The outside image must exist, or its placeholder would only mean it is missing.
    image.save(dir.path().join("dawn.png"))?;
    image.save(folder.join("dawn.png"))?;
    fs::write(folder.join("bad.jpg"), b"broken")?;
    let text = render(&mut r, 45, 31);
    assert!(
        text.contains('▀')
            && text.contains("Dawn")
            && text.contains("▧  Web")
            && text.contains("▧  Outside")
            && text.contains("▧  Missing"),
        "{text}"
    );
    assert!(!r.can_edit());
    r.key(KeyCode::Char('v').into())?;
    render(&mut r, 45, 31);
    assert!(!r.graphics.pending() && placed(&mut r)?.is_empty());
    r.key(KeyCode::Char('g').into())?;
    render(&mut r, 45, 31);
    assert!(r.graphics.pending() && placed(&mut r)?.is_empty());
    let commands = uploaded(&mut r)?;
    assert!(commands.contains("a=t,") && commands.contains("s=60,v=20,q=2,f=24,o=z,"));
    render(&mut r, 45, 31);
    assert!(placed(&mut r)?.contains("x=0,y=0,w=60,h=20,"));
    // The choice holds on the page, where the picture is already uploaded.
    r.key(KeyCode::Esc.into())?;
    render(&mut r, 45, 31);
    assert!(!r.graphics.pending() && placed(&mut r)?.contains("a=p,"));
    r.graphics.toggle();
    assert!(!r.graphics.detected());
    render(&mut r, 45, 31);
    assert!(placed(&mut r)?.contains("a=d,d=i,"));
    Ok(())
}

fn placed(r: &mut Reader) -> Result<String> {
    let mut out = Vec::new();
    r.graphics.place(&mut out)?;
    Ok(String::from_utf8(out)?)
}

fn uploaded(r: &mut Reader) -> Result<String> {
    let mut out = Vec::new();
    r.graphics.upload(&mut out)?;
    Ok(String::from_utf8(out)?)
}

/// A page with one 80 by 80 picture between paragraphs, uploaded and placed.
fn illustrated(pixel: image::Rgba<u8>) -> Result<(TempDir, Reader)> {
    let (dir, mut r) = fixture(&format!(
        "Before.\n\n![Dawn](dawn.png)\n\n{}",
        "After.\n\n".repeat(40)
    ))?;
    image::RgbaImage::from_pixel(80, 80, pixel).save(dir.path().join("dawn.png"))?;
    r.graphics.detected();
    render(&mut r, 45, 31);
    uploaded(&mut r)?;
    render(&mut r, 45, 31);
    assert!(placed(&mut r)?.contains("a=p,"));
    Ok((dir, r))
}

#[test]
fn scrolling_crops_and_moves_a_picture_without_sending_it_again() -> Result<()> {
    let (_dir, mut r) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    render(&mut r, 45, 31);
    assert!(
        placed(&mut r)?.is_empty(),
        "an unchanged frame sends nothing"
    );
    let source = |commands: &str| -> (u32, u32) {
        let number = |key: &str| {
            let rest = commands.split_once(key).unwrap().1;
            rest.split_once(',').unwrap().0.parse().unwrap()
        };
        (number(",y="), number(",h="))
    };
    let mut cropped = 0;
    for _ in 0..40 {
        r.scroll_rows(1);
        render(&mut r, 45, 31);
        assert!(!r.graphics.pending());
        let commands = placed(&mut r)?;
        assert!(!commands.contains("a=t"));
        if commands.contains("a=d,d=i,") {
            assert!(cropped > 1);
            return Ok(());
        }
        if commands.contains("a=p,") {
            let (y, h) = source(&commands);
            assert_eq!(y + h, 80, "only the top goes past the edge");
            cropped += usize::from(y > 0);
        }
    }
    panic!("the picture never left the page");
}

#[test]
fn a_resize_keeps_uploaded_pictures_and_places_them_again() -> Result<()> {
    let (_dir, mut r) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    for (width, height) in [(45, 31), (60, 31), (38, 20)] {
        r.graphics.resized();
        render(&mut r, width, height);
        assert!(!r.graphics.pending(), "{width} by {height}");
        let commands = placed(&mut r)?;
        assert!(commands.contains("a=p,") && !commands.contains("a=d,"));
        assert!(placed(&mut r)?.is_empty());
    }
    Ok(())
}

#[test]
fn the_expanded_view_enlarges_a_picture_only_while_it_adds_detail() -> Result<()> {
    let rows = |size: u32, height: u16| -> Result<(usize, usize)> {
        let (dir, mut r) = fixture("![Dawn](dawn.png)\n\nText.")?;
        image::RgbaImage::from_pixel(size, size, image::Rgba([90, 100, 220, 255]))
            .save(dir.path().join("dawn.png"))?;
        let count = |r: &mut Reader| {
            let screen = render(r, 124, height);
            screen.lines().filter(|l| l.contains('▀')).count()
        };
        let inline = count(&mut r);
        r.key(KeyCode::Char('v').into())?;
        Ok((inline, count(&mut r)))
    };
    assert_eq!(rows(1200, 60)?, (24, 55));
    assert_eq!(rows(1200, 44)?, (24, 39));
    assert_eq!(rows(80, 60)?, (24, 24));
    Ok(())
}

#[test]
fn the_file_panel_fades_pictures_and_cuts_them_off_where_it_starts() -> Result<()> {
    // The last row and the ID of each picture or veil in these commands.
    let runs = |commands: &str| -> Vec<(u16, u32)> {
        let number = |s: &str, key: &str| -> u32 {
            let rest = s.split_once(key).unwrap().1;
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap();
            rest[..end].parse().unwrap()
        };
        commands
            .split("\x1b7")
            .filter(|s| s.contains("a=p,"))
            .map(|s| {
                let bottom = number(s, "\x1b[") + number(s, ",r=") - 1;
                (bottom as u16, number(s, "a=p,i="))
            })
            .collect()
    };
    let (_dir, mut r) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    for height in [31, 14] {
        render(&mut r, 45, height);
        let page = placed(&mut r)?;
        keys(&mut r, "i")?;
        let screen = render(&mut r, 45, height);
        let (_, top) = cell(&screen, "File path");
        let open = placed(&mut r)?;
        assert!(!r.graphics.pending() && !open.contains("a=d,d=i,i=1,"));
        let shown = runs(&open);
        assert!(shown.iter().any(|&(_, id)| id > 1), "no veil: {open}");
        assert!(shown.iter().all(|&(bottom, _)| bottom <= top), "{screen}");
        // The short pane's picture reaches the panel, so it has to be cut.
        if height == 14 {
            assert!(runs(&page).iter().any(|&(bottom, _)| bottom > top));
            assert!(shown.contains(&(top, 1)), "{shown:?}\n{screen}");
        }
        r.key(KeyCode::Esc.into())?;
        render(&mut r, 45, height);
        assert!(!r.graphics.pending());
        assert!(placed(&mut r)?.contains("a=d,d=i,i=2,"));
    }
    Ok(())
}

#[test]
fn line_focus_veils_the_pictures_around_the_passage_without_sending_them_again() -> Result<()> {
    let (dir, mut r) = fixture("Before.\n\n![Dawn](dawn.png)\n\nAfter.")?;
    image::RgbaImage::from_pixel(80, 80, image::Rgba([90, 100, 220, 255]))
        .save(dir.path().join("dawn.png"))?;
    r.graphics.detected();
    render(&mut r, 45, 40);
    uploaded(&mut r)?;
    render(&mut r, 45, 40);
    placed(&mut r)?;
    let step = |r: &mut Reader, key| -> Result<String> {
        r.key(KeyCode::Char(key).into())?;
        render(r, 45, 40);
        assert!(!r.graphics.pending());
        placed(r)
    };
    // The veil is one translucent pixel above the picture, sent once.
    let first = step(&mut r, 'f')?;
    assert_eq!(first.matches("a=t,").count(), 1, "{first}");
    assert!(first.contains("a=t,i=2,s=1,v=1,") && first.contains("a=p,i=2,p=1,"));
    assert!(first.contains("z=2,") && !first.contains("a=d,"));
    // The picture itself is the passage in focus.
    let picture = step(&mut r, 'j')?;
    assert!(picture.contains("a=p,i=1,") && picture.contains("a=d,d=i,i=2,p=1,"));
    let after = step(&mut r, 'j')?;
    assert!(after.contains("a=p,i=2,p=1,") && !after.contains("a=t,"));
    // A new theme changes the paper, so the veil has to match it.
    let theme = step(&mut r, 't')?;
    assert!(theme.contains("a=d,d=I,i=2,") && theme.contains("a=p,i=3,p=1,"));
    let off = step(&mut r, 'f')?;
    assert!(off.contains("a=d,d=i,i=3,p=1,"));
    let mut out = Vec::new();
    r.graphics.clear(&mut out)?;
    let freed = String::from_utf8(out)?;
    assert!(freed.contains("d=I,i=1,") && freed.contains("d=I,i=3,"));
    Ok(())
}

#[test]
fn line_focus_stops_once_at_a_picture_that_fits() -> Result<()> {
    let (dir, mut r) = fixture("Before.\n\n![Dawn](dawn.png)\n\nAfter.")?;
    image::RgbaImage::from_pixel(80, 80, image::Rgba([90, 100, 220, 255]))
        .save(dir.path().join("dawn.png"))?;
    render(&mut r, 45, 20);
    keys(&mut r, "f")?;
    for (height, fits) in [(20, true), (9, false)] {
        let before = render(&mut r, 45, height);
        let mut screens = vec![];
        while r.place.point.block < 2 {
            screens.push(render(&mut r, 45, height));
            r.key(KeyCode::Down.into())?;
        }
        assert_eq!(screens.len() == 2, fits, "{screens:#?}");
        // The picture's caption shows by the last stop.
        assert!(screens.last().unwrap().contains("Dawn"), "{screens:#?}");
        for screen in screens.into_iter().rev() {
            r.key(KeyCode::Up.into())?;
            assert_eq!(render(&mut r, 45, height), screen);
        }
        assert_eq!(render(&mut r, 45, height), before);
    }
    // Tapping any part of the picture marks it, and a second tap expands it.
    let screen = render(&mut r, 45, 20);
    tap(&mut r, &screen, "▀")?;
    assert_eq!(r.place.point, layout::Point { block: 1, byte: 0 });
    let marked = render(&mut r, 45, 20);
    tap(&mut r, &marked, "Dawn")?;
    assert!(matches!(r.mode, Mode::Inspect { block: 1, .. }));
    Ok(())
}

#[test]
fn the_preview_stays_under_opaque_pictures_only() -> Result<()> {
    let (_dir, mut opaque) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    assert!(render(&mut opaque, 45, 31).contains('▀'));
    let (_dir, mut clear) = illustrated(image::Rgba([90, 100, 220, 120]))?;
    assert!(!render(&mut clear, 45, 31).contains('▀'));
    // The preview returns when a resize drops the upload.
    let mut out = Vec::new();
    clear.graphics.clear(&mut out)?;
    assert!(String::from_utf8(out)?.contains("a=d,d=I,"));
    assert!(render(&mut clear, 45, 31).contains('▀'));
    assert!(clear.graphics.pending());
    Ok(())
}

#[test]
fn an_upload_has_only_the_pixels_its_cells_can_show() -> Result<()> {
    let sent = |pixel| -> Result<(String, String, String)> {
        let (dir, mut r) = fixture("![Dawn](dawn.png)\n\nText.")?;
        image::RgbaImage::from_pixel(1200, 1200, pixel).save(dir.path().join("dawn.png"))?;
        r.graphics.detected();
        r.graphics.cell = Some((8, 16));
        render(&mut r, 45, 31);
        let small = uploaded(&mut r)?;
        render(&mut r, 45, 31);
        placed(&mut r)?;
        // The copy on the terminal stands in until the larger one arrives.
        render(&mut r, 90, 31);
        assert!(!r.graphics.missing());
        let stretched = placed(&mut r)?;
        let large = uploaded(&mut r)?;
        render(&mut r, 90, 31);
        assert!(!r.graphics.pending());
        let replaced = placed(&mut r)?;
        if !large.is_empty() {
            assert!(replaced.contains("a=p,i=2,") && replaced.contains("a=d,d=I,i=1,"));
        }
        // A smaller window reuses the larger copy.
        render(&mut r, 45, 31);
        assert!(!r.graphics.pending());
        Ok((small, stretched, large))
    };
    let (small, stretched, large) = sent(image::Rgba([90, 100, 220, 255]))?;
    let width = |commands: &str| -> u32 {
        let rest = commands.split_once(",s=").unwrap().1;
        rest.split_once(',').unwrap().0.parse().unwrap()
    };
    assert!(small.contains("f=24,") && stretched.contains("a=p,i=1,"));
    assert!(width(&small) < width(&large) && width(&large) < 1200);
    // Resizing translucent pixels would change their edges.
    let (clear, _, again) = sent(image::Rgba([90, 100, 220, 120]))?;
    assert!(clear.contains("s=1200,v=1200,q=2,f=32,") && again.is_empty());
    Ok(())
}

#[test]
fn losing_focus_frees_only_the_pictures_off_the_page() -> Result<()> {
    let (_dir, mut r) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    let trimmed = |r: &mut Reader| -> Result<String> {
        let mut out = Vec::new();
        r.graphics.trim(&mut out)?;
        Ok(String::from_utf8(out)?)
    };
    assert!(trimmed(&mut r)?.is_empty());
    r.scroll_rows(40);
    render(&mut r, 45, 31);
    placed(&mut r)?;
    assert!(trimmed(&mut r)?.contains("a=d,d=I,"));
    r.scroll_rows(-40);
    render(&mut r, 45, 31);
    assert!(r.graphics.missing());
    Ok(())
}

#[test]
fn a_reloaded_picture_replaces_the_old_upload() -> Result<()> {
    let (dir, mut r) = illustrated(image::Rgba([90, 100, 220, 255]))?;
    image::RgbaImage::from_pixel(80, 80, image::Rgba([0, 0, 0, 255]))
        .save(dir.path().join("dawn.png"))?;
    r.reload()?;
    render(&mut r, 45, 31);
    assert!(r.graphics.pending());
    assert!(placed(&mut r)?.contains("a=d,d=I,"));
    assert!(uploaded(&mut r)?.contains("a=t,"));
    Ok(())
}

#[test]
fn chart_search_follows_a_label_across_reflow_and_comments_stay_on_the_fence() -> Result<()> {
    let doc = "~~~mermaid\npie title Weather\n\"Rain\":100\n\"Snow\":9\n\"Clouds\":40\n~~~\n";
    let (_dir, mut r) = fixture(doc)?;
    render(&mut r, 112, 25);
    keys(&mut r, "/Snow\n")?;
    for width in [26, 80, 38, 22] {
        let screen = frame(&mut r, width, 28);
        assert!(
            screen
                .content
                .iter()
                .any(|c| c.symbol() == "S" && c.bg == r.palette.selection)
        );
        assert_eq!(r.place.point, r.search.matches[0].0);
    }
    keys(&mut r, "\x1bcConfirm total\n")?;
    assert!(r.revision.snapshot().content.starts_with(doc));
    assert!(r.revision.doc().items[0].block_anchor.is_some());
    keys(&mut r, ".")?;
    assert!(render(&mut r, 48, 22).contains("Confirm total"));
    Ok(())
}

fn cell(screen: &str, label: &str) -> (u16, u16) {
    screen
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let end = line.find(label)?;
            Some((line[..end].width() as u16, y as u16))
        })
        .unwrap_or_else(|| panic!("Missing {label:?} in\n{screen}"))
}

fn mouse(r: &mut Reader, kind: Mouse, (column, row): (u16, u16)) -> Result<bool> {
    r.mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn tap(r: &mut Reader, screen: &str, label: &str) -> Result<()> {
    let point = cell(screen, label);
    assert!(!mouse(r, Mouse::Down(Left), point)?);
    assert!(
        mouse(r, Mouse::Up(Left), point)?,
        "tap {label:?} in\n{screen}"
    );
    Ok(())
}

#[test]
fn footer_buttons_cover_both_ends_and_ignore_shortcuts_in_wide_file_names() -> Result<()> {
    for (width, label) in [(22, "↵ menu"), (110, "↵ actions"), (110, "? keys")] {
        for end in [false, true] {
            let (_dir, mut r) = named_fixture("雪 ↵ actions.md", "Text.")?;
            let screen = render(&mut r, width, 16);
            let line = screen.lines().last().unwrap();
            // render includes a blank cell after the double-width character.
            let start = line.rfind(label).unwrap();
            let x = line[..start].chars().count() as u16;
            if width == 110 {
                assert!(
                    line.contains("雪") && line.matches("↵ actions").count() == 2,
                    "{line}"
                );
                let name = line[..line.find("↵ actions").unwrap()].chars().count() as u16;
                for col in name..name + "↵ actions".width() as u16 {
                    assert_eq!(
                        r.pointer.at((col, 15).into()),
                        Some(pointer::Target::Key(KeyCode::Char('i'))),
                        "{line}"
                    );
                }
            }
            let last = x + label.width() as u16 - 1;
            assert_eq!(r.pointer.at((x - 1, 15).into()), None);
            assert_eq!(r.pointer.at((last + 1, 15).into()), None);
            let point = (if end { last } else { x }, 15);
            mouse(&mut r, Mouse::Down(Left), point)?;
            assert!(mouse(&mut r, Mouse::Up(Left), point)?, "{line}");
            if label == "? keys" {
                assert_eq!(r.mode, Mode::Help);
            } else {
                assert!(matches!(r.mode, Mode::Actions { .. }));
            }
        }
    }
    Ok(())
}

#[test]
fn help_leads_with_review_shortcuts_only_when_there_are_notes() -> Result<()> {
    let (_dir, mut r) = fixture("{==Today.==}{>>@ai:test: When?<<}")?;
    keys(&mut r, "?")?;
    for (width, height) in [(80, 24), (40, 12), (38, 11)] {
        let screen = render(&mut r, width, height);
        for shortcut in [
            ". ,      Next / previous note",
            "c        Comment or reply",
            "s        Preview feedback",
            "y        Copy from preview",
        ] {
            assert!(screen.contains(shortcut), "{screen}");
        }
    }
    let tiny = render(&mut r, 22, 7);
    assert!(tiny.contains("Help"), "{tiny}");

    let (_plain, mut r) = fixture("Today.")?;
    keys(&mut r, "?")?;
    let screen = render(&mut r, 40, 12);
    assert!(screen.contains("← →      Previous / next"), "{screen}");
    let full = render(&mut r, 80, 60);
    assert_eq!(full.matches("Comment or reply").count(), 1, "{full}");
    Ok(())
}

#[test]
fn review_footer_reserves_complete_controls_before_and_after_a_reply() -> Result<()> {
    use KeyCode::*;
    let source = "# Plan\n\n## Timing\n\n{==Today.==}{>>@ai:test: When?<<}\n\n\
                  ## Support\n\nA {~~slow~>fast~~}{>>@ai:test<<} reply.\n\nMore text.";
    let (_dir, mut r) = fixture(source)?;
    let page = render(&mut r, 40, 12);
    let footer = page.lines().last().unwrap().trim();
    assert!(
        footer.starts_with("i ") && footer.ends_with("/draft.md  . note  ↵ menu  ?"),
        "{footer}"
    );
    for pending in [false, true] {
        if pending {
            let page = render(&mut r, 40, 12);
            tap(&mut r, &page, ". note")?;
            assert_eq!(r.mode, Mode::Note(0));
            keys(&mut r, "cTomorrow.\n?\x1b")?;
        }
        for width in 22..=80 {
            let screen = render(&mut r, width, 12);
            let line = screen.lines().last().unwrap();
            // Only the leading path may be shortened.
            assert!(!line[line.rfind('.').unwrap()..].contains('…'), "{line}");
            assert_eq!(line.contains("s preview"), pending);
            if width >= 40 {
                assert!(line.contains(". note") && line.contains("↵ menu"), "{line}");
            }
            for (label, key) in [(".", Char('.')), ("↵", Enter), ("?", Char('?'))] {
                let start = line
                    .rfind(label)
                    .unwrap_or_else(|| panic!("{width}: {line}"));
                let x = line[..start].width() as u16;
                assert_eq!(
                    r.pointer.at((x, 11).into()),
                    Some(pointer::Target::Key(key)),
                    "{line}"
                );
            }
        }
        let page = render(&mut r, 40, 12);
        tap(&mut r, &page, "?")?;
        assert_eq!(r.mode, Mode::Help);
        keys(&mut r, "\x1b")?;
    }
    keys(&mut r, "f")?;
    let focused = render(&mut r, 40, 12);
    let line = focused.lines().last().unwrap();
    assert!(
        line.contains(". note") && line.contains("↵ menu") && line.contains('?'),
        "{line}"
    );
    Ok(())
}

#[test]
fn view_and_theme_actions_show_their_effect_and_keep_the_current_view_separate() -> Result<()> {
    let source = "A {~~slow~>fast~~}{>>@ai:test<<} reply.";
    let (_dir, mut r) = fixture(source)?;
    r.palette = Palette::new(Theme::Light);
    let screen = render(&mut r, 80, 24);
    let footer = screen.lines().last().unwrap();
    assert!(!footer.contains("‹ Back") && !footer.contains("Top ↑"));
    assert!(
        footer.contains("p Show proposed") && !footer.contains("Tab"),
        "{screen}"
    );
    assert!(!footer.contains("Original"));
    let (x, y) = cell(&screen, "Original");
    assert_eq!(r.pointer.at((x, y).into()), None);
    tap(&mut r, &screen, "p Show proposed")?;
    let screen = render(&mut r, 80, 24);
    assert!(screen.contains("Proposed") && screen.contains("A fast reply."));
    assert!(screen.lines().last().unwrap().contains("p Show original"));
    keys(&mut r, "\n")?;
    let menu = render(&mut r, 80, 24);
    assert!(menu.contains("t Use dark theme"), "{menu}");
    keys(&mut r, "t")?;
    assert_eq!(r.palette.theme, Theme::Dark);
    assert!(render(&mut r, 80, 24).contains("Dark theme"));
    assert_eq!(r.side, Projection::Proposed);

    // The page and an open discussion switch it with the same key.
    keys(&mut r, "t")?;
    assert_eq!(r.palette.theme, Theme::Light);
    keys(&mut r, ".t")?;
    assert_eq!(r.palette.theme, Theme::Dark);
    assert!(matches!(r.mode, Mode::Note(_)));
    // A discussion's menu doesn't offer it, so the key does nothing there.
    keys(&mut r, "\nt")?;
    assert_eq!(r.palette.theme, Theme::Dark);
    assert!(matches!(r.mode, Mode::Actions { note: Some(_), .. }));
    keys(&mut r, "\x1b\x1b")?;
    let narrow = render(&mut r, 40, 12);
    tap(&mut r, &narrow, "↵ menu")?;
    let menu = render(&mut r, 40, 12);
    assert!(menu.contains("Actions · Proposed"), "{menu}");
    tap(&mut r, &menu, "Show original")?;
    assert_eq!(r.side, Projection::Original);
    keys(&mut r, "\n")?;
    let menu = render(&mut r, 40, 12);
    assert!(menu.contains("Show proposed"));
    tap(&mut r, &menu, "Use light theme")?;
    assert_eq!(r.theme_change, Some(Theme::Light));
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn compact_footer_omits_controls_that_do_not_fit_and_keeps_notices_inert() -> Result<()> {
    let (_dir, mut r) = fixture("A {~~slow~>fast~~}{>>@ai:test<<} change.\n\nPlain text.")?;
    render(&mut r, 26, 16);
    keys(&mut r, "j")?;
    let screen = render(&mut r, 26, 16);
    let line = screen.lines().last().unwrap();
    assert_eq!(line.trim(), ". note      ↵ menu  ?");
    let (x, y) = cell(&screen, ". note");
    for col in x + 6..x + 12 {
        assert_eq!(r.pointer.at((col, y).into()), None);
    }
    tap(&mut r, &screen, ". note")?;
    assert_eq!(r.mode, Mode::Note(0));
    keys(&mut r, "\x1b")?;
    for width in [26, 110] {
        for message in [
            "e edit   c comment   ↵ menu   ? keys",
            "Saved    s Preview  u Undo",
        ] {
            r.notice = Notice::Error(message.into());
            render(&mut r, width, 16);
            for y in 14..=15 {
                for x in 0..width {
                    assert_eq!(r.pointer.at((x, y).into()), None);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn footer_controls_follow_the_active_panel_and_figure_view() -> Result<()> {
    for width in [22, 110] {
        let (_dir, mut r) = fixture("~~~rust\nlet x = 1;\n~~~")?;
        render(&mut r, width, 16);
        r.key(KeyCode::Enter.into())?;
        let menu = render(&mut r, width, 16);
        tap(&mut r, &menu, "choose")?;
        let preview = render(&mut r, width, 16);
        tap(&mut r, &preview, "source")?;
        assert!(matches!(r.mode, Mode::Inspect { source: true, .. }));
        let source = render(&mut r, width, 16);
        tap(&mut r, &source, "preview")?;
        assert!(matches!(r.mode, Mode::Inspect { source: false, .. }));
        let preview = render(&mut r, width, 16);
        tap(&mut r, &preview, "Esc")?;
        assert_eq!(r.mode, Mode::Read);
    }
    Ok(())
}

#[test]
fn tapping_a_wrapped_passage_moves_the_live_discussion_across_the_breakpoint() -> Result<()> {
    let source = "# Guide\n\n## Begin\n\n{==Read the whole passage including the continuation.==}{>>Question: Ready?<<}{>>@ai:test: Yes!<<}\n\n## Next\n\nUnrelated.";
    let (_dir, mut r) = fixture(source)?;
    let initial = render(&mut r, 38, 25);
    let place = r.place;
    assert!(!initial.contains("Ready?"));
    assert!(cell(&initial, "continuation").1 > cell(&initial, "Read the").1);
    tap(&mut r, &initial, "continuation")?;
    for w in [38, 103, 104, 130, 103, 38] {
        let screen = render(&mut r, w, 25);
        assert_eq!(r.mode, Mode::Note(0));
        assert_eq!(screen.contains("DISCUSSION"), w >= 104, "{screen}");
        assert!(!screen.contains("CONTENTS"));
        assert_eq!(screen.matches("Question").count(), 1);
        let (x, y) = cell(&screen, "Ready?");
        if w >= 104 {
            assert!(x > 68, "{screen}");
        } else {
            assert!(
                y > cell(&screen, "continuation").1 && y < cell(&screen, "Next").1,
                "{screen}"
            );
        }
        assert!(screen.contains("Yes!"));
    }
    let open = render(&mut r, 38, 25);
    tap(&mut r, &open, "Read the")?;
    assert_eq!(render(&mut r, 38, 25), initial);
    assert_eq!(r.place, place);
    let desktop = render(&mut r, 104, 25);
    tap(&mut r, &desktop, "● Read")?;
    let open = render(&mut r, 104, 25);
    tap(&mut r, &open, "Close")?;
    assert_eq!(render(&mut r, 104, 25), desktop);
    assert!(!desktop.contains("CONTENTS"));
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn comparison_view_stays_visible_after_a_reply_at_every_breakpoint() -> Result<()> {
    let source = "# Plan\n\n## Timing\n\nA {~~slow~>fast~~}{>>@ai:test<<} reply.\n\n\
                  ## Contacts\n\n{==Two==}{>>@ai:test: Why?<<}\n\n{==Three==}{>>@ai:test: Who?<<}";
    let (_dir, mut r) = named_fixture("review-plan.md", source)?;
    render(&mut r, 80, 24);
    keys(&mut r, ".cTomorrow.\ng")?;
    for (w, h) in [(80, 24), (132, 27), (104, 24), (40, 12), (38, 24), (22, 7)] {
        for version in ["Original", "Proposed"] {
            let screen = render(&mut r, w, h);
            let (x, y) = cell(&screen, version);
            for col in x..x + version.width() as u16 {
                assert_eq!(r.pointer.at((col, y).into()), None, "{screen}");
            }
            assert!(screen.contains("s preview"), "{screen}");
            assert!(
                screen.contains("Agent 1") || screen.contains("1 for agent"),
                "{screen}"
            );
            assert!(
                screen.contains("You 2") || screen.contains("2 for you"),
                "{screen}"
            );
            r.key(KeyCode::Char('p').into())?;
        }
    }
    Ok(())
}

#[test]
fn review_status_tracks_turns_and_keeps_preview_available() -> Result<()> {
    let source = "# Plan\n\n## Timing\n\n{==Start now.==}{>>@ai:test: When?<<}\n\n## Support\n\n\
                  A {~~slow~>fast~~}{>>@ai:test<<} change.\n\n\
                  {==Two==}{>>@ai:test: Why?<<}\n\n{==Three==}{>>@ai:test: Who?<<}";
    let (_dir, mut r) = fixture(source)?;
    let initial = render(&mut r, 80, 24);
    assert!(
        initial.contains("4 for you") && !initial.contains("s preview"),
        "{initial}"
    );
    keys(&mut r, ".cTomorrow.\n")?;
    assert!(render(&mut r, 80, 24).contains("3 for you · 1 for agent"));
    for key in ["j", "\x1b", "m", "m", "m"] {
        keys(&mut r, key)?;
        for (width, height) in [(22, 7), (40, 12), (80, 24), (104, 24), (132, 24)] {
            let screen = render(&mut r, width, height);
            let counts = match width {
                22 => "You 3 Agent 1",
                40 => "You 3 · Agent 1",
                _ => "3 for you · 1 for agent",
            };
            assert!(screen.contains(counts), "{screen}");
            assert!(
                screen.lines().last().unwrap().contains("s preview"),
                "{screen}"
            );
            let (x, y) = cell(&screen, "s preview");
            for col in x..x + 9 {
                assert_eq!(
                    r.pointer.at((col, y).into()),
                    Some(pointer::Target::Key(KeyCode::Char('s')))
                );
            }
        }
    }
    let screen = render(&mut r, 40, 12);
    tap(&mut r, &screen, "s preview")?;
    assert!(matches!(r.mode, Mode::Feedback { .. }));
    assert!(render(&mut r, 80, 24).contains("Tomorrow."));
    keys(&mut r, "\x1bu")?;
    assert_eq!(r.revision.snapshot().content, source);
    let restored = render(&mut r, 80, 24);
    assert!(restored.contains("4 for you") && !restored.contains("s preview"));
    Ok(())
}

#[test]
fn smallest_header_keeps_the_pending_count_whole() -> Result<()> {
    let source = "{==First==}{>>@ai:test: Why?<<}\n\n{==Second==}{>>Ready.<<}\n\n".repeat(12);
    let (_dir, mut r) = fixture(&source)?;
    let screen = render(&mut r, 22, 7);
    assert!(
        screen.contains("Agent 12") && screen.contains("s preview"),
        "{screen}"
    );
    assert!(render(&mut r, 80, 24).contains("12 for you · 12 for agent"));
    Ok(())
}

#[test]
fn comment_badge_and_keyboard_share_visibility_and_quiet_mode_preserves_it() -> Result<()> {
    let source = "{==First==}{>>One<<}\n\n{==Second==}{>>Two<<}";
    let (_dir, mut r) = fixture(source)?;
    let initial = render(&mut r, 46, 24);
    tap(&mut r, &initial, "2 Auto")?;
    let all = render(&mut r, 46, 24);
    assert!(
        all.contains("2 All") && all.contains("One") && all.contains("Two"),
        "{all}"
    );
    r.key(KeyCode::Char('z').into())?;
    let quiet = render(&mut r, 46, 24);
    assert!(!quiet.contains("One") && !quiet.contains('●'));
    r.key(KeyCode::Char('z').into())?;
    let wide = render(&mut r, 118, 24);
    assert!(wide.contains("ALL THREADS") && wide.contains("One") && wide.contains("Two"));
    tap(&mut r, &wide, "Hide")?;
    let hidden = render(&mut r, 46, 24);
    assert!(hidden.contains("2 Hidden") && !hidden.contains("One") && !hidden.contains("● First"));
    r.key(KeyCode::Char('m').into())?;
    assert_eq!(render(&mut r, 46, 24), initial);
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn the_reply_button_and_action_menu_each_address_the_tapped_thread() -> Result<()> {
    let source = "{==One==}{>>First<<} and {==two==}{>>Second<<}.";
    for width in [44, 110] {
        let (_dir, mut r) = fixture(source)?;
        let initial = render(&mut r, width, 25);
        tap(&mut r, &initial, "2 One")?;
        let open = render(&mut r, width, 25);
        assert!(open.contains("First") && open.contains("Second"), "{open}");
        tap(&mut r, &open, "Second")?;
        assert!(matches!(r.mode, Mode::Actions { note: Some(1), .. }));
        let actions = render(&mut r, width, 25);
        tap(&mut r, &actions, "Reply")?;
        assert!(matches!(r.mode, Mode::Compose { reply: Some(1), .. }));
        r.key(KeyCode::Esc.into())?;
        let open = render(&mut r, width, 25);
        tap(&mut r, &open, "Reply")?;
        assert!(matches!(r.mode, Mode::Compose { reply: Some(0), .. }));
        r.paste("First reply");
        render(&mut r, width, 25);
        assert!(!mouse(&mut r, Mouse::Down(Left), (4, 1))?);
        assert!(!mouse(&mut r, Mouse::Up(Left), (4, 1))?);
        assert_eq!(disk(&r)?, source);
        r.key(KeyCode::Enter.into())?;
        assert_eq!(r.revision.doc().items[0].thread[1].content, "First reply");
        assert_eq!(r.revision.doc().items[1].thread.len(), 1);
    }
    Ok(())
}

#[test]
fn a_tap_can_drift_one_cell_on_the_same_wrapped_paragraph() -> Result<()> {
    let (_dir, mut r) = fixture(&"Words on a long line. ".repeat(8))?;
    let (x, y) = cell(&render(&mut r, 38, 14), "Words");
    let target = r.pointer.at((x, y).into());
    assert!(matches!(target, Some(pointer::Target::Block(_))));
    // No intervening drag event. All releases still hit the same paragraph.
    for end in [(x + 2, y), (x, y + 2)] {
        assert_eq!(r.pointer.at(end.into()), target);
        mouse(&mut r, Mouse::Down(Left), (x, y))?;
        mouse(&mut r, Mouse::Up(Left), end)?;
        assert_eq!(r.mode, Mode::Read);
    }
    mouse(&mut r, Mouse::Down(Left), (x, y))?;
    mouse(&mut r, Mouse::Up(Left), (x, y + 1))?;
    assert!(matches!(r.mode, Mode::Actions { .. }));
    Ok(())
}

#[test]
fn dragging_scrolling_and_reflow_cancel_the_original_press() -> Result<()> {
    let source = format!(
        "Intro\n\n{{==Passage==}}{{>>Reply here<<}}\n\n{}",
        "More text\n\n".repeat(45)
    );
    let (_dir, mut r) = fixture(&source)?;
    let initial = render(&mut r, 42, 24);
    let at = cell(&initial, "Passage");
    mouse(&mut r, Mouse::Down(Left), at)?;
    assert!(mouse(&mut r, Mouse::Drag(Left), (at.0, at.1 - 1))?);
    assert_eq!(r.place.top, 1);
    mouse(&mut r, Mouse::Drag(Left), at)?;
    assert!(!mouse(&mut r, Mouse::Up(Left), at)?);
    assert_eq!(r.mode, Mode::Read);
    mouse(&mut r, Mouse::Down(Left), at)?;
    mouse(&mut r, Mouse::ScrollDown, at)?;
    assert!(!mouse(&mut r, Mouse::Up(Left), at)?);
    assert_eq!(r.place.top, 2);
    mouse(&mut r, Mouse::Down(Left), at)?;
    render(&mut r, 112, 24);
    assert!(!mouse(&mut r, Mouse::Up(Left), at)?);
    assert_eq!(r.mode, Mode::Read);
    Ok(())
}

#[test]
fn the_wheel_moves_line_focus_over_paragraph_gaps() -> Result<()> {
    let (_dir, mut r) = fixture("First.\n\nSecond.\n\nThird.\n\nFourth.")?;
    let start = phone(&mut r, &[KeyCode::Char('f')])?;
    let mark = cell(&start, "▎");
    assert_eq!(cell(&start, "First.").1, mark.1);
    mouse(&mut r, Mouse::ScrollDown, mark)?;
    let next = render(&mut r, 38, 11);
    assert_eq!(cell(&next, "▎"), mark);
    assert_eq!(cell(&next, "Third.").1, mark.1);
    mouse(&mut r, Mouse::ScrollUp, mark)?;
    assert_eq!(render(&mut r, 38, 11), start);
    Ok(())
}

#[test]
fn wheel_reaches_the_end_of_a_long_last_reply_in_either_layout() -> Result<()> {
    let source = format!(
        "{{==Text==}}{{>>{}LastWord<<}}",
        "Lots of words. ".repeat(70)
    );
    for w in [38, 104] {
        let (_dir, mut r) = fixture(&source)?;
        let initial = render(&mut r, w, 18);
        let place = r.place;
        tap(&mut r, &initial, "Text")?;
        let start = render(&mut r, w, 18);
        assert!(!start.contains("LastWord"));
        let at = cell(&start, "Lots");
        for _ in 0..45 {
            mouse(&mut r, Mouse::ScrollDown, at)?;
            frame(&mut r, w, 18);
        }
        let end = render(&mut r, w, 18);
        assert!(
            end.contains("LastWord") && end.contains("c Reply  ↵ Menu"),
            "{end}"
        );
        if w < 104 {
            assert!(r.place.inset > 0);
        } else {
            assert_eq!(r.place.top, place.top);
            assert!(end.contains("Text"));
        }
        r.key(KeyCode::Esc.into())?;
        assert_eq!(render(&mut r, w, 18), initial);
        assert_eq!(r.place, place);
        r.key(KeyCode::Char('m').into())?;
        render(&mut r, w, 18);
        if w < 104 {
            r.key(KeyCode::End.into())?;
            assert!(render(&mut r, w, 18).contains("LastWord"));
            r.key(KeyCode::Char('m').into())?;
            assert!(render(&mut r, w, 18).contains("Text"));
            assert_eq!(r.place.inset, 0);
        }
    }
    Ok(())
}

#[test]
fn all_threads_reflows_on_an_agent_reply_and_stale_clicks_cannot_apply_a_change() -> Result<()> {
    let start = "Before\n\n{==Target==}{>>Why?<<}\n\nA {~~slow~>fast~~}{>>@ai:test<<} change.";
    let (_dir, mut r) = fixture(start)?;
    let initial = render(&mut r, 46, 26);
    tap(&mut r, &initial, "Auto")?;
    assert!(render(&mut r, 46, 26).contains("Why?"));
    let updated = start.replace("Why?<<}", "Why?<<}{>>@ai:test: New reply.<<}");
    fs::write(r.revision.snapshot().path.as_path(), &updated)?;
    r.reload()?;
    let all = render(&mut r, 46, 26);
    assert!(all.contains("New reply.") && all.contains("2 All"), "{all}");
    tap(&mut r, &all, "+ fast")?;
    let actions = render(&mut r, 46, 26);
    let save = cell(&actions, "Accept");
    mouse(&mut r, Mouse::Down(Left), save)?;
    r.file_event(None);
    assert!(!mouse(&mut r, Mouse::Up(Left), save)?);
    r.disk = DiskState::Current;
    r.key(KeyCode::Esc.into())?;
    let note = render(&mut r, 46, 26);
    r.file_event(None);
    let action = cell(&note, "a Accept");
    mouse(&mut r, Mouse::Down(Left), action)?;
    assert!(!mouse(&mut r, Mouse::Up(Left), action)?);
    assert_eq!(r.mode, Mode::Note(1));
    assert_eq!(disk(&r)?, updated);
    Ok(())
}

#[test]
fn taps_reach_the_contents_figures_and_block_menu() -> Result<()> {
    let source = "# Guide\n\n## Start\n\n{==Intro==}{>>Message<<}\n\n## End\n\nPlain paragraph.\n\n~~~rust\nfn main() {}\n~~~";
    let (_dir, mut r) = fixture(source)?;
    let initial = render(&mut r, 110, 24);
    tap(&mut r, &initial, "Intro")?;
    let open = render(&mut r, 110, 24);
    tap(&mut r, &open, "START")?;
    assert_eq!(r.mode, Mode::Contents);
    let toc = render(&mut r, 110, 24);
    tap(&mut r, &toc, "    End")?;
    assert_eq!(r.page.blocks[r.place.point.block].text, "End");
    let visible = render(&mut r, 110, 24);
    tap(&mut r, &visible, "fn main")?;
    assert!(matches!(r.mode, Mode::Inspect { .. }));
    let big = render(&mut r, 46, 22);
    tap(&mut r, &big, "fn main")?;
    assert_eq!(r.mode, Mode::Read);
    let visible = render(&mut r, 46, 22);
    tap(&mut r, &visible, "Plain paragraph")?;
    let menu = render(&mut r, 46, 22);
    tap(&mut r, &menu, "Leave a comment")?;
    assert!(matches!(r.mode, Mode::Compose { reply: None, .. }));
    assert_eq!(r.page.blocks[r.place.point.block].text, "Plain paragraph.");
    Ok(())
}

#[test]
fn the_resize_prompt_ignores_wheel_input() -> Result<()> {
    let (_dir, mut r) = fixture(&format!("Opening.\n\n{}", "More.\n\n".repeat(20)))?;
    let before = render(&mut r, 40, 12);
    frame(&mut r, 40, 6);
    mouse(&mut r, Mouse::ScrollDown, (3, 3))?;
    assert_eq!(render(&mut r, 40, 12), before);
    Ok(())
}

#[test]
fn resize_prompt_freezes_drafts_and_both_save_shortcuts() -> Result<()> {
    use KeyCode::*;
    for (w, h) in [(21, 7), (40, 6), (0, 0)] {
        for menu in [false, true] {
            let source = "Start here.";
            let (_dir, mut r) = fixture(source)?;
            render(&mut r, 40, 12);
            keys(&mut r, if menu { "\n\n" } else { "e" })?;
            assert_eq!(r.mode, Mode::Edit);
            r.paste("雪 ");
            r.key(Left.into())?;
            let caret = r.input.cursor;
            render(&mut r, w, h);
            r.paste("hidden");
            for k in [Char('!'), Right, Backspace, Enter] {
                assert!(!r.key(k.into())?);
            }
            save(&mut r)?;
            assert_eq!(disk(&r)?, source);
            assert_eq!(r.mode, Mode::Edit);
            assert_eq!(r.input.text, "雪 Start here.");
            assert_eq!(r.input.cursor, caret);

            render(&mut r, 22, 7);
            r.key(Char('!').into())?;
            if menu {
                r.key(Enter.into())?;
            } else {
                save(&mut r)?;
            }
            assert_eq!(disk(&r)?, "雪! Start here.");
        }
    }
    Ok(())
}

#[test]
fn resize_prompt_allows_edit_cancellation_and_ignores_paste_in_other_fields() -> Result<()> {
    let (_dir, mut r) = fixture("Keep this.")?;
    render(&mut r, 40, 12);
    keys(&mut r, "eNew ")?;
    render(&mut r, 40, 6);
    assert!(!r.key(KeyCode::Esc.into())?);
    assert!(render(&mut r, 40, 12).contains("u restore draft"));
    keys(&mut r, "u")?;
    assert_eq!(r.input.text, "New Keep this.");
    keys(&mut r, "\x1b")?;
    for field in ["/", "c"] {
        keys(&mut r, field)?;
        r.paste("keep");
        render(&mut r, 21, 7);
        r.paste("hidden");
        render(&mut r, 40, 12);
        assert_eq!(r.input.text, "keep");
        keys(&mut r, "\x1b")?;
    }
    assert_eq!(disk(&r)?, "Keep this.");
    Ok(())
}

#[test]
fn small_panes_show_only_complete_resize_prompts() -> Result<()> {
    let (_dir, mut r) = fixture("Draft.")?;
    for (width, height, expected) in [
        (0, 6, ""),
        (21, 0, ""),
        (6, 6, "Resize"),
        (12, 7, "Enlarge pane"),
        (21, 6, "Enlarge pane"),
        (21, 7, "Enlarge pane"),
        (22, 6, "Enlarge pane · ^C quit"),
    ] {
        assert_eq!(
            render(&mut r, width, height).trim(),
            expected,
            "{width}×{height}"
        );
    }

    assert!(render(&mut r, 22, 7).contains("Draft."));
    keys(&mut r, "e!")?;
    assert_eq!(render(&mut r, 21, 6).trim(), "Enlarge pane to edit");
    assert_eq!(render(&mut r, 19, 6).trim(), "Enlarge pane");
    assert!(render(&mut r, 22, 7).contains('!'));
    assert_eq!(r.mode, Mode::Edit);
    Ok(())
}

#[test]
fn resizing_preserves_the_selected_thread_and_handles_small_screens() -> Result<()> {
    let source =
        "# Survey\n\n## A\n\n{==One==}{>>A little context<<}\n\n## B\n\n{==Two==}{>>Second<<}";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 46, 24);
    r.key(KeyCode::Char('m').into())?;
    render(&mut r, 46, 24);
    r.key(KeyCode::Char(',').into())?;
    assert_eq!(r.mode, Mode::Note(1));
    for w in [21, 22, 27, 38, 46, 103, 104, 118] {
        for h in [6, 7, 10, 14, 15, 19, 20, 24] {
            let screen = render(&mut r, w, h);
            assert_eq!(r.mode, Mode::Note(1));
            assert_eq!(r.page.notes[1], r.place.point.block);
            if w >= 22 && h >= 15 {
                assert!(screen.contains("Second"), "{w} x {h}\n{screen}");
            }
        }
    }
    Ok(())
}

#[test]
fn progress_scales_with_section_length_and_survives_both_focus_modes() -> Result<()> {
    let source = format!(
        "# Journal\n\n## Short\n\nOne.\n\n## Long\n\n{}\n## End\n\nDone.",
        "Reading.\n\n".repeat(60)
    );
    let (_dir, mut r) = fixture(&source)?;
    for width in [38, 104, 132, 150] {
        let regular = render(&mut r, width, 28);
        assert!(!regular.contains("CONTENTS"));
        let bar = regular.lines().nth(2).unwrap();
        let segments = bar.split_whitespace().map(str::width).collect::<Vec<_>>();
        assert_eq!(segments.len(), 3);
        assert!(segments[1] > segments[0] && segments[1] > segments[2]);
        r.key(KeyCode::Char('f').into())?;
        assert!(
            render(&mut r, width, 28)
                .lines()
                .nth(2)
                .unwrap()
                .contains('━')
        );
        r.key(KeyCode::Char('z').into())?;
        let quiet = render(&mut r, width, 28);
        assert!(
            !quiet.contains("CONTENTS") && !quiet.contains("/  03") && !quiet.contains("Next ›")
        );
        assert!(quiet.lines().next().unwrap().contains('━'));
        let (left, _) = cell(&quiet, "━");
        let last = left + r.page.width as u16 - 1;
        mouse(&mut r, Mouse::Down(Left), (last, 0))?;
        mouse(&mut r, Mouse::Up(Left), (last, 0))?;
        let end = frame(&mut r, width, 28);
        assert_eq!(end[(last, 0)].fg, r.palette.heading);
        assert_eq!(end[(left, 0)].symbol(), "◆");
        assert_eq!(end[(left, 0)].fg, r.palette.comment);
        assert_eq!(end[(left + 1, 0)].fg, r.palette.rule);
        assert_eq!(r.page.blocks[r.place.point.block].text, "End");
        let marked = render(&mut r, width, 28);
        tap(&mut r, &marked, "◆")?;
        assert_eq!(render(&mut r, width, 28), quiet);
        for c in ['z', 'f', 'g'] {
            r.key(KeyCode::Char(c).into())?;
        }
    }
    // Even when the visible fraction is less than one cell, show the current page.
    let (_dir, mut r) = fixture(&"No headings here.\n\n".repeat(200))?;
    render(&mut r, 35, 10);
    for c in ['f', 'z'] {
        r.key(KeyCode::Char(c).into())?;
        assert!(render(&mut r, 35, 10).lines().next().unwrap().contains('━'));
    }
    Ok(())
}

#[test]
fn a_section_detour_returns_to_the_exact_passage_once() -> Result<()> {
    let (_dir, mut r) = fixture(JOURNAL)?;
    for (w, h) in [(46, 18), (80, 24), (136, 30)] {
        frame(&mut r, w, h);
        r.focus = true;
        for c in "4jjjj".chars() {
            r.key(KeyCode::Char(c).into())?;
            frame(&mut r, w, h);
        }
        let claim = r.place;
        assert!(r.page.blocks[claim.point.block].text.contains("80 birds"));
        // The trip to the claim may itself have left an older mark.
        r.key(KeyCode::Char('1').into())?;
        let first = render(&mut r, w, h);
        assert_eq!(first.matches('◆').count(), 1);
        assert_eq!(r.return_place, Some(claim));
        for c in "1jjjj".chars() {
            r.key(KeyCode::Char(c).into())?;
            frame(&mut r, w, h);
        }
        let counts = render(&mut r, w, h);
        assert!(counts.contains("Egrets"), "{counts}");
        r.key(KeyCode::Char('v').into())?;
        frame(&mut r, w, h);
        r.key(KeyCode::Esc.into())?;
        assert_eq!(render(&mut r, w, h), counts);
        if w == 46 {
            tap(&mut r, &counts, "◆")?;
        } else {
            r.key(KeyCode::Backspace.into())?;
        }
        let returned = render(&mut r, w, h);
        assert!(
            returned.contains("80 birds") && !returned.contains('◆'),
            "{returned}"
        );
        assert_eq!(r.place, claim);
        r.key(KeyCode::Backspace.into())?;
        assert_eq!(r.place, claim);
    }
    Ok(())
}

#[test]
fn jumping_to_the_selected_heading_replaces_the_return_mark_when_the_page_moves() -> Result<()> {
    let (_dir, mut r) = fixture("# Guide\n\n## Shore\n\nIntro\n\n## Inland\n\nA pond")?;
    render(&mut r, 54, 16);
    keys(&mut r, "oG\n")?;
    let origin = r.place;
    assert_eq!(r.page.blocks[origin.point.block].text, "Inland");
    // Contents selects the heading in place. Its number aligns it at the top.
    keys(&mut r, "2")?;
    assert_eq!(r.place.point, origin.point);
    assert_ne!(r.place.top, origin.top);
    r.key(KeyCode::Backspace.into())?;
    frame(&mut r, 54, 16);
    assert_eq!(r.place, origin);
    Ok(())
}

#[test]
fn heading_jumps_replace_the_mark_and_it_tracks_text_across_reload_and_reflow() -> Result<()> {
    let source = "# Book\n\n## North\n\nStarting point.\n\n## South\n\nCheck here.\n\n## East\n\nFinish here.";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 54, 16);
    keys(&mut r, "Ojj]j")?;
    let south = r.place;
    keys(&mut r, "oj\n")?;
    assert_eq!(r.return_place, Some(south));
    assert!(r.place.marked);
    assert_eq!(r.place.top, south.top);
    keys(&mut r, "/here")?;
    r.key(KeyCode::Backspace.into())?;
    assert_eq!(r.input.text, "her");
    keys(&mut r, "\x1b")?;
    assert_eq!(r.return_place, Some(south));
    fs::write(
        r.revision.snapshot().path.as_path(),
        format!("New text.\n\n{source}"),
    )?;
    r.reload()?;
    let wide = render(&mut r, 140, 32);
    tap(&mut r, &wide, "◆")?;
    assert_eq!(r.page.blocks[r.place.point.block].text, "Check here.");
    let wide = render(&mut r, 140, 32);
    let place = r.place;
    tap(&mut r, &wide, "03  East")?;
    frame(&mut r, 140, 32);
    assert_eq!(r.return_place, Some(place));
    r.key(KeyCode::Backspace.into())?;
    assert_eq!(render(&mut r, 140, 32), wide);
    Ok(())
}

#[test]
fn side_notes_move_inline_and_choose_the_exact_markdown_reference() -> Result<()> {
    let source = "# Book\n\n## Sill\n\nA sill.[^a] And a rail.[^b]\n\n## Bank\n\nEnd.\n\n[^a]: A low ridge.\n\n[^b]: A marsh bird.";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 136, 28);
    keys(&mut r, "O\x1b")?;
    let phone = render(&mut r, 46, 25);
    let start = r.place;
    tap(&mut r, &phone, "[b]")?;
    let open = render(&mut r, 46, 25);
    assert!(
        open.contains("[b]  Footnote") && cell(&open, "marsh bird").1 < cell(&open, "Bank").1,
        "{open}"
    );
    let wide = render(&mut r, 136, 28);
    assert!(
        wide.contains("CONTENTS") && cell(&wide, "Footnote").0 >= 100,
        "{wide}"
    );
    tap(&mut r, &wide, "×")?;
    let wide = render(&mut r, 136, 28);
    assert!(
        wide.contains("[b]   FOOTNOTE") && wide.contains("[a]   FOOTNOTE"),
        "{wide}"
    );
    let single = render(&mut r, 104, 36);
    assert!(
        single.contains("CONTENTS") && single.contains("FOOTNOTE"),
        "{single}"
    );
    r.key(KeyCode::Char('n').into())?;
    let first = render(&mut r, 46, 25);
    assert!(first.contains("[a]  Footnote"), "{first}");
    r.key(KeyCode::Esc.into())?;
    assert_eq!(render(&mut r, 46, 25), phone);
    assert_eq!(r.place, start);
    keys(&mut r, "/sill\nn")?;
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn references_do_not_steal_review_targets_or_interpret_literal_markers() -> Result<()> {
    let source = "# Walk\n\n## Start\n\n{==Count==}{>>Check the tally<<} here.[^7]\n\n## Finish\n\n`[7]` and [7].\n\n[^7]: By the stone.";
    let (_dir, mut r) = fixture(source)?;
    render(&mut r, 142, 30);
    r.key(KeyCode::Char('O').into())?;
    let wide = render(&mut r, 142, 30);
    tap(&mut r, &wide, "Count here")?;
    let review = render(&mut r, 142, 30);
    assert!(
        review.contains("CONTENTS")
            && review.contains("DISCUSSION")
            && !review.contains("FOOTNOTE"),
        "{review}"
    );
    assert_eq!(r.mode, Mode::Note(0));
    tap(&mut r, &review, "[7]")?;
    let foot = render(&mut r, 46, 25);
    assert!(foot.contains("[7]  Footnote"), "{foot}");
    tap(&mut r, &foot, "×")?;
    let closed = render(&mut r, 46, 25);
    tap(&mut r, &closed, "[7] and")?;
    assert!(matches!(r.mode, Mode::Actions { note: None, .. }));
    assert_eq!(r.revision.snapshot().content, source);
    Ok(())
}

#[test]
fn count_bars_keep_values_align_unicode_and_leave_other_tables_alone() -> Result<()> {
    let doc = "| Species | Count |\n|---|---:|\n| 雪 | 009 |\n| Red fox | 002 |\n| Owl | 000 |";
    let (_dir, mut r) = fixture(doc)?;
    let screen = render(&mut r, 46, 24);
    assert!(screen.contains("━"), "{screen}");
    // A Buffer includes a continuation cell after a double-width grapheme.
    // Check the actual columns instead of measuring that extra cell as text.
    let table = frame(&mut r, 46, 24);
    let column = |value: &str| {
        table
            .content
            .iter()
            .position(|c| c.symbol() == value)
            .unwrap()
            % 46
    };
    assert_eq!(column("9"), column("2"));
    assert!(
        !screen
            .lines()
            .find(|s| s.contains("Owl"))
            .unwrap()
            .contains('━')
    );
    r.key(KeyCode::Char('d').into())?;
    assert!(!render(&mut r, 46, 24).contains("━"));
    keys(&mut r, "d/009\n")?;
    assert_eq!(r.search.matches.len(), 1);
    assert!(render(&mut r, 46, 24).contains("009"));
    for text in [
        doc.replace("Count", "ID"),
        doc.replace("009", "-9"),
        doc.replace("009", "9kg"),
        doc.replace("009", "9.1"),
    ] {
        let (_dir, mut r) = fixture(&text)?;
        assert!(!render(&mut r, 46, 24).contains("━"));
    }
    assert_eq!(r.revision.snapshot().content, doc);
    Ok(())
}

// Fixed row counts for the pagination tests, independent of how the tour is edited.
const JOURNAL: &str = include_str!("../../tests/fixtures/marsh-journal.md");

#[test]
fn a_short_quote_fills_the_page_and_continues_on_the_next() -> Result<()> {
    let (_dir, mut r) = fixture(
        "First.\n\nSecond.\n\nThird.\n\n> Opening line.  \n> Middle line.  \n> Closing line.\n\nLast.",
    )?;
    let first = render(&mut r, 46, 10);
    assert!(
        first.contains("“ Opening line.")
            && first.contains("Middle line.")
            && !first.contains("Closing line."),
        "{first}"
    );
    r.key(KeyCode::PageDown.into())?;
    let next = render(&mut r, 46, 10);
    assert!(
        !next.contains("Middle line.") && next.contains("Closing line."),
        "{next}"
    );
    Ok(())
}

#[test]
fn paging_back_after_a_resize_does_not_skip_passages() -> Result<()> {
    let source = (1..=40)
        .map(|i| format!("Row {i}.\n\n"))
        .collect::<String>();
    let (_dir, mut r) = fixture(&source)?;
    frame(&mut r, 46, 28);
    r.key(KeyCode::PageDown.into())?;
    frame(&mut r, 46, 28);
    let previous = r.place.point.block - 1;
    frame(&mut r, 46, 10);
    r.key(KeyCode::PageUp.into())?;
    let screen = render(&mut r, 46, 10);
    let passage = &r.page.blocks[previous].text;
    assert!(screen.contains(passage), "{passage}\n{screen}");
    Ok(())
}

#[test]
fn page_turns_keep_heading_openings_and_repeat_table_and_code_labels() -> Result<()> {
    let (_dir, mut r) = fixture(JOURNAL)?;
    let first = render(&mut r, 46, 21);
    assert!(
        first.contains("Species") && first.contains("Sandpipers") && !first.contains("Egrets"),
        "{first}"
    );
    tap(&mut r, &first, "Next ›")?;
    let table = render(&mut r, 46, 21);
    assert!(
        table.contains("Species") && table.contains("Egrets") && !table.contains("Sandpipers"),
        "{table}"
    );
    tap(&mut r, &table, "‹ Back")?;
    assert_eq!(render(&mut r, 46, 21), first);
    let first = render(&mut r, 46, 28);
    assert!(!first.contains("Along the boardwalk"), "{first}");
    r.key(KeyCode::PageDown.into())?;
    let headed = render(&mut r, 46, 28);
    assert!(
        headed.contains("Along the boardwalk") && headed.contains("far railing"),
        "{headed}"
    );
    for _ in 0..2 {
        r.key(KeyCode::Char(']').into())?;
    }
    let tide = render(&mut r, 46, 25);
    assert!(tide.contains("Time") && tide.contains("06:00"), "{tide}");
    r.key(KeyCode::Char(' ').into())?;
    let later = render(&mut r, 46, 25);
    assert!(
        later.contains("Depth (cm)") && later.contains("10:30") && !later.contains("06:00"),
        "{later}"
    );
    r.key(KeyCode::Char('b').into())?;
    assert_eq!(render(&mut r, 46, 25), tide);
    r.key(KeyCode::Char(']').into())?;
    let code = render(&mut r, 46, 31);
    assert!(
        code.contains("8 lines") && code.contains("Python"),
        "{code}"
    );
    let opening = render(&mut r, 46, 12);
    assert!(
        opening.contains("Python")
            && opening.contains("def tally")
            && !opening.contains("for bird"),
        "{opening}"
    );
    r.key(KeyCode::PageDown.into())?;
    let mid_code = render(&mut r, 46, 12);
    assert!(
        mid_code.contains("Python")
            && mid_code.contains("for bird")
            && !mid_code.contains("def tally"),
        "{mid_code}"
    );
    Ok(())
}

#[test]
fn line_focus_pins_every_wrap_skips_gaps_and_reverses_at_both_edges() -> Result<()> {
    let source = format!(
        "# Start\n\n{}\n\nEnd.",
        (1..=115)
            .map(|i| format!("Look for **{i} birds** among the reeds and the water."))
            .collect::<Vec<_>>()
            .join(" ")
    );
    for (w, h) in [(22, 7), (38, 11), (80, 24), (132, 35)] {
        let (_dir, mut r) = fixture(&source)?;
        frame(&mut r, w, h);
        r.key(KeyCode::Char('f').into())?;
        let first = render(&mut r, w, h);
        let mark = cell(&first, "▎");
        assert_eq!(cell(&first, "Start").1, mark.1);
        assert_eq!(mark.1, 1 + ((r.height - 1) as f32 * 0.4).round() as u16);
        let stops: Vec<_> = r
            .page
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| row.as_ref().map(|_| i))
            .collect();
        r.key(KeyCode::Up.into())?;
        assert_eq!(render(&mut r, w, h), first);
        r.key(KeyCode::Char('f').into())?;
        let released = render(&mut r, w, h);
        assert_eq!(cell(&released, "Start").1, mark.1);
        assert!(!released.contains('▎'));
        r.key(KeyCode::Char('f').into())?;
        assert_eq!(render(&mut r, w, h), first);
        r.key(KeyCode::PageDown.into())?;
        let second = render(&mut r, w, h);
        assert_ne!(second, first);
        r.key(KeyCode::PageDown.into())?;
        assert_ne!(render(&mut r, w, h), second);
        r.key(KeyCode::PageUp.into())?;
        assert_eq!(render(&mut r, w, h), second);
        r.key(KeyCode::PageUp.into())?;
        assert_eq!(render(&mut r, w, h), first);
        let mut screens = vec![];
        for i in stops {
            let screen = render(&mut r, w, h);
            assert_eq!(r.page.row(r.place.point), i);
            assert_eq!(screen.matches('▎').count(), 1, "{screen}");
            assert_eq!(cell(&screen, "▎"), mark, "{screen}");
            screens.push(screen);
            r.key(KeyCode::Down.into())?;
        }
        let end = render(&mut r, w, h);
        assert_eq!(cell(&end, "End.").1, mark.1);
        for screen in screens.into_iter().rev() {
            assert_eq!(render(&mut r, w, h), screen);
            r.key(KeyCode::Up.into())?;
        }
        assert_eq!(render(&mut r, w, h), first);
    }
    Ok(())
}

const WIDGETS: &str = "Before.\n\n\
        | Building | Start with | Layout defaults |\n\
        | --- | --- | --- |\n\
        | Settings | Scaffold | Use generous padding around the edges of each row. |\n\
        | Search | Field | Keep the field visible. |\n\n\
        After.";

#[test]
fn a_heading_stays_with_the_first_two_lines_of_a_stacked_table() -> Result<()> {
    let source = WIDGETS.replace(
        "Before.",
        "One.\n\nTwo.\n\nSurfaces and depth.\n\n## Shared widgets",
    );
    let (_dir, mut r) = fixture(&source)?;
    frame(&mut r, 54, 17);
    keys(&mut r, "jj")?;
    let first = render(&mut r, 54, 17);
    assert!(
        first.contains("▎Surfaces and depth.")
            && first.contains("Shared widgets")
            && first.contains("Building  Search"),
        "{first}"
    );
    r.key(KeyCode::PageDown.into())?;
    let next = render(&mut r, 54, 17);
    assert!(
        next.contains("Start with  Field") && !next.contains("Building  Search"),
        "{next}"
    );
    r.key(KeyCode::PageUp.into())?;
    let two = render(&mut r, 54, 13);
    assert!(
        two.contains("Shared widgets") && two.contains("Start with  Scaffold"),
        "{two}"
    );
    let one = render(&mut r, 54, 12);
    assert!(!one.contains("Shared widgets"), "{one}");
    r.key(KeyCode::PageDown.into())?;
    let headed = render(&mut r, 54, 12);
    assert!(
        headed.contains("Shared widgets") && headed.contains("Start with  Scaffold"),
        "{headed}"
    );
    r.key(KeyCode::PageUp.into())?;
    for _ in 0..3 {
        frame(&mut r, 54, 12);
        r.key(KeyCode::Right.into())?;
    }
    let selected = render(&mut r, 54, 12);
    assert!(
        selected.contains("▎Shared widgets") && selected.contains("Start with  Scaffold"),
        "{selected}"
    );
    Ok(())
}

#[test]
fn line_focus_visits_stacked_table_fields_and_wraps_in_both_directions() -> Result<()> {
    let lines = [
        "Before.",
        "Building  Settings",
        "Start with  Scaffold",
        "Layout defaults  Use generous",
        "edges of each row.",
        "Building  Search",
        "Start with  Field",
        "Layout defaults  Keep",
        "After.",
    ];
    for (next, back) in [
        (KeyCode::Down, KeyCode::Up),
        (KeyCode::Char('j'), KeyCode::Char('k')),
    ] {
        let (_dir, mut r) = fixture(WIDGETS)?;
        frame(&mut r, 54, 32);
        r.key(KeyCode::Char('f').into())?;
        let mut screens = vec![];
        for label in lines {
            let screen = render(&mut r, 54, 32);
            assert_eq!(
                cell(&screen, label).1,
                cell(&screen, "▎").1,
                "{next:?}\n{screen}"
            );
            screens.push(screen);
            r.key(next.into())?;
        }
        for screen in screens.into_iter().rev() {
            assert_eq!(render(&mut r, 54, 32), screen);
            r.key(back.into())?;
        }
    }
    Ok(())
}

#[test]
fn stacked_table_focus_continues_across_a_gap_and_reverses_after_a_tap() -> Result<()> {
    let (_dir, mut r) = fixture(WIDGETS)?;
    frame(&mut r, 54, 16);
    keys(&mut r, "jf")?;
    let first = render(&mut r, 54, 9);
    tap(&mut r, &first, "↓")?;
    let next = render(&mut r, 54, 9);
    assert_eq!(
        cell(&next, "Building  Search").1,
        cell(&next, "▎").1,
        "{first}\n{next}"
    );
    r.key(KeyCode::Left.into())?;
    assert_eq!(render(&mut r, 54, 9), first);

    let all = render(&mut r, 54, 32);
    tap(&mut r, &all, "After.")?;
    for label in [
        "Keep the field",
        "Start with  Field",
        "Building  Search",
        "edges of each row.",
    ] {
        r.key(KeyCode::Char('k').into())?;
        let screen = render(&mut r, 54, 32);
        assert_eq!(cell(&screen, label).1, cell(&screen, "▎").1, "{screen}");
    }
    Ok(())
}

#[test]
fn line_focus_lights_the_paragraph_and_tracks_a_tap_across_reflow_and_comments() -> Result<()> {
    let source =
        "The first line.  \nA second line.  \nA third line.  \nAnd a fourth line.\n\nAfter.";
    let (_dir, mut r) = fixture(source)?;
    frame(&mut r, 54, 16);
    keys(&mut r, "f")?;
    let screen = render(&mut r, 54, 16);
    let (x, y) = cell(&screen, "The first");
    for theme in [Theme::Dark, Theme::Light] {
        r.palette = Palette::new(theme);
        let buf = frame(&mut r, 54, 16);
        let p = &r.palette;
        for n in 0..4 {
            let fill = if n == 0 { p.selected } else { p.surface };
            assert_eq!((buf[(x, y + n)].fg, buf[(x, y + n)].bg), (p.text, fill));
        }
        assert_eq!(buf[(x, y + 5)].symbol(), "A");
        assert_eq!(buf[(x, y + 5)].fg, p.faded(p.text));
    }
    use ratatui_core::style::Modifier;
    // Without color, the terminal's own dim attribute marks the context.
    r.depth = Depth::None;
    let plain = frame(&mut r, 54, 16);
    let dim = |n| plain[(x, y + n)].modifier.contains(Modifier::DIM);
    assert!(!dim(0) && !dim(3) && dim(5));
    r.depth = Depth::True;
    tap(&mut r, &screen, "third")?;
    let selected = r.place.point;
    assert_eq!(cell(&render(&mut r, 54, 16), "third").1, y);
    let narrow = render(&mut r, 30, 11);
    assert_eq!(cell(&narrow, "third").1, cell(&narrow, "▎").1);
    assert_eq!(r.place.point, selected);
    keys(&mut r, "cCheck this.\n")?;
    assert_eq!(r.place.point, selected);
    assert_eq!(cell(&render(&mut r, 54, 16), "third").1, y);
    Ok(())
}

#[test]
fn line_focus_keeps_the_thread_of_the_passage_lit_in_either_layout() -> Result<()> {
    let source = "{==One==}{>>Near.<<} here.\n\n{==Two==}{>>Far.<<} there.";
    for width in [54, 110] {
        let (_dir, mut r) = fixture(source)?;
        r.comments.visibility = comments::Visibility::All;
        frame(&mut r, width, 24);
        for (key, near) in [('f', true), ('j', false)] {
            r.key(KeyCode::Char(key).into())?;
            let screen = render(&mut r, width, 24);
            let buf = frame(&mut r, width, 24);
            let p = &r.palette;
            for (label, lit) in [("Near.", near), ("Far.", !near)] {
                let ink = if lit { p.text } else { p.faded(p.text) };
                assert_eq!(buf[cell(&screen, label)].fg, ink, "{label}\n{screen}");
            }
        }
    }
    Ok(())
}

#[test]
fn focus_visits_every_text_row_and_retraces_each_screen() -> Result<()> {
    let source = format!(
        "{}\n\n{}\n\n{}",
        "A long opening with **emphasis** and 漢字. ".repeat(35),
        JOURNAL.replace("painted staff", "{==painted staff==}{>>Check the scale.<<}"),
        "The last paragraph continues. ".repeat(48)
    );
    for (w, h) in [(22, 7), (38, 11), (46, 18), (80, 24), (132, 35)] {
        let (_dir, mut r) = fixture(&source)?;
        r.comments.visibility = comments::Visibility::All;
        frame(&mut r, w, h);
        r.key(KeyCode::Char('f').into())?;
        let mut screens = vec![];
        let mut next = 0;
        loop {
            let screen = render(&mut r, w, h);
            let block = r.place.point.block;
            // Rows above the mark are context from the preceding step.
            let start = r.page.row(r.place.point);
            let stop = r.page.end(block);
            assert_eq!(start, next, "{w}x{h}\n{screen}");
            while next < stop && r.comments.position(next) < r.pages.end {
                next += 1;
            }
            assert!(next > start, "{w}x{h}\n{screen}");
            assert_eq!(
                screen
                    .lines()
                    .any(|line| line.trim_start().starts_with('↓')),
                next < stop,
                "{w}x{h}\n{screen}"
            );
            // In a stacked table j reads each line, skipping the gap between records.
            if r.page.stacked_table(block) {
                next = (start + 1..stop)
                    .find(|&i| {
                        r.page.rows[i]
                            .as_ref()
                            .is_some_and(|row| !row.range.is_empty())
                    })
                    .unwrap_or(stop);
            }
            if next == stop {
                if block + 1 == r.page.blocks.len() {
                    r.key(KeyCode::Right.into())?;
                    assert_eq!(render(&mut r, w, h), screen);
                    break;
                }
                next = r.page.starts[block + 1];
            }
            screens.push(screen);
            r.key(KeyCode::Char('j').into())?;
        }
        for previous in screens.into_iter().rev() {
            r.key(KeyCode::Left.into())?;
            assert_eq!(render(&mut r, w, h), previous, "{w}x{h}");
        }
    }
    Ok(())
}

#[test]
fn focus_continues_the_tide_table_while_normal_navigation_skips_it() -> Result<()> {
    let (_dir, mut r) = fixture(JOURNAL)?;
    frame(&mut r, 46, 18);
    for c in "3jj".chars() {
        r.key(KeyCode::Char(c).into())?;
        frame(&mut r, 46, 18);
    }
    let table = r.place.point.block;
    assert!(!render(&mut r, 46, 18).contains('↓'));
    r.key(KeyCode::Right.into())?;
    assert_eq!(r.place.point.block, table + 1);
    r.key(KeyCode::Left.into())?;
    r.key(KeyCode::Char('f').into())?;
    let first = render(&mut r, 46, 18);
    let start = r.place;
    assert!(
        first.contains("07:30") && !first.contains("07:45"),
        "{first}"
    );
    r.key(KeyCode::Down.into())?;
    let line = render(&mut r, 46, 18);
    assert_eq!(cell(&line, "06:00").1, cell(&line, "▎").1);
    r.key(KeyCode::Up.into())?;
    assert_eq!(render(&mut r, 46, 18), first);
    tap(&mut r, &first, "↓")?;
    let rest = render(&mut r, 46, 18);
    assert!(
        rest.contains("Depth (cm)") && rest.contains("07:45") && rest.contains("09:45"),
        "{rest}"
    );
    assert_eq!(r.place.point.block, table);
    r.key(KeyCode::Char('k').into())?;
    assert_eq!(render(&mut r, 46, 18), first);
    r.key(KeyCode::Right.into())?;
    assert_eq!(render(&mut r, 46, 18), rest);
    r.key(KeyCode::Char('j').into())?;
    let last = render(&mut r, 46, 18);
    assert!(
        last.contains("Depth (cm)") && last.contains("10:00") && last.contains("11:30"),
        "{last}"
    );
    r.key(KeyCode::Char('k').into())?;
    assert_eq!(render(&mut r, 46, 18), rest);
    let continuation = r.place;
    r.key(KeyCode::Char('1').into())?;
    frame(&mut r, 46, 18);
    r.key(KeyCode::Backspace.into())?;
    frame(&mut r, 46, 18);
    assert_eq!(r.place, continuation);
    r.key(KeyCode::Left.into())?;
    frame(&mut r, 46, 18);
    assert_eq!(r.place, start);
    Ok(())
}

#[test]
fn forward_and_back_visit_every_row_with_inserted_threads_and_repeated_headers() -> Result<()> {
    let source = JOURNAL
        .replace(
            "The far railing",
            "{==The far railing==}{>>An observation.<<}",
        )
        .replace("painted staff", "{==painted staff==}{>>Check the scale.<<}");
    let (_dir, mut r) = fixture(&source)?;
    for (w, h) in [
        (22, 7),
        (38, 17),
        (46, 31),
        (103, 19),
        (104, 20),
        (132, 35),
        (170, 48),
    ] {
        for mode in [comments::Visibility::Auto, comments::Visibility::All] {
            r.comments.visibility = mode;
            r.place = Place::default();
            frame(&mut r, w, h);
            let mut turns = 0;
            let total = r.comments.position(r.page.rows.len());
            while r.pages.end < total {
                let edge = r.pages.end;
                let from = r.comments.top(&r.place);
                r.key(KeyCode::PageDown.into())?;
                frame(&mut r, w, h);
                let to = r.comments.top(&r.place);
                assert!(
                    to > from && to >= edge && to <= edge + 1,
                    "{w}x{h} {mode:?}: top {from}, end {edge}, next {to}"
                );
                if to > edge {
                    assert!(r.page.rows[r.comments.document_row(edge)].is_none());
                }
                turns += 1;
            }
            let last = r.place;
            r.key(KeyCode::Char(' ').into())?;
            frame(&mut r, w, h);
            assert_eq!(r.place, last, "Space on the last page at {w}x{h} {mode:?}");
            for _ in 0..turns {
                r.key(KeyCode::PageUp.into())?;
                frame(&mut r, w, h);
            }
            assert_eq!(r.comments.top(&r.place), 0, "{w}x{h} {mode:?}");
        }
    }
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[test]
fn long_footnotes_scroll_without_changing_the_reading_position_or_creating_feedback() -> Result<()>
{
    let doc = format!(
        "Look here.[^one]\n\nAfter.\n\n[^one]: {}TailMarker",
        "Marsh notes. ".repeat(90)
    );
    for w in [38, 112] {
        let (_dir, mut r) = fixture(&doc)?;
        let start = render(&mut r, w, 19);
        tap(&mut r, &start, "Look here")?;
        let s = render(&mut r, w, 19);
        assert!(s.contains("Footnote") && !s.contains("TailMarker"), "{s}");
        let at = cell(&s, "Marsh notes");
        for _ in 0..40 {
            mouse(&mut r, Mouse::ScrollDown, at)?;
        }
        let end = render(&mut r, w, 19);
        assert!(end.contains("TailMarker"), "{end}");
        r.key(KeyCode::Esc.into())?;
        assert_eq!(render(&mut r, w, 19), start);
        assert!(r.revision.doc().items.is_empty());
        assert_eq!(r.revision.snapshot().content, doc);
    }
    Ok(())
}

#[test]
fn running_heading_uses_the_space_taken_by_a_partial_directory() -> Result<()> {
    let (_dir, mut r) = named_fixture(
        "journal.md",
        "# Plan\n\n## First light\n\nStart.\n\n## Reeds\n\nEnd.",
    )?;
    for width in [39, 41, 42, 80] {
        let page = render(&mut r, width, 24);
        let header = page.lines().nth(1).unwrap();
        assert!(
            header.contains("journal.md") && header.contains("FIRST LIGHT"),
            "{header}"
        );
        tap(&mut r, &page, "FIRST LIGHT")?;
        assert_eq!(r.mode, Mode::Contents);
        keys(&mut r, "\x1b")?;
    }
    Ok(())
}

#[test]
fn path_label_distinguishes_plans_and_returns_to_the_same_section() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for folder in ["docs", "drafts"] {
        let parent = dir.path().join(folder);
        fs::create_dir(&parent)?;
        let path = parent.join("Plan-v2.md");
        fs::write(
            &path,
            "# Plan\n\n## Start\n\nOpening\n\n## Rollout\n\nSteps.\n",
        )?;
        let mut reader = Reader::new(files::read_document(&DocumentPath::resolve(&path)?)?);
        render(&mut reader, 80, 24);
        reader.key(KeyCode::Char(']').into())?;
        for (cols, rows) in [(80, 24), (80, 11), (38, 24), (38, 11)] {
            let page = render(&mut reader, cols, rows);
            let place = reader.place;
            let label = format!("i {folder}/Plan-v2.md");
            let line = if rows >= 20 { 1 } else { rows - 1 };
            assert!(
                page.lines().nth(line.into()).unwrap().contains(&label),
                "{page}"
            );
            tap(&mut reader, &page, &label)?;
            let info = render(&mut reader, cols, rows);
            let absolute = reader.revision.snapshot().path.to_string_lossy();
            assert!(
                info.lines()
                    .map(str::trim)
                    .collect::<String>()
                    .contains(absolute.as_ref()),
                "{info}"
            );
            tap(&mut reader, &info, "back")?;
            assert_eq!(render(&mut reader, cols, rows), page);
            assert_eq!(reader.place, place);
            if rows >= 20 {
                tap(&mut reader, &page, "ROLLOUT")?;
                assert_eq!(reader.mode, Mode::Contents);
                reader.key(KeyCode::Esc.into())?;
            } else if cols >= 80 {
                let footer = page.lines().last().unwrap();
                let (x, _) = cell(footer, "Rollout");
                let point = (x, rows - 1);
                mouse(&mut reader, Mouse::Down(Left), point)?;
                assert!(mouse(&mut reader, Mouse::Up(Left), point)?);
                assert_eq!(reader.mode, Mode::Contents);
                reader.key(KeyCode::Esc.into())?;
            }
        }
    }
    Ok(())
}

#[test]
fn file_path_wraps_and_scrolls_independently_even_in_quiet_mode() -> Result<()> {
    let name = format!("{}End.md", "long name ".repeat(12));
    let (_dir, mut r) = named_fixture(&name, &"Some text.\n\n".repeat(20))?;
    let page = render(&mut r, 22, 7);
    assert!(page.contains("i File"), "{page}");
    r.key(KeyCode::Char('z').into())?;
    r.key(KeyCode::Down.into())?;
    let quiet = render(&mut r, 22, 7);
    assert!(!quiet.contains("i File"));
    let place = r.place;
    r.key(KeyCode::Char('i').into())?;
    let info = render(&mut r, 22, 7);
    assert!(
        info.contains("File path") && !info.contains("End.md"),
        "{info}"
    );
    mouse(&mut r, Mouse::ScrollDown, (3, 2))?;
    assert_ne!(render(&mut r, 22, 7), info);
    assert_eq!(r.place, place);
    mouse(&mut r, Mouse::ScrollUp, (3, 2))?;
    assert_eq!(render(&mut r, 22, 7), info);
    for _ in 0..5 {
        r.key(KeyCode::PageDown.into())?;
    }
    let bottom = render(&mut r, 22, 7);
    assert!(
        bottom
            .lines()
            .map(str::trim)
            .collect::<String>()
            .contains("End.md"),
        "{bottom}"
    );
    r.key(KeyCode::Esc.into())?;
    assert_eq!(render(&mut r, 22, 7), quiet);
    assert_eq!(r.place, place);
    Ok(())
}

#[test]
fn file_panel_keeps_context_and_only_its_controls_are_active() -> Result<()> {
    let (_dir, mut r) = fixture("# Plan\n\n- [ ] Publish draft")?;
    for (w, h) in [(22, 7), (25, 7), (38, 11), (120, 24)] {
        let page = render(&mut r, w, h);
        r.key(KeyCode::Char('i').into())?;
        let panel = render(&mut r, w, h);
        let label = "y Copy path";
        let (x, y) = cell(&panel, label);
        let end = x + label.width() as u16;
        for col in x..end {
            assert_eq!(
                r.pointer.at((col, y).into()),
                Some(pointer::Target::Key(KeyCode::Char('y'))),
                "{panel}"
            );
        }
        assert_eq!(r.pointer.at((end, y).into()), None);
        assert_eq!(
            r.pointer.at(cell(&panel, "Esc").into()),
            Some(pointer::Target::Back)
        );
        if h >= 11 {
            tap(&mut r, &panel, "Publish draft")?;
        } else {
            tap(&mut r, &panel, "Esc")?;
        }
        assert_eq!(render(&mut r, w, h), page);
    }
    Ok(())
}

#[test]
fn copying_a_scrolled_file_path_sends_the_whole_path_and_restores_the_note() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let name = format!("{}résumé.md", "long  name ".repeat(10));
    let source = "{==Opening==}{>>When?<<}";
    let (_dir, mut r) = named_fixture(&name, source)?;
    render(&mut r, 38, 11);
    keys(&mut r, ".")?;
    let place = r.place;
    r.key(KeyCode::Char('i').into())?;
    render(&mut r, 22, 7);
    r.key(KeyCode::PageDown.into())?;
    let panel = render(&mut r, 22, 7);
    assert!(
        panel.contains("↑↓") && r.file_scroll.unwrap() > 0,
        "{panel}"
    );
    let mut output = Vec::new();
    r.copy_file_path(&mut output)?;
    let path = r.revision.snapshot().path.to_str().unwrap();
    assert_eq!(
        output,
        format!("\x1b]52;c;{}\x1b\\", STANDARD.encode(path)).as_bytes()
    );
    assert!(r.file_scroll.is_none());
    assert_eq!(r.mode, Mode::Note(0));
    assert!(render(&mut r, 38, 11).contains("Copy requested"));
    assert_eq!(r.place, place);
    assert_eq!(disk(&r)?, source);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn tapping_copy_rejects_a_lossy_path_and_returns_to_the_page() -> Result<()> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(OsStr::from_bytes(b"draft-\xff.md"));
    fs::write(&path, "Opening")?;
    let mut r = Reader::new(files::read_document(&DocumentPath::resolve(&path)?)?);
    let panel = phone(&mut r, &[KeyCode::Char('i')])?;
    let error = tap(&mut r, &panel, "Copy path").unwrap_err();
    assert!(error.to_string().contains("non-UTF-8"));
    assert!(r.file_scroll.is_none());
    assert_eq!(r.mode, Mode::Read);
    Ok(())
}

#[test]
fn phone_header_keeps_the_path_with_review_counts_and_restores_the_discussion() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let parent = dir.path().join("docs");
    fs::create_dir(&parent)?;
    let path = parent.join("Plan.md");
    fs::write(
        &path,
        "# Plan\n\n## Timing\n\n{~~Friday~>Monday~~}{>>@ai:test<<}\n\n## Contacts\n\nCall us.",
    )?;
    let mut r = Reader::new(files::read_document(&DocumentPath::resolve(&path)?)?);
    render(&mut r, 38, 24);
    r.key(KeyCode::Char('.').into())?;
    let before = render(&mut r, 38, 24);
    let top = before.lines().nth(1).unwrap();
    assert!(
        top.contains("i docs/Plan.md") && top.contains("You 1") && top.contains("Auto"),
        "{before}"
    );
    tap(&mut r, &before, "Plan.md")?;
    assert!(render(&mut r, 38, 24).contains("File path"));
    r.key(KeyCode::Esc.into())?;
    assert_eq!(r.mode, Mode::Note(0));
    assert_eq!(render(&mut r, 38, 24), before);
    Ok(())
}

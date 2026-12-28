use super::*;
use block::Ink;
use ratatui_core::style::Color;
use theme::TerminalColors;

fn colors(paper: u32) -> TerminalColors {
    TerminalColors {
        background: Some(Color::from_u32(paper)),
        ..Default::default()
    }
}

#[test]
fn terminal_choice_overrides_but_never_replaces_the_saved_theme() -> Result<()> {
    let (dir, mut r) = fixture("First.\n\nSecond.")?;
    let store = Store::new(&dir.path().join("terminal"));
    store.update(|s| s.preferences.appearance = Appearance::Light)?;
    let config = Config::parse("[terminal]\ntheme = 'system'")?;
    r.resume(&store);
    r.choose_theme(None, config.terminal.theme);
    assert_eq!(r.theme_mode, ThemeMode::Follow);
    assert_eq!(r.palette.theme, Theme::Light);
    assert!(TerminalColors::default().palette(Depth::True).is_none());
    r.palette = colors(0x112233).palette(Depth::True).unwrap();
    render(&mut r, 54, 16);
    keys(&mut r, "j\n")?;
    assert!(render(&mut r, 54, 16).contains("Light this session"));
    assert!(render(&mut r, 22, 16).contains("Light for now"));
    keys(&mut r, "t")?;
    assert!(render(&mut r, 54, 16).contains("this session"));
    keys(&mut r, "\nt")?;
    assert_eq!(r.theme_mode, ThemeMode::Temporary);
    assert_eq!(r.palette, Palette::new(Theme::Dark));
    assert_eq!(r.theme_change, None);
    r.remember(&store);
    let state = store.read()?;
    assert_eq!(state.preferences.appearance, Appearance::Light);
    assert_eq!(state.reading.len(), 1);
    Ok(())
}

#[test]
fn terminal_hues_and_text_contrast_survive_the_output_depth() {
    for depth in [Depth::True, Depth::Indexed] {
        for paper in [0x141e2b, 0x000000, 0xffffff, 0xfbfaf6, 0x24233a, 0xe2ebf4] {
            let mut colors = colors(paper);
            // Even a foreground identical to the paper must not hide text.
            colors.foreground = colors.background;
            colors.ansi[4] = Some(Color::from_u32(0x61afef));
            colors.ansi[14] = Some(Color::from_u32(0x91f5dc));
            let p = colors.palette(depth).unwrap();
            assert_eq!(p.surface, Color::from_u32(paper));
            if paper == 0x141e2b && depth == Depth::True {
                // The blue needs a slight lift on highlighted text. Cyan is
                // already bright enough to use unchanged.
                let [r, g, b] = rgb(p.accent);
                assert!(r > 97 && r < g && g < b);
                assert_eq!(p.heading, colors.ansi[14].unwrap());
            }
            let displayed = |color| {
                if depth == Depth::True {
                    return rgb(color);
                }
                let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
                buf[(0, 0)].fg = color;
                depth.apply(&p, &mut buf);
                hardening::xterm(buf[(0, 0)].fg)
            };
            let check = |ink, fill| {
                let ratio = contrast(displayed(ink), displayed(fill));
                assert!(
                    ratio >= 4.5,
                    "{paper:x} {depth:?}: {ink:?} on {fill:?} = {ratio}"
                );
            };
            check(p.selection_text, p.selection);
            for fill in [
                p.surface,
                p.inset,
                p.selected,
                p.code,
                p.find_match,
                p.highlight,
                p.addition,
                p.deletion,
                p.addition_active,
                p.deletion_active,
                p.tint(Ink::Amber),
                p.tint(Ink::Heading),
                p.tint(Ink::Accent),
                p.tint(Ink::Violet),
                p.tint(Ink::Red),
                p.tint(Ink::Green),
            ] {
                for ink in [
                    p.text,
                    p.secondary,
                    p.muted,
                    p.accent,
                    p.heading,
                    p.focus,
                    p.comment_badge,
                    p.danger,
                    p.success,
                    p.reviewer,
                    p.agent,
                    p.violet,
                ] {
                    check(ink, fill);
                }
            }
            for fill in [p.selected, p.code, p.selection, p.highlight, p.find_match] {
                assert_ne!(displayed(fill), displayed(p.surface));
            }
        }
    }
    // No common text color can satisfy both this mid-gray and the derived fills.
    let p = colors(0x777777).palette(Depth::True).unwrap();
    assert_eq!(p, Palette::new(Theme::Light));
}

#[test]
fn repaint_preserves_a_selection_and_unsaved_draft() -> Result<()> {
    let (_dir, mut r) = fixture("Hello world.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "/world\ne")?;
    assert!(r.input.selected_to.is_some());
    for (paper, typed) in [(0x101525, "Earth"), (0xfff7e6, "!")] {
        let place = r.place;
        let selection = (r.input.cursor, r.input.selected_to);
        let before = render(&mut r, 54, 16);
        r.palette = colors(paper).palette(Depth::True).unwrap();
        assert_eq!(render(&mut r, 54, 16), before);
        assert_eq!(r.place, place);
        assert_eq!((r.input.cursor, r.input.selected_to), selection);
        keys(&mut r, typed)?;
    }
    assert_eq!(r.input.text, "Hello Earth!.");
    assert_eq!(disk(&r)?, "Hello world.");
    Ok(())
}

#[test]
fn same_appearance_refreshes_scrolled_side_notes_in_place() -> Result<()> {
    let long = "Loud frogs. ".repeat(100);
    for doc in [
        format!("Look here.[^a]\n\n[^a]: {long}TailMarker"),
        format!("{{==Look here.==}}{{>>{long}TailMarker<<}}"),
    ] {
        let (_dir, mut r) = fixture(&doc)?;
        r.palette = colors(0x101525).palette(Depth::True).unwrap();
        let page = render(&mut r, 115, 17);
        tap(&mut r, &page, "Look here")?;
        let at = cell(&render(&mut r, 115, 17), "Loud");
        for _ in 0..50 {
            mouse(&mut r, Mouse::ScrollDown, at)?;
        }
        let before = render(&mut r, 115, 17);
        let at = cell(&before, "TailMarker");
        let old = frame(&mut r, 115, 17)[at].clone();
        let place = r.place;
        let mut next = colors(0x1d1626);
        next.foreground = Some(Color::from_u32(0xefffcd));
        r.palette = next.palette(Depth::True).unwrap();
        assert_eq!(r.palette.theme, Theme::Dark);
        assert_eq!(render(&mut r, 115, 17), before);
        assert_eq!(r.place, place);
        let new = frame(&mut r, 115, 17)[at].clone();
        assert_ne!(old.fg, new.fg);
    }
    Ok(())
}

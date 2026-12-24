use super::*;
use crossterm::event::KeyCode::*;

const SOURCE: &str = "# Plan\n\nRead the [crew rota](https://example.com/rota?week=12) \
and [the goals](#goals).\n\nNo links here.";

#[test]
fn inline_comments_do_not_hide_or_repeat_links_at_page_edges() -> Result<()> {
    let source = format!(
        "Alpha\n\nBeta\n\n[visible](https://example.com)[^1]{{>>{}<<}}\n\nDelta.\n\n[^1]: Details.",
        "Long comment. ".repeat(40)
    );
    let (_dir, mut r) = fixture(&source)?;
    render(&mut r, 52, 8);
    r.key(Char('m').into())?;
    let screen = render(&mut r, 52, 8);
    assert!(screen.contains("visible"), "{screen}");
    assert!(r.first_footnote().is_some(), "{screen}");
    r.key(Char('l').into())?;
    assert_eq!(r.mode, Mode::Links(2));
    r.key(Esc.into())?;
    render(&mut r, 52, 8);
    r.key(PageDown.into())?;
    let screen = render(&mut r, 52, 8);
    assert!(
        screen.contains("Long comment") && !screen.contains("visible"),
        "{screen}"
    );
    assert!(r.first_footnote().is_none());
    r.key(Char('l').into())?;
    assert_eq!(r.mode, Mode::Read);
    assert!(render(&mut r, 52, 8).contains("No links on this screen"));
    r.key(Char('v').into())?;
    assert_eq!(r.mode, Mode::Read);
    assert!(render(&mut r, 52, 8).contains("No passage on this screen"));
    Ok(())
}

#[test]
fn links_show_their_addresses_from_the_key_and_the_menu() -> Result<()> {
    for (w, h) in [(80, 24), (40, 12), (22, 7)] {
        let (_dir, mut r) = fixture(SOURCE)?;
        render(&mut r, w, h);
        let place = r.place;
        assert!(!r.key(Char('l').into())?);
        assert!(matches!(r.mode, Mode::Links(_)));
        // The smallest pane scrolls; the rest show both at once.
        let mut seen = String::new();
        for _ in 0..=8 {
            seen.push_str(&render(&mut r, w, h));
            r.key(Down.into())?;
        }
        for text in [
            "Link addresses",
            "crew rota",
            "https://",
            "#goals",
            "y copy",
            "Esc",
        ] {
            assert!(seen.contains(text), "{w}x{h} {text}\n{seen}");
        }
        r.key(Esc.into())?;
        assert_eq!(r.mode, Mode::Read);
        assert_eq!(r.place, place);
        assert_eq!(disk(&r)?, SOURCE);
    }

    let (_dir, mut r) = fixture(SOURCE)?;
    phone(&mut r, &[Right])?;
    let menu = phone(&mut r, &[Enter])?;
    let mut steps = 0;
    while !render(&mut r, 38, 11).contains("› l Show links") {
        steps += 1;
        assert!(steps < 12, "{menu}");
        r.key(Down.into())?;
    }
    let screen = phone(&mut r, &[Enter])?;
    assert!(
        screen.contains("    https://example.com/rota?week=1\n    2\n"),
        "{screen}"
    );
    Ok(())
}

#[test]
fn a_passage_without_links_says_so_and_offers_no_action() -> Result<()> {
    let (_dir, mut r) = fixture(SOURCE)?;
    render(&mut r, 54, 16);
    keys(&mut r, "jj")?;
    assert!(
        !r.actions(None)
            .iter()
            .any(|a| matches!(a, action::Action::Links))
    );
    keys(&mut r, "l")?;
    assert_eq!(r.mode, Mode::Read);
    assert!(render(&mut r, 54, 16).contains("No links in this passage"));
    let (_dir, mut r) = fixture("Plain.")?;
    render(&mut r, 54, 16);
    keys(&mut r, "l")?;
    assert!(render(&mut r, 54, 16).contains("No links on this screen"));
    Ok(())
}

#[test]
fn addresses_are_exact_in_tables_and_for_misleading_or_plain_links() -> Result<()> {
    let show = |source: &str| -> Result<String> {
        let (_dir, mut r) = fixture(source)?;
        render(&mut r, 80, 24);
        r.key(Char('l').into())?;
        let screen = render(&mut r, 80, 24);
        let at = screen
            .find("Link address")
            .unwrap_or_else(|| panic!("{screen}"));
        Ok(screen[at..].to_owned())
    };
    let table = show("| Name | Site |\n| --- | --- |\n| Pier | [map](maps/pier.md) |")?;
    assert!(
        table.contains("map\n") && table.contains("maps/pier.md"),
        "{table}"
    );
    let lie = show("[https://bank.example](https://evil.example)")?;
    assert!(lie.contains("https://bank.example") && lie.contains("https://evil.example"));
    let hidden = show("[a](<https://safe.example/\u{202e}gpj.exe>)")?;
    assert!(hidden.contains("safe.example/%E2%80%AEgpj.exe"), "{hidden}");
    for plain in ["<https://example.com>", "<pier@example.com>"] {
        let screen = show(plain)?;
        assert_eq!(screen.matches("example.com").count(), 1, "{screen}");
    }
    assert!(show("[later]()")?.contains("No address"));
    assert_eq!(show("[a](/b) and [a](/b)")?.matches("/b").count(), 1);
    Ok(())
}

//! Review driven like a user. Commenting: drag a selection over the Review surface, press c,
//! type a comment, save it, and compare the file on disk with the expected bytes; what a
//! drag in a table or code block selects. Links: a click opens web links in the browser.
use crate::common::{
    Harness, Session, choose_view, click_text, comment, copied, copy, current, drag, drag_between,
    key_into_next_frame, offset, open, outputs, pos, pos_at, press, settle, until,
};
use egui::{Key, Modifiers, OutputCommand, accesskit::Role};
use egui_kittest::kittest::Queryable;
use readback_core::SourceRange;

/// Press Cmd/Ctrl+Shift+C and return what it copied.
fn copy_markdown(harness: &mut Harness) -> Vec<String> {
    key_into_next_frame(harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::C);
    copied(harness)
}

/// Open `source`, select `source[from..to]` by dragging, comment and save.
fn commented(source: &str, from: usize, to: usize, text: &str) -> Session {
    let mut s = open("doc.md", source);
    comment_on(&mut s, SourceRange { from, to }, text);
    s
}

fn comment_on(s: &mut Session, range: SourceRange, text: &str) {
    drag(s, range);
    comment(s, text);
}

#[test]
fn selection_across_emphasis_and_paragraphs_writes_the_apps_bytes() {
    let source = "**Optional check:** run it in a sandbox.\n\nThe next block ends here.\n";
    let from = source.find("check").unwrap();
    let to = source.find("The next").unwrap() + "The next".len();
    assert_eq!(
        commented(source, from, to, "Note").file(),
        "**Optional {==check:** run it in a sandbox.\n\nThe next==}{>>Note<<} block ends here.\n"
    );
}

/// An alert is one block, as a quote is: `c` on it highlights its content, and a comment
/// on a selection in it stays in it and reads back.
#[test]
fn comments_on_an_alert_stay_inside_it() {
    let source = "# Plan\n\n> [!WARNING]\n> Back up first.\n>\n> Then migrate.\n\nAfter.\n";
    let mut s = open("doc.md", source);
    click_text(&mut s, "Then migrate");
    assert_eq!(current(&s), "WarningBack up first.Then migrate.");
    comment(&mut s, "Check");
    assert_eq!(
        s.file(),
        source.replace(
            "Back up first.\n>\n> Then migrate.",
            "{==Back up first.\n>\n> Then migrate.==}{>>Check<<}",
        )
    );

    let from = source.find("migrate").unwrap();
    let marked = source.replace("migrate", "{==migrate==}{>>Why?<<}");
    let s = commented(source, from, from + 7, "Why?");
    assert_eq!(s.file(), marked);
    s.get_by_role_and_label(Role::Label, "Warning");
    assert!(s.query_by_label_contains("[!").is_none());
    assert!(s.query_all_by_label_contains("Why?").next().is_some());
}

/// Copy as Markdown copies the source a selection covers, whole links and review markup
/// included, and a preview's own Markdown; Copy still copies the drawn text.
#[test]
fn copy_as_markdown_copies_the_selections_whole_source() {
    let source =
        "Read the [guide](https://example.com/guide) and **bold** words {++added ++}here.\n";
    let mut s = open("doc.md", source);
    // From inside the link's text to the end of the bold text.
    let (from, to) = (offset(&mut s, "uide"), offset(&mut s, "bold") + 4);
    drag(&mut s, SourceRange { from, to });
    assert_eq!(
        copy_markdown(&mut s),
        ["[guide](https://example.com/guide) and **bold**"]
    );
    assert_eq!(copy(&mut s), ["uide and bold"]);
    let (from, to) = (offset(&mut s, "dded"), offset(&mut s, "here.") + 4);
    drag(&mut s, SourceRange { from, to });
    assert_eq!(copy_markdown(&mut s), ["{++added ++}here"]);
    // The first Escape closes the selection's menu, the second clears the selection.
    press(&mut s, Key::Escape);
    press(&mut s, Key::Escape);
    assert!(copy_markdown(&mut s).is_empty(), "nothing is selected");

    // Proposed result: drag across its whole paragraph.
    choose_view(&mut s, "Changes", "Proposed result");
    let run = s
        .get_by_role_and_label(Role::Label, "Read the guide and bold words added here.")
        .rect();
    drag_between(&mut s, run.left_center(), run.right_center());
    assert_eq!(
        copy_markdown(&mut s),
        ["Read the [guide](https://example.com/guide) and **bold** words added here."]
    );
    s.assert_unwritten(source);
}

/// A drag inside a table cell or a code block selects the source drawn under it, which
/// a comment then quotes.
#[test]
fn a_drag_in_a_table_cell_or_a_code_block_selects_its_source() {
    let table = "# Table\n\n| Name | Value |\n| --- | --- |\n| Alpha | Beta |\n";
    let code = "```js\nconst before = 1;\nif (ready) {\n  run();\n}\nconst after = 2;\n```\n";
    for (source, selected) in [(table, "Alpha"), (code, "{\n  run();\n}")] {
        let mut s = open("doc.md", source);
        let from = offset(&mut s, selected);
        drag(
            &mut s,
            SourceRange {
                from,
                to: from + selected.len(),
            },
        );
        assert_eq!(copy(&mut s), [selected]);
    }
}

#[test]
fn a_mid_word_highlight_across_blocks_leaves_the_text_in_place() {
    let first = "Step onto the platform and follow the signs. ".repeat(8);
    let first = first.trim_end();
    let last = "Continue along the platform until you receive the final instructions.";
    let source = format!("{first}\n\n{last}\n");
    let needles = [
        "Step",
        "signs. Step",
        "follow the signs.\n",
        "Continue",
        "until you",
        "instructions",
    ];
    let positions = |s: &mut Session| {
        needles
            .iter()
            .map(|n| {
                let at = offset(s, n);
                pos_at(s, at, false)
            })
            .collect::<Vec<_>>()
    };
    // From mid-"onto" to mid-"receive".
    let from = source.find("onto").unwrap() + 2;
    let to = source.find("receive").unwrap() + 4;
    let mut s = open("doc.md", &source);
    let before = positions(&mut s);
    comment_on(&mut s, SourceRange { from, to }, "Check this passage");
    assert!(s.file().contains("{>>Check this passage<<}"));
    let after = positions(&mut s);
    for (a, b) in before.iter().zip(&after) {
        assert!((*a - *b).length() < 0.5, "{a:?} moved to {b:?}");
    }
}

/// URLs the app asks the system to open over the next frames.
fn opened(s: &mut Session) -> Vec<String> {
    outputs(s, |command| match command {
        OutputCommand::OpenUrl(open) => Some(open.url.clone()),
        _ => None,
    })
}

#[test]
fn a_click_opens_web_links_in_the_browser_and_no_other_scheme() {
    let source = "See [the guide](https://example.com/guide), [a script](javascript:void(0)) and [a file](file:///etc/hosts).\n";
    let mut s = open("doc.md", source);
    s.get_by_role_and_label(Role::Link, "the guide").click();
    assert_eq!(opened(&mut s), ["https://example.com/guide"]);
    for name in ["a script", "a file"] {
        s.get_by_role_and_label(Role::Link, name).click();
        assert_eq!(opened(&mut s), Vec::<String>::new(), "{name} opened");
    }
    assert_eq!(s.file(), source);
}

/// A link that wraps says where it goes only over its own text, not over the text beside
/// it that the bounds of its lines take in.
#[test]
fn a_wrapped_links_tooltip_shows_only_over_its_text() {
    let url = "https://example.com/wrapped";
    let source = format!(
        "Lead words, then [{}]({url}) and more.\n",
        "a link that wraps ".repeat(8).trim_end()
    );
    let mut s = open("doc.md", &source);
    let tip = |s: &Harness| s.query_by_label(url).is_some();
    let lead = pos(&mut s, "Lead");
    let link = pos(&mut s, "a link that wraps");
    let end = pos(&mut s, " and more");
    assert!(lead.y < end.y - 1.0, "precondition: the link wraps");
    s.hover_at(link);
    until(&mut s, "the tooltip over the link", |h| tip(h));
    s.hover_at(lead);
    settle(&mut s);
    assert!(!tip(&s), "the tooltip shows beside the link");
    assert_eq!(s.file(), source);
}

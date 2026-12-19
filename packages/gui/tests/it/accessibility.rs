//! Assistive technology can name every control and jump between the window's parts: the
//! AccessKit tree in each main state of the window, with each menu and dialog open.
use crate::common::{
    Fixture, Harness, choose_view, click, command, name, select, settle, until, window,
    word_count_name,
};
use egui::{Key, accesskit::Role};
use egui_kittest::kittest::Queryable;

/// Every input in this state of the window has a name. egui_kittest also checks this
/// whenever the window settles; the audit names the state that failed.
#[track_caller]
fn audit(h: &Harness, state: &str) {
    let unnamed = h.unnamed_widgets();
    assert!(
        unnamed.is_empty(),
        "unnamed controls in {state}: {unnamed:#?}"
    );
}

/// The overlays open over the window: menus, dialogs, list boxes and composers.
fn overlays(h: &Harness) -> usize {
    h.query_all_by(|n| {
        matches!(
            n.role(),
            Role::Menu
                | Role::Dialog
                | Role::AlertDialog
                | Role::ListBox
                | Role::MultilineTextInput
        )
    })
    .count()
}

fn close_overlay(h: &mut Harness) {
    h.key_press(Key::Escape);
    settle(h);
}

/// A document with every kind of review mark, block and control Review draws, in characters
/// every test machine has a font for.
const DOCUMENT: &str = "# Audit

Review safety target: a sentence to select.

## Discussion

A {==marked passage==}{>>Is this clear?<<}{>>@ai:codex: It is now.<<}

Use {~~old~>new~~}{>>@ai:codex: Shorter.<<} words, {++added++} and {--removed--} text.

- [ ] An open task
- [x] A done task

| Column | Other |
|---|---|
| [A link](https://example.com) | A cell[^1] |

> [!NOTE]
> A callout.

```rust
let code = true;
```

[^1]: A footnote.

{>>A comment on the whole document<<}
";

#[test]
fn every_control_is_named_in_each_state_of_the_window() {
    let f = Fixture::new();
    let doc = f.doc("audit.md", DOCUMENT);
    let mut h = window(&f, &[doc]);
    audit(&h, "Review");
    // A substitution's visual gap must also separate its words in speech.
    let changed = name(&h.get_by_label_contains("Use old"));
    assert!(changed.contains("new words") && !changed.contains("oldnew"));

    select(&mut h, "Review safety target");
    h.get_by_role_and_label(Role::Toolbar, "Selection menu");
    audit(&h, "the selection menu");
    close_overlay(&mut h);

    // The word count arrives from its own thread.
    until(&mut h, "the word count", |h| {
        word_count_name(h).starts_with("Word count: ")
    });
    let words = word_count_name(&h);
    for (role, name) in [
        (Role::ComboBox, "Suggestion view: Changes"),
        (Role::Button, "Appearance"),
        (Role::Button, "Send feedback"),
        (Role::Button, "Keyboard shortcuts"),
        (Role::Button, words.as_str()),
        (Role::Button, "Add document comment"),
    ] {
        let before = overlays(&h);
        click(&mut h, role, name);
        assert!(overlays(&h) > before, "{name} opens an overlay");
        audit(&h, name);
        close_overlay(&mut h);
    }

    choose_view(&mut h, "Changes", "Proposed result");
    audit(&h, "the Proposed result preview");
    choose_view(&mut h, "Proposed result", "Changes");

    command(&mut h, Key::E);
    h.get_by_role_and_label(Role::MultilineTextInput, "Markdown source");
    audit(&h, "Edit");
    command(&mut h, Key::F);
    audit(&h, "Find in Edit");
}

#[test]
fn the_windows_parts_are_landmarks() {
    let f = Fixture::new();
    let doc = f.doc("audit.md", DOCUMENT);
    let h = window(&f, &[doc]);
    for (role, name) in [
        (Role::TabList, "Open documents"),
        (Role::Navigation, "Review outline"),
        (Role::Toolbar, "Header"),
        (Role::Main, "Document"),
    ] {
        h.get_by_role_and_label(role, name);
    }
    // The header's controls are in the toolbar, so a reader moving through it finds them.
    let header = h.get_by_role_and_label(Role::Toolbar, "Header");
    header.get_by_role_and_label(Role::Button, "Send feedback");
    let main = h.get_by_role_and_label(Role::Main, "Document");
    main.get_by_role_and_label(Role::Document, "Document");
}

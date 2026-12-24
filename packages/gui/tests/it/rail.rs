//! The review rail, driven like a user: cards beside their anchors, their tools and
//! composers, confirmations and the document comment, with the bytes each writes.
use crate::common::{
    Fixture, Session, click, click_at, click_text, command, comment, copy, edit_at, name, open,
    open_sized, pos, press, press_with, scroll_by, select, settle, type_text, until, view,
};
use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers, Rect, vec2};
use egui_kittest::{
    Node,
    kittest::{NodeT, Queryable},
};

#[derive(Clone, Copy)]
enum Act {
    Click,
    Focus,
    Hover,
}
use Act::{Click, Focus, Hover};

impl Act {
    fn on(self, node: &Node<'_>) {
        match self {
            Click => node.click(),
            Focus => node.focus(),
            Hover => node.hover(),
        }
    }
}

impl Session {
    /// Select needle and open a composer on it with c.
    fn compose(&mut self, needle: &str) {
        select(self, needle);
        press(self, Key::C);
    }

    /// Replace what the focused composer holds.
    fn retype(&mut self, text: &str) {
        self.composer().focus();
        settle(self);
        command(self, Key::A);
        type_text(self, text);
    }

    /// Whether a button or label with this exact name is shown.
    fn has(&self, name: &str) -> bool {
        self.query_all_by_label(name).next().is_some()
    }

    fn status_mentions(&self, text: &str) -> bool {
        self.query_all_by_role(Role::Status)
            .any(|node| name(&node).contains(text))
    }

    fn composers(&self) -> usize {
        self.query_all_by_role(Role::MultilineTextInput).count()
    }

    fn composer(&self) -> Node<'_> {
        self.get_by_role(Role::MultilineTextInput)
    }

    /// Read a comment's select button on its card row.
    fn row<T>(&self, comment: &str, read: impl FnOnce(&Node<'_>) -> T) -> T {
        read(&self.get_by_label(&format!("Select comment: {comment}")))
    }

    fn card_rect(&self, comment: &str) -> Rect {
        self.row(comment, |n| n.rect())
    }

    /// Whether the comment's row is the selected one.
    fn pressed(&self, comment: &str) -> bool {
        self.row(comment, |n| {
            n.accesskit_node().toggled() == Some(Toggled::True)
        })
    }

    /// Whether the comment's card previews its anchor, which the document highlights.
    fn previewed(&self, comment: &str) -> bool {
        self.row(comment, |n| n.accesskit_node().description().is_some())
    }

    /// Act on a card's select button.
    fn card(&mut self, comment: &str, act: Act) {
        self.row(comment, |n| act.on(n));
        settle(self);
    }

    /// Act on the tool with this name on a comment's card row.
    fn tool(&mut self, name: &str, comment: &str, act: Act) {
        let top = self.card_rect(comment).top() - 2.0;
        if !self.query_all_by_label(name).any(|n| n.rect().top() >= top) {
            self.card(comment, Click);
        }
        act.on(&self.below(name, comment));
        settle(self);
    }

    fn tool_focused(&self, name: &str, comment: &str) -> bool {
        self.below(name, comment).is_focused()
    }

    /// The first node named `name` from the top of a comment's card row down: its tools
    /// on the heading line and its decisions under the text.
    fn below<'a>(&'a self, name: &'a str, comment: &str) -> Node<'a> {
        let top = self.card_rect(comment).top() - 2.0;
        self.query_all_by_label(name)
            .filter(|n| n.rect().top() >= top)
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap_or_else(|| panic!("{name} on {comment}"))
    }

    fn dialog_open(&self, title: &str) -> bool {
        self.query_by_role_and_label(Role::AlertDialog, title)
            .is_some()
    }

    /// The node with this name inside the open dialog.
    fn in_dialog<'a>(&'a self, title: &'a str, name: &'a str) -> Node<'a> {
        self.get_by_role_and_label(Role::AlertDialog, title)
            .get_by_label(name)
    }

    /// Act on the button with this name inside the open dialog.
    fn dialog_button(&mut self, title: &str, name: &str, act: Act) {
        act.on(&self.in_dialog(title, name));
        settle(self);
    }

    fn dialog_focused(&self, title: &str, name: &str) -> bool {
        self.in_dialog(title, name).is_focused()
    }

    /// Move the pointer to the window's lower left corner, off the cards and the text.
    fn hover_away(&mut self) {
        let window = self.ctx.content_rect();
        self.hover_at(window.left_bottom() + vec2(5.0, -20.0));
    }

    fn switch_mode(&mut self, label: &str) {
        let at = self
            .query_all_by_label(label)
            .map(|n| n.rect().center())
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        click_at(self, at);
    }
}

#[test]
fn a_new_comment_saves_on_click_away_mode_switch_and_discards_when_empty_or_escaped() {
    let source = "# Drafts\n\nFirst **target** and second target.\n";
    let mut o = open("drafts.md", source);
    // An empty composer goes away on click away without writing.
    o.compose("First **target");
    assert!(o.composer().is_focused());
    assert!(o.has("Add your comment"));
    click_text(&mut o, "Drafts");
    assert_eq!(o.composers(), 0);
    assert!(!o.has("Me"));
    // Escape discards typed text, from the composer's field or its buttons.
    o.compose("First **target");
    type_text(&mut o, "Discard this typed draft");
    press(&mut o, Key::Escape);
    assert_eq!(o.composers(), 0);
    o.compose("First **target");
    type_text(&mut o, "Discard this one too");
    press(&mut o, Key::Tab);
    assert!(!o.composer().is_focused());
    press(&mut o, Key::Escape);
    assert_eq!(o.composers(), 0);
    assert_eq!(o.file(), source);
    // Typed text saves on click away.
    o.compose("second target");
    type_text(&mut o, "Clarify this phrase.");
    click_text(&mut o, "Drafts");
    assert!(o.status_mentions("saved") && o.status_mentions("Send feedback"));
    assert_eq!(
        o.file(),
        "# Drafts\n\nFirst **target** and {==second target==}{>>Clarify this phrase.<<}.\n",
    );
    assert!(o.has("Select comment: Clarify this phrase."));
    assert_eq!(o.composers(), 0);
    // Leaving Review settles the draft first.
    o.compose("First");
    type_text(&mut o, "Keep this comment");
    o.switch_mode("Edit");
    o.until_file(
        "# Drafts\n\n{==First==}{>>Keep this comment<<} **target** and {==second target==}{>>Clarify this phrase.<<}.\n",
    );
}

#[test]
fn the_composer_quotes_rendered_text_and_keeps_the_comment_type_in_its_escape_scope() {
    let source = "Use the **south gate** at dawn.\n";
    let mut o = open("quote.md", source);
    o.compose("south gate");
    assert!(o.has("“south gate”"));
    type_text(&mut o, "Which one?");
    click(&mut o, Role::Button, "Question");
    assert!(o.has("Ask for a reply"));
    click(&mut o, Role::Button, "Comment");
    assert_eq!(o.composer().value().as_deref(), Some("Which one?"));
    o.get_by_role_and_label(Role::Button, "Comment").focus();
    settle(&mut o);
    press(&mut o, Key::Escape);
    assert_eq!(o.composers(), 0);
    assert_eq!(o.file(), source);
}

#[test]
fn an_edit_saves_on_click_away_and_keeps_the_original_when_cleared() {
    let mut o = open("edit.md", "# Edits\n\n{==target==}{>>Original<<}.\n");
    o.tool("Edit", "Original", Click);
    assert_eq!(o.composer().value().as_deref(), Some("Original"));
    o.retype("Changed comment");
    click_text(&mut o, "Edits");
    let saved = "# Edits\n\n{==target==}{>>Changed comment<<}.\n";
    assert_eq!(o.file(), saved);
    assert_eq!(o.composers(), 0);
    o.tool("Edit", "Changed comment", Click);
    o.retype(" ");
    click_text(&mut o, "Edits");
    assert_eq!(o.composers(), 0);
    assert!(o.has("Select comment: Changed comment"));
    assert_eq!(o.file(), saved);
}

#[test]
fn blank_text_neither_saves_a_new_comment_nor_deletes_a_saved_one() {
    let source = "Comment target text.\n";
    let mut o = open("blank.md", source);
    o.compose("target");
    assert!(o.has("Cancel"));
    assert!(!o.has("Delete"));
    type_text(&mut o, "  ");
    assert!(
        o.get_by_role_and_label(Role::Button, "Save")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut o, Role::Button, "Save");
    assert_eq!(o.composers(), 1);
    assert_eq!(o.file(), source);
    // Toggling Question before typing must not save an empty question.
    click(&mut o, Role::Button, "Question");
    command(&mut o, Key::Enter);
    assert_eq!(o.composers(), 1);
    assert_eq!(o.file(), source);
    o.retype("Draft comment");
    click(&mut o, Role::Button, "Save");
    let saved = "Comment {==target==}{>>Draft comment<<} text.\n";
    assert_eq!(o.file(), saved);
    o.tool("Edit", "Draft comment", Click);
    o.retype(" ");
    command(&mut o, Key::Enter);
    assert_eq!(o.composers(), 1);
    assert!(o.query_by_role(Role::AlertDialog).is_none());
    assert_eq!(o.file(), saved);
}

/// A long account name used to push the tools off the right edge and leave
/// them covering the waiting label on hover.
#[test]
fn long_authors_leave_room_for_the_status_and_tools() {
    let author = "@ai:an-agent-with-an-unusually-long-name";
    let mut o = open(
        "long.md",
        &format!("{{==Claim==}}{{>>{author}: Check this<<}}.\n"),
    );
    let before = o.card_rect("Check this");
    o.card("Check this", Hover);
    assert_eq!(o.card_rect("Check this"), before);
    let heading = [author, "Waiting on you"].map(|name| o.get_by_label(name).rect());
    for tool in ["Reply (r)", "Edit", "Resolve thread"] {
        let rect = o.below(tool, "Check this").rect();
        assert!(o.ctx.content_rect().contains_rect(rect));
        assert!(
            heading.iter().all(|h| !h.intersects(rect)),
            "{tool} covers the heading"
        );
    }
}

#[test]
fn resolving_a_thread_with_replies_confirms_and_cancel_keeps_it() {
    let source = "A {==claim==}{>>Root comment<<}{>>@ai:codex: First reply<<}{>>Second reply<<}.\n\nUnchanged paragraph.\n";
    let mut o = open("thread.md", source);
    o.tool("Resolve thread", "Root comment", Click);
    assert!(o.dialog_open("Resolve thread?"));
    assert!(o.query_by_label_contains("3 comments").is_some());
    assert!(o.dialog_focused("Resolve thread?", "Cancel"));
    o.dialog_button("Resolve thread?", "Cancel", Click);
    assert!(!o.dialog_open("Resolve thread?"));
    assert!(o.tool_focused("Resolve thread", "Root comment"));
    assert_eq!(o.file(), source);
    o.tool("Resolve thread", "Root comment", Click);
    press(&mut o, Key::Escape);
    assert!(!o.dialog_open("Resolve thread?"));
    assert_eq!(o.file(), source);
    o.tool("Resolve thread", "Root comment", Click);
    o.dialog_button("Resolve thread?", "Resolve thread", Click);
    let resolved = "A claim.\n\nUnchanged paragraph.\n";
    assert_eq!(o.file(), resolved);
    assert!(o.status_mentions("resolved"));
    assert!(!o.has("Select comment: Root comment"));
    command(&mut o, Key::Z);
    assert_eq!(o.file(), source);
    assert!(
        !o.status_mentions("resolved"),
        "undo invalidates the confirmation"
    );
    press_with(&mut o, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(o.file(), resolved);
}

#[test]
fn deleting_a_suggestions_discussion_confirms_and_a_reply_or_a_lone_root_does_not() {
    let source = "# Actions\n\n{++claim++}{>>Root<<}{>>Reply<<}\n";
    let mut o = open("cascade.md", source);
    // Selecting the card never removes anything.
    o.card("Root", Click);
    o.tool("Delete", "Root", Click);
    let title = "Delete this comment thread?";
    assert!(o.query_by_label_contains("1 other comment").is_some());
    o.dialog_button(title, "Cancel", Click);
    assert!(o.tool_focused("Delete", "Root"));
    assert_eq!(o.file(), source);
    press(&mut o, Key::Space);
    o.dialog_button(title, "Delete thread", Click);
    // The suggestion stays.
    assert_eq!(o.file(), "# Actions\n\n{++claim++}\n");

    let source = "{==claim==}{>>Root<<}{>>Reply<<}\n";
    let mut o = open("single.md", source);
    o.tool("Delete", "Reply", Click);
    assert!(o.query_by_role(Role::AlertDialog).is_none());
    assert_eq!(o.file(), "{==claim==}{>>Root<<}\n");
    o.tool("Resolve thread", "Root", Click);
    assert!(o.query_by_role(Role::AlertDialog).is_none());
    assert_eq!(o.file(), "claim\n");
}

#[test]
fn suggestions_accept_and_reject_on_disk() {
    let source =
        "# Suggestion Review\n\nKeep {++clear wording++} here.\n\nRemove {--drafty --}there.\n";
    let mut o = open("suggestions.md", source);
    o.tool("Accept suggestion", "clear wording", Click);
    let accepted =
        "# Suggestion Review\n\nKeep clear wording here.\n\nRemove {--drafty --}there.\n";
    assert_eq!(o.file(), accepted);
    assert!(o.status_mentions("accepted"));
    o.tool("Reject suggestion", "drafty", Click);
    let rejected = "# Suggestion Review\n\nKeep clear wording here.\n\nRemove drafty there.\n";
    assert_eq!(o.file(), rejected);
    assert!(o.status_mentions("rejected") && !o.status_mentions("accepted"));
    command(&mut o, Key::Z);
    assert_eq!(o.file(), accepted);
    press_with(&mut o, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(o.file(), rejected);
    // A source edit ends Review's history: undo then leaves the file as it is.
    command(&mut o, Key::E);
    edit_at(&mut o, rejected.len());
    type_text(&mut o, "More.\n");
    command(&mut o, Key::E);
    let edited = format!("{rejected}More.\n");
    o.until_file(&edited);
    command(&mut o, Key::Z);
    o.get_by_role(Role::Alert);
    o.assert_unwritten(&edited);
}

/// A replacement is a decision. Auto-saving it like a reply on click-away, a
/// mode switch or a close would accept the suggestion without the reviewer's say.
#[test]
fn accepting_with_edits_is_explicit_and_undo_restores_the_thread() {
    let source = "Keep {~~some~>more~~}{>>@ai:sample<<}{>>Why?<<} context.\n";
    let mut o = open("wording.md", source);
    o.tool("Accept with edits", "some -> more", Focus);
    press(&mut o, Key::Enter);
    assert!(o.composer().is_focused());
    assert_eq!(o.composer().value().as_deref(), Some("more"));
    assert!(!o.has("Question"));
    o.retype("new");
    click_text(&mut o, "context");
    command(&mut o, Key::E);
    command(&mut o, Key::W);
    o.dialog_button("Unsaved changes", "Cancel", Click);
    assert_eq!(o.composer().value().as_deref(), Some("new"));
    o.composer().focus();
    settle(&mut o);
    press(&mut o, Key::Escape);
    assert_eq!(o.file(), source);

    click(&mut o, Role::Button, "Accept with edits");
    o.retype("{>>unintended thread<<}");
    command(&mut o, Key::Enter);
    assert_eq!(o.file(), source);
    assert!(o.composer().is_focused());
    o.get_by_role(Role::Alert);
    o.retype("**essential**");
    command(&mut o, Key::Enter);
    assert_eq!(o.file(), "Keep **essential** context.\n");
    command(&mut o, Key::Z);
    assert_eq!(o.file(), source);
}

/// A stale replacement could overwrite an external edit made while the reviewer typed.
#[test]
fn edited_suggestions_wait_for_disk_reconciliation() {
    let source = "A {--long --}plan.\n";
    let mut o = open("conflict.md", source);
    click(&mut o, Role::Button, "Accept with edits");
    o.retype("brief ");
    let outside = "Another plan.\n";
    std::fs::write(&o.path, outside).unwrap();
    crate::common::until_shows(&mut o, "Reload from disk");
    assert_eq!(o.composer().value().as_deref(), Some("brief "));
    click(&mut o, Role::Button, "Accept edits");
    o.assert_unwritten(outside);
    click(&mut o, Role::Button, "Overwrite disk file");
    assert_eq!(o.file(), "A brief plan.\n");
}

#[test]
fn agent_authorship_survives_edits_and_complete_threads_go() {
    let source = "{==Claim==}{>>Check this<<}{>>@ai:codex: Added a source<<}.\n\nKeep {++new++}{>>@ai:claude<<}{>>@ai:claude: More precise<<}.\n\nUse {~~old~>replacement~~}{>>@ai:codex<<}{>>Need approval<<}.\n";
    let mut o = open("handles.md", source);
    assert!(o.has("@ai:codex"));
    assert!(o.has("@ai:claude"));
    o.tool("Edit", "Added a source", Click);
    o.retype("Added two sources");
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        source.replace("Added a source", "Added two sources")
    );
    o.tool("Resolve thread", "Check this", Click);
    o.dialog_button("Resolve thread?", "Resolve thread", Click);
    assert_eq!(
        o.file(),
        "Claim.\n\nKeep {++new++}{>>@ai:claude<<}{>>@ai:claude: More precise<<}.\n\nUse {~~old~>replacement~~}{>>@ai:codex<<}{>>Need approval<<}.\n",
    );
    o.tool("Accept suggestion", "new", Click);
    assert_eq!(
        o.file(),
        "Claim.\n\nKeep new.\n\nUse {~~old~>replacement~~}{>>@ai:codex<<}{>>Need approval<<}.\n",
    );
    o.tool("Reject suggestion", "old -> replacement", Click);
    assert_eq!(o.file(), "Claim.\n\nKeep new.\n\nUse old.\n");
}

#[test]
fn a_suggestion_and_its_explanation_share_a_heading_but_keep_their_own_actions() {
    let source =
        "# Plan\n\nUse {++the gate++}{>>@ai:sample<<}{>>@ai:sample: For clarity.<<} here.\n";
    let mut o = open("explanation.md", source);
    assert_eq!(o.query_all_by_label("@ai:sample").count(), 1);
    o.card("For clarity.", Click);
    assert!(o.pressed("For clarity.") && !o.pressed("the gate"));
    assert_eq!(crate::common::current(&o), "Use the gate here.");
    assert!(o.card_rect("For clarity.").top() > o.card_rect("the gate").bottom());
    o.tool("Edit", "For clarity.", Click);
    o.retype("Name the entrance.");
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        source.replace("For clarity.", "Name the entrance.")
    );
    o.tool("Accept suggestion", "the gate", Click);
    assert_eq!(o.file(), "# Plan\n\nUse the gate here.\n");
}

#[test]
fn resizing_a_focused_reply_keeps_the_field_and_actions_in_view() {
    let source = "Keep {++the proposed schedule++} for the summer.\n";
    let mut o = open_sized("resize.md", source, vec2(820.0, 580.0));
    click(&mut o, Role::Button, "Request revision");
    type_text(&mut o, "Please include weekends.");
    o.set_size(readback_gui::theme::WINDOW_MIN);
    settle(&mut o);
    assert!(o.composer().is_focused());
    for name in ["Write a reply", "Cancel", "Save"] {
        let rect = o.get_by_label(name).rect();
        assert!(
            view(&o).contains_rect(rect),
            "{name} {rect:?} outside {:?}",
            view(&o)
        );
    }
    command(&mut o, Key::Enter);
    assert_eq!(
        o.file(),
        "Keep {++the proposed schedule++}{>>Please include weekends.<<} for the summer.\n"
    );
}

#[test]
fn a_multiline_reply_keeps_its_caret_and_save_button_after_resize() {
    let source = "Keep {++the proposed schedule++} for the summer.\n";
    let mut o = open_sized("multiline.md", source, vec2(820.0, 580.0));
    click(&mut o, Role::Button, "Request revision");
    let body = format!("{}Last line.", "A long reply. 日本語 🌊 سلام\n".repeat(36));
    type_text(&mut o, &body);
    o.set_size(readback_gui::theme::WINDOW_MIN);
    settle(&mut o);
    let caret = o.output().platform_output.ime.as_ref().unwrap().cursor_rect;
    let button = o.get_by_label("Save").rect();
    assert!(view(&o).contains_rect(button));
    assert!(
        view(&o).contains_rect(caret) && caret.bottom() < button.top(),
        "{caret:?} above {button:?}"
    );
    command(&mut o, Key::S);
    assert!(o.file().contains(&body));
}

#[test]
fn the_first_save_shortcut_reveals_a_hidden_reply_without_writing() {
    let source = format!(
        "Keep {{++the schedule++}}.\n\n{}",
        "Other notes.\n\n".repeat(100)
    );
    let mut o = open_sized("scroll.md", &source, vec2(820.0, 580.0));
    click(&mut o, Role::Button, "Request revision");
    type_text(&mut o, "Check the dates.");
    let at = view(&o).left_center() + vec2(5.0, 0.0);
    scroll_by(&mut o, at, 1200.0);
    assert!(!view(&o).intersects(o.composer().rect()));
    command(&mut o, Key::S);
    assert_eq!(o.file(), source);
    assert!(o.composer().is_focused());
    assert!(view(&o).contains_rect(o.composer().rect()));
    assert!(view(&o).contains_rect(o.get_by_label("Save").rect()));
    let hint = "Review your draft, then save again.";
    assert!(view(&o).contains_rect(o.get_by_role_and_label(Role::Status, hint).rect()));
    type_text(&mut o, " Tomorrow.");
    assert!(!o.has(hint));
    command(&mut o, Key::Enter);
    assert_eq!(o.file().matches("Check the dates. Tomorrow.").count(), 1);
}

#[test]
fn a_suggestion_reply_saves_with_command_enter_and_anchors_select_their_cards() {
    let mut o = open(
        "menu-reply.md",
        "Keep {++clear wording++} here.\n\n{==Other passage==}{>>Keep this thread<<}.\n",
    );
    // Request revision stays visible without hovering or selecting the suggestion.
    click(&mut o, Role::Button, "Request revision");
    assert!(o.composer().is_focused());
    assert!(o.pressed("clear wording"));
    type_text(&mut o, "Suggestion reply");
    command(&mut o, Key::Enter);
    assert_eq!(
        o.file(),
        "Keep {++clear wording++}{>>Suggestion reply<<} here.\n\n{==Other passage==}{>>Keep this thread<<}.\n",
    );
    o.card("Keep this thread", Click);
    assert!(o.pressed("Keep this thread"));
    assert!(!o.pressed("clear wording"));
    click_text(&mut o, "lear wording");
    assert!(o.pressed("clear wording"));
    assert!(!o.pressed("Keep this thread"));
}

#[test]
fn cards_stay_beside_their_anchors_without_overlapping() {
    let mut o = open(
        "rail-motion.md",
        &format!(
            "# Rail motion\n\n{{==First anchor==}}{{>>First comment<<}}.\n\n{}{{==Second anchor==}}{{>>Second comment<<}}.\n",
            "Filler paragraph.\n\n".repeat(3)
        ),
    );
    let anchor = pos(&mut o, "Second anchor").y;
    until(&mut o, "the card at its anchor", |h| {
        let card = h.get_by_label("Select comment: Second comment").rect();
        (card.top() - anchor).abs() < 24.0
    });
    let before = o.card_rect("Second comment");
    let column = pos(&mut o, "Second anchor").x;
    assert!(
        before.left() > column + readback_gui::theme::MEASURE,
        "the rail is right of the column"
    );
    o.tool("Edit", "First comment", Click);
    for line in [
        "with several",
        "extra lines",
        "to expand",
        "the anchored thread",
        "past the hint distance",
    ] {
        press(&mut o, Key::Enter);
        type_text(&mut o, line);
    }
    until(&mut o, "the card below the composer", |h| {
        let editor = h.get_by_role(Role::MultilineTextInput).rect();
        let pushed = h.get_by_label("Select comment: Second comment").rect();
        pushed.top() > before.top() && pushed.top() >= editor.bottom()
    });
    assert!(o.has("\u{2191} Anchored above"));
    click(&mut o, Role::Button, "Cancel");
    until(&mut o, "the card back at its anchor", |h| {
        h.get_by_label("Select comment: Second comment")
            .rect()
            .top()
            == before.top()
    });

    // Another text size moves the card with its anchor at once, not after a slide (the
    // harness turns animation off; the app has it on).
    o.ctx.all_styles_mut(|s| s.animation_time = 1.0 / 12.0);
    for key in [Key::Equals, Key::Minus] {
        o.key_press_modifiers(Modifiers::COMMAND, key);
        o.step();
        let moved = o.card_rect("Second comment").top();
        settle(&mut o);
        assert_eq!(o.card_rect("Second comment").top(), moved);
    }
    assert_eq!(o.card_rect("Second comment").top(), before.top());
}

#[test]
fn card_controls_work_by_keyboard_and_preview_their_anchor() {
    let source = "A {==claim==}{>>Root comment<<}{>>Reply comment<<}.\n";
    let mut o = open("keyboard.md", source);
    o.card("Root comment", Hover);
    assert!(o.previewed("Root comment"));
    o.hover_away();
    settle(&mut o);
    assert!(!o.previewed("Root comment"));
    o.card("Root comment", Focus);
    assert!(o.previewed("Root comment"));
    // Enter selects the thread and its anchor in the document.
    press(&mut o, Key::Enter);
    assert!(o.pressed("Root comment"));
    assert_eq!(copy(&mut o), ["claim"]);
    // Edit a reply by keyboard; r types into the composer.
    o.tool("Edit", "Reply comment", Focus);
    press(&mut o, Key::Enter);
    assert!(o.composer().is_focused());
    type_text(&mut o, " revised");
    type_text(&mut o, "r");
    assert_eq!(
        o.composer().value().as_deref(),
        Some("Reply comment revisedr")
    );
    assert_eq!(o.composers(), 1);
    press(&mut o, Key::Escape);
    assert_eq!(o.composers(), 0);
    // Selecting a reply presses it.
    o.card("Reply comment", Focus);
    press(&mut o, Key::Space);
    assert!(o.pressed("Reply comment"));
    // Activating the thread from its anchor presses its root, not the reply.
    click_text(&mut o, "laim");
    assert!(o.pressed("Root comment"));
    assert!(!o.pressed("Reply comment"));
    // r replies to the active thread.
    press(&mut o, Key::R);
    assert!(o.get_by_label("Write a reply").is_focused());
    press(&mut o, Key::Escape);
    assert_eq!(o.file(), source);
    o.tool("Edit", "Reply comment", Click);
    o.retype("Pointer edit");
    click(&mut o, Role::Button, "Save");
    assert_eq!(o.file(), source.replace("Reply comment", "Pointer edit"));
}

#[test]
fn pointer_preview_wins_over_a_focused_card_and_restores_it_on_leave() {
    let mut o = open(
        "mixed-preview.md",
        "A {==first==}{>>First note<<}.\n\nA {==second==}{>>Second note<<}.\n",
    );
    o.card("First note", Focus);
    o.card("Second note", Hover);
    assert!(o.previewed("Second note") && !o.previewed("First note"));
    o.hover_away();
    settle(&mut o);
    assert!(o.previewed("First note") && !o.previewed("Second note"));
    let anchor = pos(&mut o, "second==");
    o.hover_at(anchor);
    settle(&mut o);
    assert!(o.previewed("Second note") && !o.previewed("First note"));
}

#[test]
fn a_reply_opened_with_c_follows_its_thread_through_an_earlier_decision() {
    let source = "Keep {++new wording++} here.\n\n{==Thread anchor==}{>>Thread<<}\n";
    let mut o = open("reply-decide.md", source);
    click_text(&mut o, "Thread anchor");
    press(&mut o, Key::C);
    type_text(&mut o, "Reply after accepting");
    o.tool("Accept suggestion", "new wording", Click);
    let accepted = "Keep new wording here.\n\n{==Thread anchor==}{>>Thread<<}\n";
    assert_eq!(o.file(), accepted);
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        accepted.replace("Thread<<}", "Thread<<}{>>Reply after accepting<<}")
    );
}

#[test]
fn suggestion_cards_show_in_document_reply_and_decide_by_keyboard() {
    let mut o = open(
        "suggestion-keyboard.md",
        "Keep {++new wording++} and {++unwanted++}.\n",
    );
    o.card("new wording", Hover);
    assert!(o.previewed("new wording"));
    o.tool("Show in document", "new wording", Focus);
    press(&mut o, Key::Enter);
    assert_eq!(copy(&mut o), ["new wording"]);
    assert!(o.query_by_label("Resolve thread").is_none());
    o.tool("Request revision", "new wording", Focus);
    press(&mut o, Key::Space);
    assert!(o.get_by_label("Write a reply").is_focused());
    press(&mut o, Key::Escape);
    // A focused decision previews its suggestion, and r replies to it.
    o.hover_away();
    o.tool("Reject suggestion", "unwanted", Focus);
    assert!(o.previewed("unwanted"));
    press(&mut o, Key::R);
    assert!(o.get_by_label("Write a reply").is_focused());
    press(&mut o, Key::Escape);
    o.tool("Accept suggestion", "new wording", Focus);
    press(&mut o, Key::Enter);
    assert_eq!(o.file(), "Keep new wording and {++unwanted++}.\n");
    o.tool("Reject suggestion", "unwanted", Focus);
    press(&mut o, Key::Space);
    assert_eq!(o.file(), "Keep new wording and .\n");
}

#[test]
fn a_long_suggestion_card_expands_before_accepting_the_complete_source() {
    let full = format!("{}Complete ending.", "A useful opening phrase. ".repeat(12));
    let source = format!(
        "# Preview\n\nKeep {{++{full}++}}{{>>@ai:claude<<}}{{>>Check the ending.<<}} and {{++another idea++}}.\n"
    );
    let mut o = open("preview.md", &source);
    let summary = o
        .query_all_by_label_contains("Insert:")
        .filter_map(|n| n.value())
        .find(|l| l.contains("A useful"))
        .unwrap();
    assert!(summary.contains("A useful opening phrase."));
    assert!(!summary.contains("Complete ending."));
    assert!(o.has("Select comment: Check the ending."));
    click_text(&mut o, "A useful opening");
    assert!(o.pressed(&full));
    assert_eq!(
        o.query_all_by_label("Accept suggestion").count(),
        1,
        "only the short suggestion"
    );
    o.tool("Show full change", &full, Focus);
    let width = o.get_by_label("Show full change").rect().width();
    press(&mut o, Key::Enter);
    let toggle = o.get_by_label("Show less");
    assert!(toggle.is_focused());
    assert!((toggle.rect().width() - width).abs() < 1.0);
    assert!(o.has(&format!("Insert:  {full}")));
    assert_eq!(o.file(), source);
    o.tool("Show less", &full, Click);
    assert!(!o.has(&format!("Insert:  {full}")));
    o.tool("Show full change", &full, Click);
    o.tool("Accept suggestion", &full, Click);
    assert_eq!(
        o.file(),
        format!("# Preview\n\nKeep {full} and {{++another idea++}}.\n")
    );
}

#[test]
fn a_long_suggestion_shows_its_last_term_beside_the_decision_in_a_narrow_window() {
    let full = format!(
        "{}and issue a full refund.",
        "Review requests at a weekly meeting, ".repeat(4)
    );
    let source = format!("# Terms\n\nWe will {{++{full}++}}\n");
    let mut o = open_sized("refund.md", &source, vec2(640.0, 500.0));
    press(&mut o, Key::Period);
    assert!(!o.has("Accept suggestion"));
    assert!(view(&o).contains_rect(o.get_by_label("Show full change").rect()));
    click(&mut o, Role::Button, "Show full change");
    let text = o.get_by_label(&format!("Insert:  {full}")).rect();
    let accept = o.get_by_label("Accept suggestion").rect();
    assert!(view(&o).contains_rect(text), "{text:?} in {:?}", view(&o));
    assert!(view(&o).contains_rect(accept) && accept.top() >= text.bottom());
    assert_eq!(o.file(), source);
    click(&mut o, Role::Button, "Accept suggestion");
    assert_eq!(o.file(), format!("# Terms\n\nWe will {full}\n"));
}

#[test]
fn a_double_click_on_show_full_change_never_decides_the_suggestion() {
    let source = crate::common::CANCELLATIONS;
    for size in [vec2(640.0, 500.0), readback_gui::theme::WINDOW_MIN] {
        let mut o = open_sized("click.md", source, size);
        press(&mut o, Key::Period);
        let point = o.get_by_label("Show full change").rect().center();
        click_at(&mut o, point);
        assert!(o.has("Show less"));
        click_at(&mut o, point);
        assert_eq!(o.file(), source);
    }
}

#[test]
fn stepping_to_a_long_change_keeps_its_disclosure_visible() {
    let source = format!(
        "{}We will {{++{}issue a full refund.++}}\n",
        "Opening paragraph.\n\n".repeat(15),
        "review the terms, ".repeat(8)
    );
    let mut o = open_sized("late.md", &source, readback_gui::theme::WINDOW_MIN);
    press(&mut o, Key::Period);
    let show = o.get_by_label("Show full change").rect();
    assert!(view(&o).contains_rect(show), "{show:?} in {:?}", view(&o));
}

#[test]
fn an_expanded_replacement_shows_both_complete_sides_before_the_actions() {
    let shared = "An unchanged sentence. ".repeat(32);
    let original = format!("{shared}One day.");
    let replacement = format!("{shared}One month.");
    let source = format!("Terms: {{~~{original}~>{replacement}~~}}\n");
    let mut o = open_sized("terms.md", &source, readback_gui::theme::WINDOW_MIN);
    press(&mut o, Key::Period);
    assert!(!o.has("Accept suggestion"));
    click(&mut o, Role::Button, "Show full change");
    let text = o
        .get_by_label(&format!(
            "Original:  {original}\nReplacement:  {replacement}"
        ))
        .rect();
    assert!(view(&o).contains(text.left_top()));
    let accept = o.get_by_label("Accept suggestion").rect();
    assert!(accept.top() >= text.bottom());
    let at = view(&o).left_center() + vec2(5.0, 0.0);
    let distance = accept.bottom() - view(&o).bottom() + 24.0;
    scroll_by(&mut o, at, distance);
    assert!(view(&o).contains_rect(o.get_by_label("Accept suggestion").rect()));
    assert_eq!(o.file(), source);
    click(&mut o, Role::Button, "Accept suggestion");
    assert_eq!(o.file(), format!("Terms: {replacement}\n"));
}

#[test]
fn a_document_comment_joins_the_discussion_above_passage_threads() {
    let source = "---\ntitle: Draft\n---\n\n# Draft\n\nOriginal {==claim==}{>>Evidence?<<}.\n";
    let mut o = open("standalone.md", source);
    click(&mut o, Role::Button, "Add document comment");
    assert!(o.composer().is_focused());
    type_text(&mut o, "Accuracy first.");
    press(&mut o, Key::Enter);
    press(&mut o, Key::Enter);
    type_text(&mut o, "Check sources.");
    click(&mut o, Role::Button, "Save");
    let saved = "---\ntitle: Draft\n---\n\n{>>Accuracy first.\n\nCheck sources.<<}\n\n# Draft\n\nOriginal {==claim==}{>>Evidence?<<}.\n";
    assert_eq!(o.file(), saved);
    let discussion = o
        .get_by_role_and_label(Role::Region, "Document discussion")
        .rect();
    let note = o.card_rect("Accuracy first.\n\nCheck sources.");
    assert!(discussion.contains(note.center()));
    assert!(o.card_rect("Evidence?").top() >= discussion.bottom());
    // A reply in the discussion.
    o.tool("Reply (r)", "Accuracy first.\n\nCheck sources.", Click);
    type_text(&mut o, "Check another claim too.");
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        saved.replace("sources.<<}", "sources.<<}{>>Check another claim too.<<}")
    );
}

#[test]
fn a_document_comment_in_a_document_with_no_blocks_selects_its_card() {
    let mut o = open(
        "empty.md",
        "---\ntitle: Draft\n---\n\n{>>Overall note.<<}\n",
    );
    o.card("Overall note.", Click);
    assert!(o.pressed("Overall note."));
    o.get_by_role_and_label(Role::Region, "Document discussion");
}

#[test]
fn an_invalid_comment_keeps_its_draft_until_corrected() {
    let original = "{==Claim==}{>>Check<<}\n";
    let mut o = open("review.md", original);
    o.tool("Edit", "Check", Click);
    o.retype("unsafe <<} text");
    click(&mut o, Role::Button, "Save");
    o.get_by_role(Role::Alert);
    assert!(o.composer().is_focused());
    assert_eq!(o.composer().value().as_deref(), Some("unsafe <<} text"));
    assert_eq!(o.file(), original);
    o.retype("Safe corrected review");
    click(&mut o, Role::Button, "Save");
    assert_eq!(o.file(), "{==Claim==}{>>Safe corrected review<<}\n");
    assert!(o.query_by_role(Role::Alert).is_none());
    assert!(o.status_mentions("updated"));
}

#[test]
fn a_sibling_comment_keeps_raw_html_as_written() {
    let source = "<div class=\"note\">\n  <b>Raw</b> HTML\n</div>\n\nEditable sibling.\n";
    let mut o = open("html.md", source);
    o.compose("Editable sibling");
    type_text(&mut o, "Keep the HTML as written.");
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        source.replace(
            "Editable sibling.",
            "{==Editable sibling==}{>>Keep the HTML as written.<<}.",
        )
    );
}

#[test]
fn the_document_column_keeps_its_place_across_modes_and_comments() {
    let mut o = open(
        "layout.md",
        "# Layout\n\nThis paragraph has target text to review.\n",
    );
    let column = pos(&mut o, "This").x;
    o.compose("target text");
    assert_eq!(pos(&mut o, "This").x, column);
    type_text(&mut o, "Clarify this phrase.");
    click(&mut o, Role::Button, "Save");
    assert_eq!(
        o.file(),
        "# Layout\n\nThis paragraph has {==target text==}{>>Clarify this phrase.<<} to review.\n",
    );
    assert_eq!(pos(&mut o, "This").x, column);
    let card = o.card_rect("Clarify this phrase.");
    assert!(
        card.left() > column + readback_gui::theme::MEASURE,
        "the rail is right of the column"
    );
    assert!(
        card.right() <= o.ctx.content_rect().right(),
        "the rail is in the window"
    );
    o.switch_mode("Edit");
    o.switch_mode("Review");
    assert_eq!(pos(&mut o, "This").x, column);
}

#[test]
fn new_comment_and_reply_anchors_stay_interactive_and_undo_in_order() {
    let original = "# Anchors\n\n{==Existing anchor==}{>>Existing comment<<}.\n\nNew **target text** to review.\n";
    let mut o = open("anchors.md", original);
    o.compose("target text");
    type_text(&mut o, "New comment");
    click(&mut o, Role::Button, "Save");
    let commented = "# Anchors\n\n{==Existing anchor==}{>>Existing comment<<}.\n\nNew {==**target text**==}{>>New comment<<} to review.\n";
    assert_eq!(o.file(), commented);
    click_text(&mut o, "Anchors");
    assert!(!o.pressed("New comment"));
    click_text(&mut o, "arget text");
    assert!(o.pressed("New comment"));
    o.tool("Reply (r)", "New comment", Click);
    type_text(&mut o, "Reply after mutation");
    click(&mut o, Role::Button, "Save");
    let replied = commented.replace("New comment<<}", "New comment<<}{>>Reply after mutation<<}");
    assert_eq!(o.file(), replied);
    click_text(&mut o, "xisting anchor");
    assert!(o.pressed("Existing comment"));
    let anchor = pos(&mut o, "arget text");
    o.hover_at(anchor);
    settle(&mut o);
    assert!(o.previewed("New comment"));
    command(&mut o, Key::Z);
    assert_eq!(o.file(), commented);
    command(&mut o, Key::Z);
    assert_eq!(o.file(), original);
    press_with(&mut o, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(o.file(), commented);
}

#[test]
fn the_selected_card_fits_beside_the_column_in_a_narrow_window() {
    let mut o = open_sized(
        "narrow.md",
        "A {==claim==}{>>Narrow comment<<}.\n",
        vec2(820.0, 720.0),
    );
    click_text(&mut o, "claim");
    assert!(o.pressed("Narrow comment"));
    let card = o.card_rect("Narrow comment");
    assert!(
        o.ctx.content_rect().contains_rect(card),
        "{card:?} is in view"
    );
}

/// At the minimum width the page and rail cannot fit together. Reading a line
/// should never need a horizontal scroll, and opening a draft must reveal it.
#[test]
fn a_small_window_wraps_the_page_and_brings_the_composer_into_view() {
    let source = "The plan needs a clearer explanation of how the team will measure success before launch.\n";
    let mut o = open_sized("draft.md", source, readback_gui::theme::WINDOW_MIN);
    let window = o.ctx.content_rect();
    let page = |s: &Session| s.get_by_role_and_label(Role::Label, source.trim()).rect();
    assert!(window.contains_rect(page(&o)), "whole passage in view");
    o.compose("clearer");
    until(&mut o, "the composer and its actions in view", |h| {
        [
            ("Add your comment", Role::MultilineTextInput),
            ("Question", Role::Button),
            ("Save", Role::Button),
        ]
        .iter()
        .all(|(name, role)| {
            h.query_by_role_and_label(*role, name)
                .is_some_and(|node| window.contains_rect(node.rect()))
        })
    });
    press(&mut o, Key::Escape);
    assert!(window.contains_rect(page(&o)), "back at the passage");
    assert_eq!(o.file(), source);
}

/// With another thread still on the page the rail can stay scrolled into view
/// after a decision, hiding the very sentence that changed.
#[test]
fn deciding_in_a_small_window_returns_to_the_passage() {
    let source =
        "A {~~brief~>clear~~}{>>@ai:codex<<} plan.\n\nAnother {==item==}{>>Keep this.<<}\n";
    let mut o = open_sized("decision.md", source, vec2(550.0, 510.0));
    let window = o.ctx.content_rect();
    click_text(&mut o, "lear");
    assert!(window.contains_rect(o.get_by_label("Accept suggestion").rect()));
    for action in ["Accept with edits", "Request revision"] {
        assert!(window.contains_rect(o.get_by_label(action).rect()));
    }
    click(&mut o, Role::Button, "Accept suggestion");
    assert!(window.contains_rect(o.get_by_label("A clear plan.").rect()));
    assert!(o.file().starts_with("A clear plan."));
}

#[test]
fn a_selection_across_cells_or_the_comment_delimiter_previews_the_block() {
    for (source, selected, label) in [
        (
            "| Name | Value |\n| --- | --- |\n| cost | tax |\n",
            "cost | tax",
            "Whole table",
        ),
        ("```\ntext <<} more\n```\n", "<<}", "Code block"),
    ] {
        let mut o = open("block.md", source);
        o.compose(selected);
        assert!(o.has(label));
        type_text(&mut o, "Check both");
        command(&mut o, Key::Enter);
        assert_eq!(o.file(), format!("{source}\n{{>>Check both<<}}\n"));
        o.tool("Resolve thread", "Check both", Click);
        assert_eq!(o.file(), source);
    }
}

#[test]
fn a_note_spanning_quoted_paragraphs_previews_the_rendered_text() {
    for prefix in ["> ", "> [!NOTE]\n> "] {
        let selection = "first **line**.\n>\n> The second";
        let source = format!("{prefix}The {selection} line.\n");
        let mut o = open("paragraphs.md", &source);
        o.compose(selection);
        assert!(o.has("“first line. The second”"));
        type_text(&mut o, "Keep together");
        command(&mut o, Key::Enter);
        assert_eq!(
            o.file(),
            source.replace(
                selection,
                &format!("{{=={selection}==}}{{>>Keep together<<}}")
            )
        );
        o.card("Keep together", Click);
        assert_eq!(copy(&mut o), ["first line.\nThe second"]);
        o.tool("Resolve thread", "Keep together", Click);
        assert_eq!(o.file(), source);
    }
}

#[test]
fn saved_cell_and_code_notes_select_the_drawn_passage_and_leave_the_block_intact() {
    for (source, selected, shown) in [
        (
            "| Name | Value |\n| --- | --- |\n| cost\\|tax | 3 |\n",
            "cost\\|tax",
            "cost|tax",
        ),
        (
            "> | Name | Value |\n> | --- | --- |\n> | café | 3 |\n",
            "café",
            "café",
        ),
        (
            "```txt\none\n{++literal++}\n```\n",
            "{++literal++}",
            "{++literal++}",
        ),
    ] {
        let mut o = open("quoted.md", source);
        o.compose(selected);
        assert!(o.has(&format!("“{shown}”")));
        type_text(&mut o, "Check this");
        command(&mut o, Key::Enter);
        let note = format!("`{selected}`: Check this");
        assert_eq!(o.file(), format!("{source}\n{{>>{note}<<}}\n"));
        assert!(o.has(&format!("“{shown}”")));
        assert!(o.has("Check this"));
        o.card(&note, Click);
        assert_eq!(copy(&mut o), [shown]);
        o.tool("Resolve thread", &note, Click);
        assert_eq!(o.file(), source);
        command(&mut o, Key::Z);
        o.card(&note, Click);
        assert_eq!(copy(&mut o), [shown]);
    }
}

#[test]
fn the_question_toggle_marks_a_comment_after_its_quote_and_its_card_is_tagged() {
    let source = "# Costs\n\n| Name | Value |\n| --- | --- |\n| total_cost | 3 |\n";
    let mut s = open("questions.md", source);
    s.compose("total_cost");
    type_text(&mut s, "why this name?");
    let toggle = |s: &Session| {
        s.get_by_role_and_label(Role::Button, "Question")
            .accesskit_node()
            .toggled()
    };
    assert_eq!(toggle(&s), Some(Toggled::False));
    click(&mut s, Role::Button, "Question");
    assert_eq!(toggle(&s), Some(Toggled::True));
    click(&mut s, Role::Button, "Save");
    let asked = "`total_cost`: Question: why this name?";
    assert_eq!(s.file(), format!("{source}\n{{>>{asked}<<}}\n"));
    // The card's tag stands in for the marker.
    let shown = "`total_cost`: why this name?";
    assert!(s.has(&format!("Select comment: {shown}")));
    assert!(s.query_by_role_and_label(Role::Label, "Question").is_some());

    // Editing shows the toggle pressed; turning it off removes the marker.
    s.tool("Edit", shown, Click);
    assert_eq!(toggle(&s), Some(Toggled::True));
    click(&mut s, Role::Button, "Question");
    click(&mut s, Role::Button, "Save");
    assert_eq!(
        s.file(),
        format!("{source}\n{{>>`total_cost`: why this name?<<}}\n")
    );
    assert!(s.query_by_role_and_label(Role::Label, "Question").is_none());
}

#[test]
fn opening_document_comment_settles_the_passage_draft_without_losing_the_request() {
    let mut o = open("pending.md", "# Draft\n\nA passage to review.\n");
    o.compose("passage");
    type_text(&mut o, "Keep this note");
    click(&mut o, Role::Button, "Add document comment");
    assert!(o.file().contains("Keep this note"));
    assert_eq!(o.composers(), 1);
    type_text(&mut o, "Whole document note");
    click(&mut o, Role::Button, "Save");
    assert!(o.file().contains("Keep this note"));
    assert!(o.file().contains("Whole document note"));
}

#[test]
fn unrevealed_comment_tools_are_not_interactive() {
    let mut o = open("hidden.md", "# Draft\n\nA {==passage==}{>>Check this<<}.\n");
    o.card("Check this", Click);
    let edit = o.below("Edit", "Check this").rect().center();
    click_text(&mut o, "Draft");
    let row_top = o.card_rect("Check this").top();
    assert!(
        !o.query_all_by_label("Edit")
            .any(|n| n.rect().top() >= row_top)
    );
    click_at(&mut o, edit);
    assert_eq!(o.composers(), 0);
    assert!(o.pressed("Check this"));
}

#[test]
fn a_comment_on_a_rule_opens_its_composer_beside_the_rule() {
    let source = "A paragraph.\n\n---\n\nAfter.\n\n---\n";
    let mut o = open("rule.md", source);
    click_text(&mut o, "A paragraph");
    let composer_top = |o: &mut Session, block: &str| {
        assert!(o.query_by_label_contains(block).is_some(), "on {block}");
        press(o, Key::C);
        assert_eq!(o.composers(), 1, "c on {block} opens a composer");
        let top = o.composer().rect().top();
        press(o, Key::Escape);
        press(o, Key::J);
        top
    };
    let before = composer_top(&mut o, "Block 1 of 4");
    let rule = composer_top(&mut o, "Block 2 of 4");
    let after = composer_top(&mut o, "Block 3 of 4");
    let closing = composer_top(&mut o, "Block 4 of 4");
    assert!(
        before < rule && rule < after,
        "the rule's composer is between its neighbors'"
    );
    assert!(
        closing > after,
        "the closing rule's composer is below the block before it"
    );
}

#[test]
fn a_comment_on_an_image_opens_its_composer_and_its_card_sits_beside_it() {
    let fixture = Fixture::new();
    image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]))
        .save(fixture.dir.path().join("chart.png"))
        .unwrap();
    let diagram = "```mermaid\nflowchart LR\n  accTitle: Flow\n  A --> B\n```\n";
    let source = format!("Intro.\n\n![Chart](chart.png)\n\n{diagram}");
    let mut o = fixture.open("image.md", &source);
    click_text(&mut o, "Intro");
    for block in ["Block 2 of 4", "Block 3 of 4", "Block 4 of 4"] {
        press(&mut o, Key::J);
        assert!(o.query_by_label_contains(block).is_some(), "on {block}");
        press(&mut o, Key::C);
        assert_eq!(o.composers(), 1, "c on {block} opens a composer");
        press(&mut o, Key::Escape);
    }
    // A diagram is one block: its comment follows the fence.
    comment(&mut o, "Name the nodes.");
    assert!(
        o.file()
            .contains(&format!("{diagram}\n{{>>Name the nodes.<<}}")),
        "{}",
        o.file()
    );
    let flow = o.get_by_role_and_label(Role::Image, "Flow").rect();
    let card = o.card_rect("Name the nodes.");
    assert!(
        card.top() >= flow.top() && card.top() < flow.bottom(),
        "the card {card:?} sits beside the diagram {flow:?}"
    );
    press(&mut o, Key::K);
    comment(&mut o, "Label the axes.");
    let image = o.get_by_role_and_label(Role::Image, "Chart").rect();
    let flow = o.get_by_role_and_label(Role::Image, "Flow").rect();
    let card = o.card_rect("Label the axes.");
    assert!(
        card.top() >= image.top() && card.top() < flow.top(),
        "the card {card:?} sits beside the image {image:?}, above the diagram {flow:?}"
    );
}

#[test]
fn add_document_comment_again_returns_to_the_half_written_draft() {
    let source = "# Draft\n\nA passage.\n";
    let mut o = open("doc.md", source);
    click(&mut o, Role::Button, "Add document comment");
    assert!(
        o.composer().is_focused(),
        "precondition: the composer opened"
    );
    type_text(&mut o, "Half-written");
    click(&mut o, Role::Button, "Add document comment");
    let composers = o.composers();
    let value = (composers == 1).then(|| o.composer().value()).flatten();
    let file = o.file();
    assert_eq!(
        (composers, value.as_deref()),
        (1, Some("Half-written")),
        "the half-written draft stays in its composer (file now {file:?})"
    );
    o.assert_unwritten(source);
}

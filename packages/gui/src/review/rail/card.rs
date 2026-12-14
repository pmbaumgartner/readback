//! One rail card: a thread's comments, suggestion decisions, and the composers that
//! edit wording, reply to, edit or start a thread.
use super::composer::draft_editor;
use crate::{
    icons::Icon,
    review::{
        Active,
        action::Action,
        decision_button,
        draft::{Draft, Target},
    },
    theme::{
        AVATAR, AVATAR_ICON, CONTROL_SM, Palette, RAIL_WIDTH, Tone, inside, margin, space, stroke,
        text, weight,
    },
    ui::{self, Button, Variant},
};
use egui::{
    Id, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    vec2,
};
use readback_core::{
    Markup, ReviewDocument, ReviewId, SuggestionDecision, SuggestionKind, WaitsOn, is_agent_handle,
    is_question, mark_question,
};
use std::collections::HashMap;

/// A suggestion's quoted text is cut after this many characters.
const QUOTE_LIMIT: usize = 140;
/// Who a thread waits on, as the card's heading names it.
const WAITING_ON_YOU: &str = "Waiting on you";
const WAITING_ON_AGENT: &str = "Waiting on agent";
/// The tag on a question comment, shown in place of its marker.
const QUESTION: &str = "Question";
/// What a card says for a comment or a suggestion with no text.
const EMPTY_COMMENT: &str = "Empty comment";
const ADDED_TEXT: &str = "Added text";
const DELETED_TEXT: &str = "Deleted text";
const ORIGINAL_TEXT: &str = "Original text";
const CHANGED_TEXT: &str = "Changed text";

/// What a card shows besides its thread.
pub(super) struct CardView<'a> {
    pub parsed: &'a ReviewDocument,
    pub item: usize,
    pub hovered: bool,
    /// The row whose comment is selected, when the card is.
    pub pressed_row: Option<usize>,
    /// Where the anchor is, when the card sits away from it.
    pub hint: Option<&'static str>,
}

/// Where a card reports what the reviewer did and which widgets it drew.
pub(super) struct Out<'a> {
    pub actions: &'a mut Vec<Action>,
    /// The card row each widget belongs to.
    pub widgets: &'a mut HashMap<Id, Active>,
    /// The open draft's field and controls.
    pub composer: &'a mut Vec<Id>,
    /// The widgets drawn last frame, for keyboard focus within a row.
    pub last: &'a HashMap<Id, Active>,
}

/// A comment row of a card as it is drawn: every control it adds belongs to the row, so
/// keyboard focus on any of them previews the thread, reveals the row's tools and lets r
/// reply.
struct RowScope<'o, 'a> {
    out: &'o mut Out<'a>,
    row: Active,
    /// The id of the row's item, which its actions name.
    item: ReviewId,
}

impl RowScope<'_, '_> {
    fn add(&mut self, response: Response) -> Response {
        self.out.widgets.insert(response.id, self.row);
        response
    }

    fn push(&mut self, action: Action) {
        self.out.actions.push(action);
    }

    /// Whether keyboard focus is on one of the row's controls, as drawn last frame.
    fn focus_within(&self, ui: &Ui) -> bool {
        ui.memory(|m| m.focused())
            .is_some_and(|f| self.out.last.get(&f) == Some(&self.row))
    }
}

impl CardView<'_> {
    fn selected(&self) -> bool {
        self.pressed_row.is_some()
    }
}

/// One comment of a card: a thread comment, or a suggestion itself.
struct Row<'a> {
    /// The comment id, or the item id for a suggestion.
    id: ReviewId,
    handle: Option<&'a str>,
    content: Content<'a>,
    root: bool,
}

enum Content<'a> {
    Comment(&'a str),
    Suggestion(&'a SuggestionKind),
}

/// An icon tool on a comment's heading line.
#[derive(Clone, Copy)]
enum Tool {
    Locate,
    Reply,
    Edit,
    Delete,
    Resolve,
}

impl Tool {
    fn look(self) -> (Icon, &'static str) {
        match self {
            Tool::Locate => (Icon::Locate, "Show in document"),
            Tool::Reply => (Icon::Reply, "Reply (r)"),
            Tool::Edit => (Icon::Pencil, "Edit"),
            Tool::Delete => (Icon::Trash2, "Delete"),
            Tool::Resolve => (Icon::CircleCheck, "Resolve thread"),
        }
    }

    /// What the tool asks for on a row of `item`'s card showing `comment`, from its own
    /// widget `trigger`. Resolving a thread deletes its first comment, and the thread
    /// with it.
    fn action(self, item: ReviewId, comment: ReviewId, trigger: Id) -> Action {
        match self {
            Tool::Locate => Action::Locate { item },
            Tool::Reply => Action::Reply { item },
            Tool::Edit => Action::Edit { comment },
            Tool::Delete | Tool::Resolve => Action::Delete { comment, trigger },
        }
    }
}

/// What a suggestion proposes, in a few words: its accessible name.
fn suggestion_preview(change: &SuggestionKind) -> String {
    match change {
        SuggestionKind::Addition { text } => or(text.trim(), ADDED_TEXT),
        SuggestionKind::Deletion { text } => or(text.trim(), DELETED_TEXT),
        SuggestionKind::Substitution {
            original_text,
            replacement_text,
        } => {
            let (old, new) = (original_text.trim(), replacement_text.trim());
            if !old.is_empty() && !new.is_empty() {
                format!("{old} -> {new}")
            } else {
                or(old, &or(new, CHANGED_TEXT))
            }
        }
    }
}

fn or(text: &str, fallback: &str) -> String {
    if text.is_empty() { fallback } else { text }.to_owned()
}

/// A comment's text as its card shows it, without a question's marker, which its Question
/// tag stands in for; or what an empty one says, in italics (true).
fn comment_text(content: &str) -> (String, bool) {
    let text = mark_question(content, false);
    if text.trim().is_empty() {
        (EMPTY_COMMENT.to_owned(), true)
    } else {
        (text, false)
    }
}

/// A suggestion's text, quoted and cut when long.
fn quote(text: &str, fallback: &str) -> String {
    let text = or(text.trim(), fallback);
    match text.char_indices().nth(QUOTE_LIMIT) {
        Some((cut, _)) => format!("\"{}...\"", &text[..cut]),
        None => format!("\"{text}\""),
    }
}

/// The author's square: a person, or a bot for an agent.
fn avatar(ui: &mut Ui, agent: bool) {
    let p = Palette::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(AVATAR, AVATAR + space::S1), Sense::hover());
    let r = Rect::from_min_size(rect.min + vec2(0.0, space::S1), Vec2::splat(AVATAR));
    let (edge, ink) = if agent {
        let tone = p.tone(Tone::Agent);
        (tone.tone, tone.ink)
    } else {
        (p.border, p.text_secondary)
    };
    ui.painter().rect(
        r,
        0.0,
        p.surface,
        Stroke::new(stroke::HAIRLINE, edge),
        StrokeKind::Inside,
    );
    let icon = if agent { Icon::Bot } else { Icon::User };
    icon.paint(ui, r.center(), AVATAR_ICON, ink);
}

/// The heading line: the author, then who the thread waits on, on its first comment,
/// and whether the comment is a question.
fn heading(
    ui: &mut Ui,
    author: &str,
    waiting: Option<WaitsOn>,
    question: bool,
    reserve: f32,
) -> Rect {
    let p = Palette::current(ui.ctx());
    let width = ui.available_width() - reserve;
    // Wraps, so tags stay clear of the tools beside a long author.
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(CONTROL_SM);
        ui.set_max_width(width);
        ui.spacing_mut().item_spacing.x = space::S3;
        ui::Text::of(author, text::SM, weight::SEMIBOLD, p.text)
            .wrap(width)
            .show(ui);
        if let Some(waiting) = waiting {
            let (label, tone) = match waiting {
                WaitsOn::Reviewer => (WAITING_ON_YOU, Tone::Comment),
                WaitsOn::Agent => (WAITING_ON_AGENT, Tone::Agent),
            };
            let tag = ui::tag(ui, label, Some(tone));
            let tip = match waiting {
                WaitsOn::Reviewer => "Review this thread or reply to the agent.",
                WaitsOn::Agent => "This thread is included in Send feedback.",
            };
            ui::tooltip(tag, tip);
        }
        if question {
            ui::tag(ui, QUESTION, None);
        }
    })
    .response
    .rect
}

/// A card's frame: the selected card takes the strong edge, a previewed one the subtle fill.
fn frame(ui: &mut Ui, selected: bool, hovered: bool, content: impl FnOnce(&mut Ui)) -> Rect {
    let p = Palette::current(ui.ctx());
    let (fill, edge) = if selected {
        (p.surface, p.border_strong)
    } else if hovered {
        (p.surface_subtle, p.border)
    } else {
        (p.surface, p.border_muted)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(stroke::HAIRLINE, edge))
        .inner_margin(margin(space::S5, space::S4))
        .show(ui, |ui| {
            ui.set_width(inside(RAIL_WIDTH, space::S5));
            ui.spacing_mut().item_spacing.y = space::S3;
            ui.style_mut().interaction.selectable_labels = false;
            content(ui);
        })
        .response
        .rect
}

/// The new thread's card.
pub(super) fn new_comment(ui: &mut Ui, draft: &mut Draft, out: &mut Out<'_>) -> Rect {
    frame(ui, true, false, |ui| {
        // Only a saved thread waits on anyone; a composer has none yet.
        let id = Id::NULL.with("rail-new-comment");
        out.actions.extend(composer_row(
            ui,
            (None, None),
            (id, &mut *out.composer),
            draft,
            "Add your comment",
        ));
    })
}

/// A draft's editor, `id`, beside its author's avatar, under their heading (`author` and
/// who the thread waits on); the reviewer's choice to save or cancel. Its widgets go in
/// `composer`.
fn composer_row(
    ui: &mut Ui,
    (author, waiting): (Option<&str>, Option<WaitsOn>),
    (id, composer): (Id, &mut Vec<Id>),
    draft: &mut Draft,
    placeholder: &'static str,
) -> Option<Action> {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S3;
        avatar(ui, author.is_some_and(is_agent_handle));
        ui.vertical(|ui| {
            heading(ui, author.unwrap_or("Me"), waiting, false, 0.0);
            draft_editor(ui, id, draft, placeholder, composer)
        })
        .inner
    })
    .inner
}

/// A saved thread's card, with a reply draft after its comments when one is open.
pub(super) fn card(
    ui: &mut Ui,
    view: &CardView<'_>,
    draft: &mut Option<Draft>,
    out: &mut Out<'_>,
) -> Rect {
    let p = Palette::current(ui.ctx());
    let item = &view.parsed.items[view.item];
    let mut rows = vec![];
    if let Markup::Suggestion {
        change,
        suggestion_author,
    } = &item.markup
    {
        rows.push(Row {
            id: item.id(),
            handle: suggestion_author.as_deref(),
            content: Content::Suggestion(change),
            root: true,
        });
    }
    let suggestion = !rows.is_empty();
    for (k, (c, id)) in item.thread.iter().zip(item.comment_ids()).enumerate() {
        rows.push(Row {
            id,
            handle: c.handle.as_deref(),
            content: Content::Comment(&c.content),
            root: k == 0 && !suggestion,
        });
    }
    frame(ui, view.selected(), view.hovered, |ui| {
        if let Some(hint) = view.hint {
            ui::Text::of(hint, text::SM, weight::REGULAR, p.text_muted).show(ui);
        }
        for (index, row) in rows.iter().enumerate() {
            ui.push_id(row.id, |ui| {
                if let Content::Suggestion(change) = row.content
                    && let Some(d) = draft
                        .as_mut()
                        .filter(|d| d.target == Target::Wording(row.id))
                {
                    suggestion_text(ui, change);
                    let id = ui.scope_id().with("wording");
                    out.actions
                        .extend(draft_editor(ui, id, d, "Replacement text", out.composer));
                    return;
                }
                let editing = draft.as_mut().filter(|d| d.target == Target::Edit(row.id));
                let line = RowLine {
                    view,
                    index,
                    waiting: row.root.then_some(item.waits_on),
                };
                match editing {
                    Some(d) => edit_row(ui, row, &line, d, out),
                    None => comment_row(ui, row, &line, out),
                }
            });
        }
        if let Some(d) = draft
            .as_mut()
            .filter(|d| d.target == Target::Reply(item.id()))
        {
            let id = Id::NULL.with(("rail-reply", item.id()));
            out.actions.extend(composer_row(
                ui,
                (None, None),
                (id, &mut *out.composer),
                d,
                "Write a reply",
            ));
        }
    })
}

/// What a row needs from its card.
struct RowLine<'a> {
    view: &'a CardView<'a>,
    index: usize,
    waiting: Option<WaitsOn>,
}

/// A comment being edited: its heading over a composer.
fn edit_row(ui: &mut Ui, row: &Row<'_>, line: &RowLine<'_>, draft: &mut Draft, out: &mut Out<'_>) {
    let placeholder = if row.root {
        "Add your comment"
    } else {
        "Write a reply"
    };
    let heading = (row.handle, line.waiting);
    let id = Id::NULL.with(("rail-edit", row.id));
    out.actions.extend(composer_row(
        ui,
        heading,
        (id, &mut *out.composer),
        draft,
        placeholder,
    ));
}

/// A saved comment: a button selecting it over its heading and text, decisions that
/// stay visible, and conversation tools that appear with the pointer, focus or selection.
fn comment_row(ui: &mut Ui, row: &Row<'_>, line: &RowLine<'_>, out: &mut Out<'_>) {
    let view = line.view;
    let mut scope = RowScope {
        out,
        row: Active {
            item: view.item,
            row: line.index,
        },
        item: view.parsed.items[view.item].id(),
    };
    let (conversation, decisions): (&[Tool], &[Tool]) = match row.content {
        Content::Suggestion(..) => (&[Tool::Locate], &[]),
        Content::Comment(_) if row.root => (&[Tool::Reply, Tool::Edit], &[Tool::Resolve]),
        Content::Comment(_) => (&[Tool::Reply, Tool::Edit, Tool::Delete], &[]),
    };
    // The tools need the same space before hover, or they obscure the author
    // and status or move the card under the pointer.
    let reserve = (decisions.len() + conversation.len()) as f32 * CONTROL_SM + space::S2;
    let (row_rect, select_rect) = row_body(ui, row, line, reserve, &mut scope);
    // The select button sits over the heading and text; the tools sit over it.
    let select_rect = select_rect.with_max_x(ui.max_rect().right());
    row_select_overlay(ui, row, line, select_rect, &mut scope);
    // The card preview starts one frame ahead of its hover tools. This keeps
    // a press that entered the row from activating an unseen tool.
    let revealed = view.selected()
        || (view.hovered && ui.rect_contains_pointer(row_rect.union(select_rect)))
        || scope.focus_within(ui);
    let tools = RowTools {
        conversation,
        decisions,
        top: select_rect.top(),
        revealed,
    };
    row_tools(ui, row, &tools, &mut scope);
}

/// A row's avatar, heading and text, and a suggestion's Accept and Reject under it; the
/// row's rect and its heading and text's. `reserve` keeps the heading clear of the
/// tools drawn over its end.
fn row_body(
    ui: &mut Ui,
    row: &Row<'_>,
    line: &RowLine<'_>,
    reserve: f32,
    scope: &mut RowScope<'_, '_>,
) -> (Rect, Rect) {
    let p = Palette::current(ui.ctx());
    let mut select_rect = Rect::NOTHING;
    let row_rect = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S3;
            avatar(ui, row.handle.is_some_and(is_agent_handle));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S1;
                let question = matches!(row.content, Content::Comment(c) if is_question(c));
                let head = heading(
                    ui,
                    row.handle.unwrap_or("Me"),
                    line.waiting,
                    question,
                    reserve,
                );
                let body = match row.content {
                    Content::Comment(c) => {
                        let (body, italic) = comment_text(c);
                        let line = ui::Text::new(text::MD);
                        let line = if italic {
                            line.italic(&body, weight::REGULAR, p.text_secondary)
                        } else {
                            line.span(&body, weight::REGULAR, p.text)
                        };
                        line.wrap(ui.available_width()).show(ui)
                    }
                    Content::Suggestion(change) => suggestion_text(ui, change),
                };
                select_rect = head.union(body.rect);
                if let Content::Suggestion(..) = row.content {
                    ui.add_space(space::S2);
                    suggestion_actions(ui, scope);
                }
            });
        })
        .response
        .rect;
    (row_rect, select_rect)
}

/// The second row lets the reviewer change the wording or ask the agent to revise it.
fn suggestion_actions(ui: &mut Ui, scope: &mut RowScope<'_, '_>) {
    let item = scope.item;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        for (decision, name) in [
            (SuggestionDecision::Accept, "Accept suggestion"),
            (SuggestionDecision::Reject, "Reject suggestion"),
        ] {
            let button = decision_button(decision).name(name).small();
            if scope.add(ui.add(button)).clicked() {
                scope.push(Action::Decide { item, decision });
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        let edit = scope.add(
            ui.add(
                Button::new("Accept with edits")
                    .variant(Variant::Ghost)
                    .small(),
            ),
        );
        if ui::tooltip(edit, "Edit the proposed wording before accepting").clicked() {
            scope.push(Action::AcceptWithEdits { item });
        }
        let revise = scope.add(
            ui.add(
                Button::new("Request revision")
                    .variant(Variant::Ghost)
                    .small(),
            ),
        );
        if ui::tooltip(revise, "Reply and leave the suggestion open (r)").clicked() {
            scope.push(Action::Reply { item });
        }
    });
}

/// The invisible button over a row's heading and text that selects the row.
fn row_select_overlay(
    ui: &mut Ui,
    row: &Row<'_>,
    line: &RowLine<'_>,
    rect: Rect,
    scope: &mut RowScope<'_, '_>,
) {
    let view = line.view;
    let content = match row.content {
        Content::Comment(c) => comment_text(c).0,
        Content::Suggestion(change) => suggestion_preview(change),
    };
    let name = format!("Select comment: {content}");
    let pressed = view.pressed_row == Some(line.index);
    let select = scope.add(ui.interact(rect, ui.scope_id().with("select"), Sense::click()));
    select.widget_info(|| WidgetInfo::selected(Role::Button, true, pressed, &name));
    if view.hovered {
        ui.ctx().accesskit_node_builder(select.id, |node| {
            node.set_description("Its passage is highlighted");
        });
    }
    ui::focus_ring(ui, &select);
    if select.clicked() {
        scope.push(Action::Select {
            item: scope.item,
            row: line.index,
        });
    }
}

/// A row's icon tools and where they go: from `top`, along the right of its heading line.
struct RowTools<'t> {
    conversation: &'t [Tool],
    decisions: &'t [Tool],
    top: f32,
    /// Whether the conversation tools show, as the pointer, focus or selection reveal them.
    revealed: bool,
}

/// A row's decisions, always shown, then its conversation tools, while revealed.
fn row_tools(ui: &mut Ui, row: &Row<'_>, tools: &RowTools<'_>, scope: &mut RowScope<'_, '_>) {
    let right = ui.max_rect().right();
    let tool_rect = |slot: usize| {
        Rect::from_min_size(
            pos2(right - (slot + 1) as f32 * CONTROL_SM, tools.top),
            Vec2::splat(CONTROL_SM),
        )
    };
    let all = tools
        .decisions
        .iter()
        .map(|t| (t, true))
        .chain(tools.conversation.iter().rev().map(|t| (t, false)));
    for (slot, (tool, decision)) in all.enumerate() {
        if !decision && !tools.revealed {
            continue;
        }
        // A child Ui keeps the tools out of the row's layout.
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("tool", slot))
                .max_rect(tool_rect(slot)),
        );
        let (icon, name) = tool.look();
        let response = scope.add(
            child
                .add(Button::icon_only(icon, name).small())
                .on_hover_text(name),
        );
        if response.clicked() {
            scope.push(tool.action(scope.item, row.id, response.id));
        }
    }
}

/// "Insert:", "Delete:" or "Replace: ... with ...", over the suggestion's quoted text.
fn suggestion_text(ui: &mut Ui, change: &SuggestionKind) -> Response {
    let p = Palette::current(ui.ctx());
    let (op, ink, quiet) = (p.text, p.text_secondary, p.text_muted);
    let opening = |verb: &str, quoted: &str| {
        ui::Text::new(text::MD)
            .span(verb, weight::SEMIBOLD, op)
            .span(" ", weight::REGULAR, ink)
            .italic(quoted, weight::REGULAR, ink)
    };
    let line = match change {
        SuggestionKind::Addition { text } => opening("Insert:", &quote(text, ADDED_TEXT)),
        SuggestionKind::Deletion { text } => opening("Delete:", &quote(text, DELETED_TEXT)),
        SuggestionKind::Substitution {
            original_text,
            replacement_text,
        } => opening("Replace:", &quote(original_text, ORIGINAL_TEXT))
            .span(" ", weight::REGULAR, ink)
            .span("with", weight::REGULAR, quiet)
            .span(" ", weight::REGULAR, ink)
            .italic(&quote(replacement_text, CHANGED_TEXT), weight::REGULAR, ink),
    };
    line.wrap(ui.available_width()).show(ui)
}

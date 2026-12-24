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
        layout::{NoteQuote, QUOTE_LIMIT},
    },
    theme::{
        AVATAR, AVATAR_ICON, CONTROL_SM, Palette, RAIL_WIDTH, Tone, inside, margin, radius, space,
        stroke, text, weight,
    },
    ui::{self, Button, Variant},
};
use egui::{Id, Rect, Response, Role, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};
use readback_core::{
    Comparison, ComparisonKind, Markup, ReviewDocument, ReviewId, SuggestionDecision,
    SuggestionKind, WaitsOn, is_agent_handle, is_question, mark_question,
};
use std::collections::HashMap;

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChangeView {
    Short,
    Preview,
    Full,
}

/// What a card shows besides its thread.
pub(super) struct CardView<'a> {
    pub approved: bool,
    pub focus_question: bool,
    pub change: ChangeView,
    pub parsed: &'a ReviewDocument,
    pub comparison: Option<&'a Comparison>,
    pub quote: Option<&'a NoteQuote>,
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

/// Named reviewers get an initial. Keep the agent and anonymous author icons distinct.
fn avatar(ui: &mut Ui, handle: Option<&str>) {
    let p = Palette::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(AVATAR, AVATAR + space::S1), Sense::hover());
    let r = Rect::from_min_size(rect.min + vec2(0.0, space::S1), Vec2::splat(AVATAR));
    if let Some(initial) = handle
        .filter(|h| !is_agent_handle(h))
        .and_then(|h| h.trim_start_matches('@').chars().next())
    {
        let tone = p.tone(Tone::Info);
        let initial = initial.to_uppercase().to_string();
        let g = ui::Text::of(&initial, text::SM, weight::SEMIBOLD, tone.ink).galley(ui);
        ui.painter()
            .circle_filled(r.center(), AVATAR / 2.0, tone.tint);
        ui.painter()
            .galley(r.center() - g.size() / 2.0, g, tone.ink);
        return;
    }
    let (icon, fill, ink) = if handle.is_some_and(is_agent_handle) {
        let tone = p.tone(Tone::Agent);
        (Icon::Bot, tone.tint, tone.ink)
    } else {
        (Icon::User, p.surface_subtle, p.text_secondary)
    };
    ui.painter().rect_filled(r, radius::PANEL, fill);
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
        ui::Text::of(author, text::MD, weight::SEMIBOLD, p.text)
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

/// The selected card keeps its accent edge while another card previews on hover.
fn frame(ui: &mut Ui, selected: bool, hovered: bool, content: impl FnOnce(&mut Ui)) -> Rect {
    let p = Palette::current(ui.ctx());
    let (fill, edge) = if selected {
        (p.raised, p.focus.gamma_multiply(0.72))
    } else if hovered {
        (p.raised, p.border)
    } else {
        (p.surface, egui::Color32::TRANSPARENT)
    };
    let rect = egui::Frame::new()
        .fill(fill)
        .corner_radius(radius::NOTE)
        .stroke(Stroke::new(stroke::HAIRLINE, edge))
        .inner_margin(margin(space::S5, space::S5))
        .show(ui, |ui| {
            ui.set_width(inside(RAIL_WIDTH, space::S5));
            ui.spacing_mut().item_spacing.y = space::S4;
            ui.style_mut().interaction.selectable_labels = false;
            content(ui);
        })
        .response
        .rect;
    if !selected && !hovered {
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            (stroke::HAIRLINE, p.border_muted),
        );
    }
    rect
}

/// A draft's target or the passage quoted by a saved block thread.
fn passage(ui: &mut Ui, label: &str) {
    let p = Palette::current(ui.ctx());
    ui.horizontal(|ui| {
        ui.set_height(CONTROL_SM);
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, CONTROL_SM - space::S2), Sense::hover());
        ui.painter()
            .rect_filled(bar, radius::MARK, p.tone(Tone::Comment).tone);
        ui::Text::of(label, text::LG, weight::MEDIUM, p.text_secondary)
            .truncate(ui.available_width())
            .show(ui);
    });
}

/// The new thread's card.
pub(super) fn new_comment(ui: &mut Ui, label: &str, draft: &mut Draft, out: &mut Out<'_>) -> Rect {
    frame(ui, true, false, |ui| {
        passage(ui, label);
        let id = ui.scope_id().with("rail-new-comment");
        out.actions.extend(draft_editor(
            ui,
            id,
            draft,
            "Add your comment",
            out.composer,
        ));
    })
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
    // A suggestion and its author's explanation share a heading. Keep the two
    // selection targets and the explanation's editing tools independent.
    let joined = suggestion
        && rows[0].handle.is_some()
        && rows.get(1).is_some_and(|row| {
            row.handle == rows[0].handle
                && matches!(row.content, Content::Comment(c) if !is_question(c))
                && !draft.as_ref().is_some_and(|d| {
                    d.target == Target::Edit(row.id) || d.target == Target::Wording(item.id())
                })
        });
    frame(ui, view.selected(), view.hovered, |ui| {
        let mut previous = None;
        for (index, row) in rows.iter().enumerate() {
            ui.push_id(row.id, |ui| {
                if let Content::Suggestion(change) = row.content
                    && let Some(d) = draft
                        .as_mut()
                        .filter(|d| d.target == Target::Wording(row.id))
                {
                    previous = None;
                    suggestion_text(ui, change, view.comparison, view.change);
                    let id = ui.scope_id().with("wording");
                    out.actions
                        .extend(draft_editor(ui, id, d, "Replacement text", out.composer));
                    return;
                }
                let editing = draft.as_mut().filter(|d| d.target == Target::Edit(row.id));
                let line = RowLine {
                    view,
                    index,
                    waiting: (row.root && !view.approved).then_some(item.waits_on),
                    continuation: joined && index == 1,
                    decisions: suggestion && index == usize::from(joined),
                };
                match editing {
                    Some(d) => {
                        previous = None;
                        edit_row(ui, row, &line, d, out);
                    }
                    None if line.continuation => comment_row(ui, row, &line, out),
                    None => {
                        let top = ui.cursor().min + vec2(AVATAR / 2.0, space::S1);
                        if let Some(y) = previous {
                            ui.painter().vline(
                                top.x,
                                y..=top.y - space::S2,
                                (stroke::HAIRLINE, p.border_muted),
                            );
                        }
                        previous = Some(top.y + AVATAR + space::S2);
                        comment_row(ui, row, &line, out);
                    }
                }
            });
        }
        if let Some(d) = draft
            .as_mut()
            .filter(|d| d.target == Target::Reply(item.id()))
        {
            let id = ui.scope_id().with(("rail-reply", item.id()));
            ui::rule(ui, ui.available_width(), p.border_muted);
            out.actions
                .extend(draft_editor(ui, id, d, "Write a reply", out.composer));
        }
        if let Some(hint) = view.hint {
            ui::Text::of(hint, text::SM, weight::REGULAR, p.text_muted).show(ui);
        }
    })
}

/// What a row needs from its card.
struct RowLine<'a> {
    view: &'a CardView<'a>,
    index: usize,
    waiting: Option<WaitsOn>,
    continuation: bool,
    decisions: bool,
}

/// A comment being edited: its heading over a composer.
fn edit_row(ui: &mut Ui, row: &Row<'_>, line: &RowLine<'_>, draft: &mut Draft, out: &mut Out<'_>) {
    let placeholder = if row.root {
        "Add your comment"
    } else {
        "Write a reply"
    };
    heading(ui, row.handle.unwrap_or("Me"), line.waiting, false, 0.0);
    let id = ui.scope_id().with(("rail-edit", row.id));
    out.actions
        .extend(draft_editor(ui, id, draft, placeholder, out.composer));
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
            ui.spacing_mut().item_spacing.x = space::S4;
            if line.continuation {
                ui.add_space(AVATAR + space::S4);
            } else {
                avatar(ui, row.handle);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S1;
                let question = matches!(row.content, Content::Comment(c) if is_question(c));
                let head = if line.continuation {
                    Rect::from_min_size(ui.cursor().min, vec2(0.0, CONTROL_SM))
                } else {
                    heading(
                        ui,
                        row.handle.unwrap_or("Me"),
                        line.waiting,
                        question,
                        reserve,
                    )
                };
                let body = match row.content {
                    Content::Comment(c) => {
                        let c = if let Some(quote) = line.view.quote.filter(|_| row.root) {
                            passage(ui, &quote.label);
                            &quote.body
                        } else {
                            c
                        };
                        let (body, italic) = comment_text(c);
                        let width =
                            ui.available_width() - if line.continuation { reserve } else { 0.0 };
                        let text = ui::Text::new(text::LG).leading(crate::theme::leading::NORMAL);
                        let text = if italic {
                            text.italic(&body, weight::REGULAR, p.text_secondary)
                        } else {
                            text.span(&body, weight::REGULAR, p.text)
                        };
                        text.wrap(width).show(ui)
                    }
                    Content::Suggestion(change) => {
                        suggestion_text(ui, change, line.view.comparison, line.view.change)
                    }
                };
                select_rect = head.union(body.rect);
                if line.decisions {
                    ui.add_space(space::S2);
                    suggestion_actions(ui, scope, line.view.change);
                }
            });
        })
        .response
        .rect;
    (row_rect, select_rect)
}

/// Keep the disclosure first in both states. Expanding must not put a decision
/// under the pointer or transfer the disclosure's keyboard focus to Accept.
fn suggestion_actions(ui: &mut Ui, scope: &mut RowScope<'_, '_>, change: ChangeView) {
    let item = scope.item;
    if change != ChangeView::Short {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            let full = change == ChangeView::Full;
            let (label, icon) = if full {
                ("Show less", Icon::ChevronUp)
            } else {
                ("Show full change", Icon::ChevronDown)
            };
            let button = Button::new(label)
                .icon(icon)
                .small()
                .reserve(&["Show full change", "Show less"]);
            let toggle = scope.add(ui.add(button));
            ui.ctx()
                .accesskit_node_builder(toggle.id, |node| node.set_expanded(full));
            if toggle.clicked() {
                scope.push(Action::ShowChange { item, full: !full });
            }
            request_revision(ui, scope);
        });
    }
    if change == ChangeView::Preview {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        for (decision, name) in [
            (SuggestionDecision::Accept, "Accept suggestion"),
            (SuggestionDecision::Reject, "Reject suggestion"),
        ] {
            let button = decision_button(decision).name(name).small();
            let response = scope.add(ui.add(button));
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            // A short viewport can move this row under a double-click on the disclosure.
            let repeated = response.double_clicked() || response.triple_clicked();
            if response.clicked() && !(change == ChangeView::Full && repeated) {
                scope.push(Action::Decide { item, decision });
            }
        }
        if change == ChangeView::Full {
            edit_wording(ui, scope);
        }
    });
    if change == ChangeView::Short {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            edit_wording(ui, scope);
            request_revision(ui, scope);
        });
    }
}

fn edit_wording(ui: &mut Ui, scope: &mut RowScope<'_, '_>) {
    let button = Button::new("Accept with edits")
        .variant(Variant::Ghost)
        .small();
    let edit = scope.add(ui.add(button));
    if ui::tooltip(edit, "Edit the proposed wording before accepting").clicked() {
        scope.push(Action::AcceptWithEdits { item: scope.item });
    }
}

fn request_revision(ui: &mut Ui, scope: &mut RowScope<'_, '_>) {
    let button = Button::new("Request revision")
        .variant(Variant::Ghost)
        .small();
    let revise = scope.add(ui.add(button));
    if ui::tooltip(revise, "Reply and leave the suggestion open (r)").clicked() {
        scope.push(Action::Reply { item: scope.item });
    }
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
    if pressed && view.focus_question {
        ui::focus_after_overlay(ui.ctx(), select.id);
        let height = rect.height().min(ui.clip_rect().height() - space::S7);
        ui.scroll_to_rect_animation(
            rect.with_max_y(rect.top() + height),
            Some(egui::Align::Center),
            egui::style::ScrollAnimation::none(),
        );
    }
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
        let button = child.add(Button::icon_only(icon, name).small());
        let response = scope.add(ui::tooltip(button, name));
        if response.clicked() {
            scope.push(tool.action(scope.item, row.id, response.id));
        }
    }
}

/// Match the inline change while keeping the operation legible without color.
fn suggestion_text(
    ui: &mut Ui,
    change: &SuggestionKind,
    comparison: Option<&Comparison>,
    view: ChangeView,
) -> Response {
    let p = Palette::current(ui.ctx());
    let start = ui::Text::new(text::LG).leading(crate::theme::leading::NORMAL);
    let quote = |text: &str, fallback: &str| {
        if view == ChangeView::Full {
            return or(text, fallback);
        }
        let text = text.trim();
        match text.char_indices().nth(QUOTE_LIMIT) {
            Some((cut, _)) => format!("{}…", &text[..cut]),
            None => or(text, fallback),
        }
    };
    let line = match change {
        SuggestionKind::Addition { text } => start
            .span("Insert:  ", weight::REGULAR, p.text_secondary)
            .change(&quote(text, ADDED_TEXT), false, p),
        SuggestionKind::Deletion { text } => start
            .span("Delete:  ", weight::REGULAR, p.text_secondary)
            .change(&quote(text, DELETED_TEXT), true, p),
        SuggestionKind::Substitution {
            original_text,
            replacement_text,
        } if view == ChangeView::Full => start
            .span("Original:  ", weight::REGULAR, p.text_secondary)
            .change(original_text, true, p)
            .span("\nReplacement:  ", weight::REGULAR, p.text_secondary)
            .change(replacement_text, false, p),
        SuggestionKind::Substitution { .. }
            if let Some(diff) = comparison
                && diff.kind == ComparisonKind::Phrases =>
        {
            let mut line = start;
            for (i, edit) in diff.edits.iter().enumerate() {
                if i > 0 {
                    line = line.span("\n", weight::REGULAR, p.text_secondary);
                }
                if !edit.removed.is_empty() {
                    line = line.change(&quote(&edit.removed, ORIGINAL_TEXT), true, p);
                }
                if !edit.removed.is_empty() && !edit.added.is_empty() {
                    line = line.span("  →  ", weight::REGULAR, p.text_secondary);
                }
                if !edit.added.is_empty() {
                    line = line.change(&quote(&edit.added, CHANGED_TEXT), false, p);
                }
            }
            line
        }
        SuggestionKind::Substitution {
            original_text,
            replacement_text,
        } => start
            .change(&quote(original_text, ORIGINAL_TEXT), true, p)
            .span("  →  ", weight::REGULAR, p.text_secondary)
            .change(&quote(replacement_text, CHANGED_TEXT), false, p),
    };
    line.wrap(ui.available_width()).show(ui)
}

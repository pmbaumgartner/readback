//! Shared composer field UI (text box, shortcut hint, Save/Cancel and the Question toggle)
//! used by new-comment, reply, and edit composers in the rail.
use crate::{
    bindings::{SAVE_COMMENT, label},
    review::{
        action::Action,
        draft::{Draft, DraftFeedback, Target},
    },
    theme::{CONTROL, FontKind, Palette, face, leading, margin, space, text, weight},
    ui::{self, Button, Variant},
};
use egui::{Id, TextEdit, Ui};
use readback_core::{is_question, mark_question};

/// The toggle that marks a draft as a question, and its tooltip.
const QUESTION: &str = "Question";
const QUESTION_TIP: &str = "Ask for a reply without changing the passage";

/// Both choices and the editor belong to the same Escape scope. Keep the
/// marker in the draft so typing or pasting a question also updates the choice.
fn comment_type(ui: &mut Ui, draft: &mut Draft, widgets: &mut Vec<Id>) {
    let question = is_question(&draft.text);
    let action = if matches!(draft.target, Target::Reply(_)) {
        "Reply"
    } else {
        "Comment"
    };
    ui.horizontal(|ui| {
        ui::segments(ui, "Comment type", true, |ui| {
            for (label, pressed) in [(action, !question), (QUESTION, question)] {
                let button = ui.add(
                    Button::new(label)
                        .variant(Variant::Ghost)
                        .small()
                        .pressed(pressed),
                );
                widgets.push(button.id);
                let button = if label == QUESTION {
                    ui::tooltip(button, QUESTION_TIP)
                } else {
                    button
                };
                if button.clicked() {
                    draft.text = mark_question(&draft.text, label == QUESTION && !question);
                    draft.feedback = None;
                    draft.copied = None;
                    draft.focus = true;
                }
            }
        });
        if question {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui::Text::of(
                    "Ask for a reply",
                    text::SM,
                    weight::REGULAR,
                    Palette::current(ui.ctx()).text_muted,
                )
                .show(ui);
            });
        }
    });
}

/// A draft's text field, key hint, and Save and Cancel; the reviewer's choice to save or
/// cancel. Each target has its own `id`, so each keeps its own undo history. The field
/// and the controls go in `widgets`: Escape in any of them cancels (see Review's keys).
pub(super) fn draft_editor(
    ui: &mut Ui,
    id: Id,
    draft: &mut Draft,
    placeholder: &'static str,
    widgets: &mut Vec<Id>,
) -> Option<Action> {
    let p = Palette::current(ui.ctx());
    let wording = matches!(draft.target, Target::Wording(_));
    let viewport = ui.clip_rect();
    let previous = draft.editor.replace((id, viewport));
    if previous.is_none() {
        egui::text_edit::TextEditState::default().store(ui.ctx(), id);
    }
    let mut choice = None;
    let shortcut =
        ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_shortcut(&SAVE_COMMENT));
    if std::mem::take(&mut draft.save_requested) || shortcut {
        choice = Some(Action::SaveDraft);
    }
    let top = ui.cursor().top();
    if !wording {
        comment_type(ui, draft, widgets);
    }
    let resized = previous != Some((id, viewport));
    let response = draft_field(ui, id, draft, placeholder, resized);
    let opening = std::mem::take(&mut draft.focus);
    let changed = response.changed();
    if changed {
        draft.feedback = None;
        draft.copied = None;
    }
    ui::field_edge(
        ui,
        &response,
        matches!(draft.feedback, Some(DraftFeedback::Error(_))),
    );
    widgets.push(id);
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(placeholder));
    if wording && draft.text.is_empty() {
        ui::Text::of(
            "Empty text removes the passage.",
            text::SM,
            weight::REGULAR,
            p.text_secondary,
        )
        .show(ui);
    }
    let actions = ui.horizontal(|ui| {
        let cancel = ui.add(Button::new("Cancel").variant(Variant::Ghost));
        widgets.push(cancel.id);
        if ui::key_tooltip(cancel, "Cancel", "Esc").clicked() {
            choice = Some(Action::CancelDraft);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (title, name, tip) = if wording {
                (
                    "Accept edits",
                    "Accept edits",
                    "Accept this wording and remove the thread",
                )
            } else {
                (
                    "Save to file",
                    "Save",
                    "Save to file. Use Send feedback to share.",
                )
            };
            let key = label(&SAVE_COMMENT);
            let mut button = Button::new(title)
                .name(name)
                .variant(Variant::Default)
                .enabled(!draft.is_blank());
            if crate::shortcuts::hints_enabled(ui.ctx()) {
                button = button.key(&key);
            }
            let save = ui.add(button);
            widgets.push(save.id);
            if ui::key_tooltip(save, tip, &key).clicked() {
                choice = Some(Action::SaveDraft);
            }
        });
    });
    let required = response.rect.union(actions.response.rect);
    let hidden_save =
        matches!(choice, Some(Action::SaveDraft)) && !viewport.contains_rect(required);
    if hidden_save && draft.feedback.is_none() && !draft.is_blank() {
        draft.feedback = Some(DraftFeedback::Revealed);
    }
    let mut with_feedback = required;
    if let Some(feedback) = &draft.feedback {
        let notice = ui.scope(|ui| match feedback {
            DraftFeedback::Error(error) => ui::alert(ui, error),
            DraftFeedback::Revealed => {
                let message = if wording {
                    "Review the wording, then choose Accept edits."
                } else {
                    "Review your draft, then save again."
                };
                ui::Text::body(message, p.text_secondary)
                    .role(egui::Role::Status)
                    .wrap(ui.available_width())
                    .show(ui);
            }
        });
        with_feedback = required.union(notice.response.rect);
    }
    let focused = ui.memory(|m| m.focused().is_some_and(|f| widgets.contains(&f)));
    if opening || changed || hidden_save || (focused && resized) {
        // With both a disk notice and a recovered copy, the field, actions and
        // feedback can fit even when the comment type has to scroll out of view.
        let editor = with_feedback.with_min_y(top);
        let target = [editor, with_feedback]
            .into_iter()
            .find(|r| r.height() <= viewport.height())
            .unwrap_or(required);
        if !viewport.contains_rect(target) {
            // In a tight fit, egui's usual edge spacing would clip the other end.
            let tight = target.height() + 2.0 * space::S4 > viewport.height();
            ui.scroll_to_rect_animation(
                target.expand(space::S4),
                tight.then_some(egui::Align::Center),
                egui::style::ScrollAnimation::none(),
            );
        }
    }
    if hidden_save {
        response.request_focus();
        return None;
    }
    choice
}

/// Long drafts scroll inside the field, leaving room for both rows of controls.
fn draft_field(
    ui: &mut Ui,
    id: Id,
    draft: &mut Draft,
    placeholder: &str,
    resized: bool,
) -> egui::Response {
    let notice = if draft.feedback.is_some() {
        text::MD * leading::NORMAL + space::S4
    } else {
        0.0
    };
    let height = (ui.clip_rect().height() - 2.0 * CONTROL - 4.0 * space::S4 - notice).max(CONTROL);
    // Retrying a failed write should leave the reviewer's selection intact.
    let end = (draft.focus && !matches!(draft.feedback, Some(DraftFeedback::Error(_))))
        .then(|| egui::text::CCursor::new(draft.text.chars().count()));
    let field = TextEdit::multiline(&mut draft.text)
        .font(face(FontKind::Sans, text::LG, weight::REGULAR, false).0)
        .id(id)
        // Escape reaches Review to cancel the composer.
        .event_filter(egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            tab: false,
        })
        .hint_text(placeholder)
        .desired_rows(3)
        .desired_width(f32::INFINITY)
        .margin(margin(space::S4, space::S3));
    let area = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .min_scrolled_height(CONTROL)
        .animated(false)
        .show(ui, |ui| {
            let mut output = field.show(ui);
            if draft.focus {
                output.response.response.request_focus();
            }
            if let Some(end) = end {
                output
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                output.state.store(ui.ctx(), id);
            }
            // TextEdit already follows typing and cursor movement.
            if (draft.focus || resized)
                && let Some(cursor) = end.or_else(|| output.cursor_range.map(|r| r.primary))
            {
                let caret = output
                    .galley
                    .pos_from_cursor(cursor)
                    .translate(output.galley_pos.to_vec2());
                ui.scroll_to_rect(caret, None);
            }
            output.response.response
        });
    // The scroll area reports its height limit even when the field is shorter.
    let mut response = area.inner;
    response.rect = response.rect.intersect(area.inner_rect);
    response
}

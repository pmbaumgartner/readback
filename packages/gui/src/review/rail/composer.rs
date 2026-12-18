//! Shared composer field UI (text box, shortcut hint, Save/Cancel and the Question toggle)
//! used by new-comment, reply, and edit composers in the rail.
use crate::{
    review::{
        action::Action,
        draft::{Draft, Target},
    },
    shortcuts::{SAVE_COMMENT, label},
    theme::{FontKind, Palette, face, margin, space, text, weight},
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
    let mut choice = None;
    if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_shortcut(&SAVE_COMMENT)) {
        choice = Some(Action::SaveDraft);
    }
    let top = ui.cursor().top();
    if !wording {
        comment_type(ui, draft, widgets);
    }
    let mut output = TextEdit::multiline(&mut draft.text)
        .font(face(FontKind::Sans, text::LG, weight::REGULAR, false).0)
        .id(id)
        // Escape reaches Review, which cancels the composer, rather than only leaving it.
        .event_filter(egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            tab: false,
        })
        .hint_text(placeholder)
        .desired_rows(3)
        .desired_width(f32::INFINITY)
        .margin(margin(space::S4, space::S3))
        .show(ui);
    ui::field_edge(ui, &output.response.response, draft.error.is_some());
    widgets.push(id);
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(placeholder));
    let opening = std::mem::take(&mut draft.focus);
    if opening {
        output.response.response.request_focus();
        let end = egui::text::CCursor::new(draft.text.chars().count());
        output
            .state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        output.state.store(ui.ctx(), id);
    }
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
    let changed = output.response.response.changed();
    if changed {
        draft.error = None;
    }
    let mut editor = output
        .response
        .response
        .rect
        .union(actions.response.rect)
        .with_min_y(top);
    if let Some(error) = &draft.error {
        let alert = ui.scope(|ui| ui::alert(ui, error));
        editor = editor.union(alert.response.rect);
    }
    if (opening || changed)
        && editor.height() <= ui.clip_rect().height()
        && !ui.clip_rect().contains_rect(editor)
    {
        ui.scroll_to_rect(editor.expand(space::S4), None);
    }
    choice
}

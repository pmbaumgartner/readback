//! Shared composer field UI (text box, shortcut hint, Save/Cancel and the Question toggle)
//! used by new-comment, reply, and edit composers in the rail.
use crate::{
    icons::Icon,
    review::{
        action::Action,
        draft::{Draft, Target},
    },
    shortcuts::{SAVE_COMMENT, label},
    theme::{Palette, margin, space, text, weight},
    ui::{self, Button, Variant},
};
use egui::{Id, TextEdit, Ui};
use readback_core::{is_question, mark_question};

/// The toggle that marks a draft as a question, and its tooltip.
const QUESTION: &str = "Question";
const QUESTION_TIP: &str = "Ask for a reply without changing the passage";

/// The key hint under a composer, while key hints are on.
fn composer_hint(verb: &str) -> String {
    format!("{} {verb} \u{b7} Esc cancel", label(&SAVE_COMMENT))
}

/// Save's tooltip, with its keys.
fn save_tip(wording: bool) -> String {
    let key = label(&SAVE_COMMENT);
    if wording {
        format!("Accept this wording and remove the thread ({key})")
    } else {
        format!("Save to file ({key}). Use Send feedback to share.")
    }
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
    let mut output = TextEdit::multiline(&mut draft.text)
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
    if crate::shortcuts::hints_enabled(ui.ctx()) {
        let hint = composer_hint(if wording { "accept" } else { "save" });
        ui::Text::of(&hint, text::SM, weight::REGULAR, p.text_muted).show(ui);
    }
    let actions = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        let save = ui.add(
            Button::new(if wording { "Accept edits" } else { "Save" })
                .variant(Variant::Default)
                .icon(Icon::Check)
                .enabled(!draft.is_blank())
                .small(),
        );
        widgets.push(save.id);
        if ui::tooltip(save, &save_tip(wording)).clicked() {
            choice = Some(Action::SaveDraft);
        }
        let cancel = ui.add(
            Button::new("Cancel")
                .variant(Variant::Ghost)
                .icon(Icon::X)
                .small(),
        );
        widgets.push(cancel.id);
        if ui::tooltip(cancel, "Cancel (Esc)").clicked() {
            choice = Some(Action::CancelDraft);
        }
        if wording {
            return;
        }
        // Pressed whenever the text opens with a question marker, however it got there.
        let question = is_question(&draft.text);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let toggle = ui.add(
                Button::new(QUESTION)
                    .variant(Variant::Ghost)
                    .icon(Icon::CircleQuestionMark)
                    .pressed(question)
                    .small(),
            );
            widgets.push(toggle.id);
            if ui::tooltip(toggle, QUESTION_TIP).clicked() {
                draft.text = mark_question(&draft.text, !question);
                draft.focus = true;
            }
        });
    });
    let changed = output.response.response.changed();
    if changed {
        draft.error = None;
    }
    let mut editor = output.response.response.rect.union(actions.response.rect);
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

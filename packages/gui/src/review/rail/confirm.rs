//! Asking before a thread's replies go with it: "Resolve thread?" or "Delete this
//! comment thread?".
use crate::{
    review::{Effect, Review, action::Action, return_to_document},
    theme::{Palette, Tone, space},
    ui::{self, Button, ModalKind},
};
use egui::{Context, Id};
use readback_core::{Markup, ReviewId, ReviewSourceEdit};

/// A pending removal of a thread that has replies.
pub(super) struct Confirm {
    comment: ReviewId,
    count: usize,
    /// The thread is a comment thread, which goes with its passage's highlight; a
    /// suggestion's discussion goes and the suggestion stays.
    resolve: bool,
}

impl Confirm {
    fn title(&self) -> &'static str {
        if self.resolve {
            "Resolve thread?"
        } else {
            "Delete this comment thread?"
        }
    }

    fn description(&self) -> String {
        if self.resolve {
            format!(
                "This removes its {} comments from the document.",
                self.count
            )
        } else {
            let others = self.count - 1;
            let noun = if others == 1 { "comment" } else { "comments" };
            format!(
                "This will delete the selected comment and {others} other {noun} in this thread."
            )
        }
    }
}

/// The confirmation's overlay id.
fn dialog_id() -> Id {
    Id::NULL.with("rail-confirm")
}

impl Review {
    /// Delete a reply or a lone comment at once; a thread with replies asks first.
    /// Returns the edit that deleted it.
    pub(in crate::review) fn request_delete(
        &mut self,
        ctx: &Context,
        comment: ReviewId,
        trigger: Id,
        effects: &mut Vec<Effect>,
    ) -> Option<ReviewSourceEdit> {
        let (i, k) = self.session.comment_index(comment)?;
        let item = &self.session.parsed.items[i];
        let count = item.thread.len();
        let resolve = k == 0 && !matches!(item.markup, Markup::Suggestion { .. });
        if k == 0 && count > 1 {
            // Clicking does not focus; the confirmation gives focus back to the trigger.
            ctx.memory_mut(|m| m.request_focus(trigger));
            self.rail_state.confirm = Some(Confirm {
                comment,
                count,
                resolve,
            });
            None
        } else {
            self.delete(ctx, comment, resolve, effects)
        }
    }

    pub(in crate::review) fn confirm_delete(
        &mut self,
        ctx: &Context,
        effects: &mut Vec<Effect>,
    ) -> Option<ReviewSourceEdit> {
        let edit = self
            .rail_state
            .confirm
            .take()
            .and_then(|confirm| self.delete(ctx, confirm.comment, confirm.resolve, effects));
        return_to_document(ctx);
        edit
    }
}

impl super::RailState {
    /// The confirmation dialog, while one is pending. Cancel, Escape or a click on the
    /// scrim gives focus back to the control that asked.
    pub(in crate::review) fn show_confirm(&mut self, ctx: &Context, p: &Palette) -> Option<Action> {
        let confirm = self.confirm.as_ref();
        let title = confirm.map_or("", Confirm::title);
        let description = confirm.map(Confirm::description).unwrap_or_default();
        let resolve = confirm.is_some_and(|c| c.resolve);
        let shown = ui::dialog(
            ctx,
            dialog_id(),
            confirm.is_some(),
            (ModalKind::Alert, title),
            |ui, overlay| {
                ui::title(ui, title);
                ui.add_space(space::S2);
                ui::paragraph(ui, &description, p.text_secondary);
                ui.add_space(space::S6);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S4;
                    let label = if resolve {
                        "Resolve thread"
                    } else {
                        "Delete thread"
                    };
                    let tone = (!resolve).then_some(Tone::Danger);
                    let confirmed = ui.add(Button::new(label).tone(tone)).clicked();
                    let cancel = ui.add(Button::new("Cancel"));
                    if overlay.opened {
                        cancel.request_focus();
                    }
                    overlay.close = cancel.clicked();
                    confirmed
                })
                .inner
            },
        );
        let shown = shown?;
        if shown.inner {
            return Some(Action::ConfirmDelete);
        } else if shown.closed {
            self.confirm = None;
        }
        None
    }
}

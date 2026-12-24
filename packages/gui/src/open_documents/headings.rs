//! Per-tab heading navigation shared by the outline, heading picker and editor.
use egui::Context;
use readback_core::SectionKey;

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) query: String,
    pub(crate) selected: usize,
}

/// The last heading shown and the editor focus requested by a jump.
#[derive(Default)]
pub(crate) struct Outline {
    pub(crate) picker: Picker,
    /// The current key shown last frame, to keep a newly current row in view.
    pub(crate) shown: Option<SectionKey>,
    /// The pass in which a chosen heading asked for the editor to take the keys.
    focus_editor: Option<u64>,
}

impl Outline {
    pub(crate) fn request_editor_focus(&mut self, ctx: &Context) {
        self.focus_editor = Some(ctx.cumulative_pass_nr());
        ctx.request_repaint();
    }

    /// Restore focus once, after the click has finished and the sheet has closed.
    pub(super) fn take_focus_editor(&mut self, ctx: &Context) -> bool {
        let Some(chosen) = self.focus_editor else {
            return false;
        };
        let ready =
            ctx.cumulative_pass_nr() > chosen && ctx.memory(|m| m.top_modal_layer()).is_none();
        if ready {
            self.focus_editor = None;
        } else {
            ctx.request_repaint();
        }
        ready
    }
}

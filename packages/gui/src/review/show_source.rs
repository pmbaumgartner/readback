//! Show source and Copy code in the top-right corner of a block. Controls show
//! while the pointer is over the block, the block is current or the control has focus.
use super::{
    Review,
    layout::{DiagramKey, SourceAction},
    selection::TextSelection,
};
use crate::{
    icons::Icon,
    ui::{self, Button},
};
use egui::{Context, Id, Pos2, Ui, UiBuilder};

impl Review {
    /// Draw the controls in view in document order and return the diagram to toggle.
    pub(super) fn source_controls(&mut self, ui: &mut Ui) -> Option<DiagramKey> {
        let layout = self.session.layout()?;
        let clip = ui.clip_rect();
        let mut chosen = None;
        for control in &layout.source_controls {
            let rect = self.origin.screen_rect(control.button);
            if !rect.intersects(clip) {
                continue;
            }
            let id = match &control.action {
                SourceAction::Toggle { key, .. } => Id::NULL.with(("show-source", key)),
                SourceAction::Copy { run } => Id::NULL.with(("copy-code", layout.id, run)),
            };
            let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
            let focused = ui.memory(|m| m.has_focus(child.next_auto_id()));
            if !(focused
                || control.block.is_some() && self.session.current == control.block
                || ui.rect_contains_pointer(self.origin.screen_rect(control.rect)))
            {
                child.set_invisible();
            }
            match &control.action {
                SourceAction::Toggle { key, source } => {
                    let name = if *source {
                        "Show diagram"
                    } else {
                        "Show source"
                    };
                    let button = Button::icon_only(Icon::CodeXml, name)
                        .small()
                        .pressed(*source);
                    if ui::tooltip(child.put(rect, button), name).clicked() {
                        chosen = Some(key.clone());
                    }
                }
                SourceAction::Copy { run } => {
                    let copied = self
                        .copied_code
                        .is_some_and(|(button, copy)| button == id && copy.visible(ui.ctx()));
                    let (icon, name) = if copied {
                        (Icon::Check, "Copied code")
                    } else {
                        (Icon::Copy, "Copy code")
                    };
                    let button = Button::icon_only(icon, name).small();
                    if ui::tooltip(child.put(rect, button), name).clicked() {
                        let text = layout.runs[*run].galley.job.text.clone();
                        self.copied_code = Some((id, ui::Copied::copy(ui.ctx(), text)));
                    }
                }
            }
        }
        chosen
    }

    /// Show a diagram's source, or its diagram again. What is above it lays out as it
    /// did, so its top stays where it was on screen; what is below reflows.
    pub(super) fn toggle_source(&mut self, ctx: &Context, key: DiagramKey) {
        let s = &mut self.session;
        if !s.sources.remove(&key) {
            s.sources.insert(key);
        }
        s.layout = s.layout.as_ref().map(|l| s.new_layout(l.key));
        // The selection points into the old layout's runs.
        s.text_selection = TextSelection::Empty;
        self.feedback.reset();
        self.hovered_link = None;
        self.extend_to_view(ctx);
    }

    /// Controls handle their own clicks without starting a selection gesture.
    pub(super) fn over_source_control(&self, doc_pos: Pos2) -> bool {
        self.session
            .layout()
            .is_some_and(|l| l.source_controls.iter().any(|c| c.button.contains(doc_pos)))
    }
}

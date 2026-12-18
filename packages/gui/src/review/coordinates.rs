//! Explicit translations between document, screen and scroll-content coordinates.
use crate::theme::WORKSPACE_PADDING;
use egui::{Pos2, Rect};

/// Where the document's origin is drawn on screen.
#[derive(Clone, Copy, Default)]
pub(super) struct Coordinates(pub Pos2);
impl Coordinates {
    pub(super) fn document_pos(self, screen: Pos2) -> Pos2 {
        screen - self.0.to_vec2()
    }
    pub(super) fn screen_pos(self, document: Pos2) -> Pos2 {
        document + self.0.to_vec2()
    }
    pub(super) fn screen_rect(self, document: Rect) -> Rect {
        document.translate(self.0.to_vec2())
    }
}
pub(super) fn content_y(document: f32) -> f32 {
    WORKSPACE_PADDING + document
}
pub(super) fn document_y(content: f32) -> f32 {
    content - WORKSPACE_PADDING
}

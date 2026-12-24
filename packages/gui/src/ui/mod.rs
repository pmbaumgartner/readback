//! The app's controls, drawn from the theme's tokens: text, buttons in three variants, a
//! segmented choice, menu, list and navigation rows, key caps and tags, and the overlays
//! they open. Nothing else hand-builds these.
mod button;
mod marks;
mod overlay;
mod rows;
mod text;

pub(crate) use button::{Button, Variant, segmented, segments, well};
pub(crate) use marks::{Bracket, note_connector};
pub(crate) use overlay::{
    Anchored, ModalKind, Overlay, bar, confirmation, dialog, focus_after_overlay, hold_focus,
    is_open, key_tooltip, menu, overlay_frame, toggle, tooltip, track_tooltip_input,
};
pub(crate) use rows::{Select, menu_item, nav_row, switch_row};
pub(crate) use text::{Text, alert, field_edge, kbd, paragraph, tag, text_field, title};

use crate::theme::{COPIED_HOLD, DISABLED_OPACITY, Palette, WAITING_BUBBLE, radius, stroke};
use egui::{
    Color32, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, vec2,
};
use std::path::Path;

/// A path's last component for display in tabs, links and dialogs.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// A short confirmation owned by the control that copied the text.
#[derive(Clone, Copy)]
pub(crate) struct Copied {
    until: f64,
}

impl Copied {
    pub(crate) fn copy(ctx: &egui::Context, text: String) -> Self {
        ctx.copy_text(text);
        Self {
            until: ctx.input(|i| i.time) + COPIED_HOLD,
        }
    }

    pub(crate) fn visible(self, ctx: &egui::Context) -> bool {
        let left = self.until - ctx.input(|i| i.time);
        if left <= 0.0 {
            return false;
        }
        ctx.request_repaint_after_secs(left as f32);
        true
    }
}

/// A part of the window assistive technology names and lets a reader jump to (a landmark,
/// a toolbar, a tab list), holding what `add` draws.
pub(crate) fn part<R>(
    ui: &mut Ui,
    (role, name): (Role, &str),
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let builder = UiBuilder::new()
        .accessibility_role(role)
        .accessibility_label(name);
    ui.scope_builder(builder, add).inner
}

/// A hairline `length` long across the layout: upright in a row, level in a column.
pub(crate) fn rule(ui: &mut Ui, length: f32, color: Color32) {
    let size = if ui.layout().main_dir().is_horizontal() {
        vec2(stroke::HAIRLINE, length)
    } else {
        vec2(length, stroke::HAIRLINE)
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

/// A speech bubble beside a waiting count, distinct from the file's save-state dot.
pub(crate) fn waiting_mark(ui: &Ui, center: Pos2, color: Color32) {
    let body = Rect::from_center_size(center, WAITING_BUBBLE);
    ui.painter().rect_filled(body, radius::SMALL, color);
    ui.painter().add(Shape::convex_polygon(
        vec![
            center + vec2(-3.0, 2.0),
            center + vec2(-3.0, 6.0),
            center + vec2(1.0, 3.0),
        ],
        color,
        Stroke::NONE,
    ));
}

/// Fade a color as a disabled control does.
pub(crate) fn faded(c: Color32, enabled: bool) -> Color32 {
    if enabled {
        c
    } else {
        c.gamma_multiply(DISABLED_OPACITY)
    }
}

/// A focus ring outside a focused control.
pub(crate) fn focus_ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let p = Palette::current(ui.ctx());
        ui.painter().rect_stroke(
            response.rect.expand(stroke::HAIRLINE),
            radius::CONTROL + 1,
            Stroke::new(stroke::MARK, p.focus),
            StrokeKind::Outside,
        );
    }
}

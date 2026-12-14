//! Reading focus and the current block's marks: the bracket in the margin, the veil over
//! the blocks around it, and what the last step said.
use super::Review;
use crate::theme::{
    BRACKET, BRACKET_OFFSET, BRACKET_STROKE, BRACKET_STROKE_CUE, MOTION_FAST, MOTION_NUDGE,
    MOTION_NUDGE_REDUCED, Palette, READING_FOCUS_DIM, space,
};
use egui::{
    Color32, Context, Id, Painter, Rect, Role, Sense, Ui, Vec2, WidgetInfo, accesskit, pos2, vec2,
};

pub(super) fn is_on(ctx: &Context) -> bool {
    crate::preferences::get(ctx).reading_focus
}

pub(super) fn toggle(ctx: &Context) {
    crate::preferences::update(ctx, |p| p.reading_focus = !p.reading_focus);
}

/// The current-block bracket: a stroke down the left with short arms at the ends.
pub(crate) fn paint_bracket(painter: &Painter, rect: Rect, stroke: f32, color: Color32) {
    let arm = |y: f32| Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), stroke));
    painter.rect_filled(
        Rect::from_min_size(rect.min, vec2(stroke, rect.height())),
        0.0,
        color,
    );
    painter.rect_filled(arm(rect.min.y), 0.0, color);
    painter.rect_filled(arm(rect.max.y - stroke), 0.0, color);
}

/// Mark a widget as the reviewer's current location for assistive technology.
pub(crate) fn set_aria_current(ctx: &Context, id: Id) {
    ctx.accesskit_node_builder(id, |node| {
        node.set_aria_current(accesskit::AriaCurrent::Location);
    });
}

/// The bump's horizontal offsets over its course, as fractions of its duration.
const NUDGE: [f32; 5] = [0.0, 3.0, -2.0, 1.0, 0.0];

impl Review {
    /// Whether reading focus dims `block`: it is on, and the block neither holds the
    /// current block nor lies inside it.
    pub(in crate::review) fn dimmed(&self, ctx: &Context, block: usize) -> bool {
        is_on(ctx)
            && self
                .session
                .current
                .is_some_and(|c| !self.session.within(block, c) && !self.session.within(c, block))
    }

    /// Under reading focus, a veil over every block but the current one and those that
    /// hold it; then the bracket beside the current block.
    pub(in crate::review) fn paint_navigation(&self, ui: &Ui, p: &Palette) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let Some(current) = self.session.current else {
            return;
        };
        let ctx = ui.ctx();
        let painter = ui.painter();
        if is_on(ctx) {
            let veil = p.surface.gamma_multiply(1.0 - READING_FOCUS_DIM);
            let clip = ui.clip_rect();
            let measure = layout.size.x;
            for (i, r) in layout.blocks.iter().enumerate() {
                if !r.is_positive() || !self.dimmed(ctx, i) {
                    continue;
                }
                // A dimmed block already veils what it holds.
                if self.session.parsed.blocks[i]
                    .parent
                    .is_some_and(|p| self.dimmed(ctx, p))
                {
                    continue;
                }
                let x = (r.min.x.min(0.0) - space::S5)..=(r.max.x.max(measure) + space::S5);
                let r = self
                    .origin
                    .screen_rect(Rect::from_x_y_ranges(x, r.y_range()));
                if r.intersects(clip) {
                    painter.rect_filled(r, 0.0, veil);
                }
            }
        }
        let block = layout.blocks[current];
        if !block.is_positive() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let reduce = crate::platform::motion::is_reduced(ctx);
        let motion = if reduce || self.snap {
            0.0
        } else {
            MOTION_FAST
        };
        let follow = |name: &str, target: f32| {
            ctx.animate_value_with_time(
                ui.scope_id().with(("review-bracket", name)),
                target,
                motion,
            )
        };
        let (top, bottom) = (follow("top", block.min.y), follow("bottom", block.max.y));
        let mut dx = 0.0;
        let mut stroke = BRACKET_STROKE;
        if let Some((start, direction)) = self.nav.nudge {
            let t = (now - start) as f32;
            if reduce && t < MOTION_NUDGE_REDUCED {
                stroke = BRACKET_STROKE_CUE;
                ctx.request_repaint();
            } else if !reduce && t < MOTION_NUDGE {
                let at = t / MOTION_NUDGE * (NUDGE.len() - 1) as f32;
                let k = (at as usize).min(NUDGE.len() - 2);
                let f = at - k as f32;
                dx = direction * (NUDGE[k] + (NUDGE[k + 1] - NUDGE[k]) * f);
                ctx.request_repaint();
            }
        }
        let bar = self.origin.screen_rect(Rect::from_min_max(
            pos2(-BRACKET_OFFSET + dx, top),
            pos2(-BRACKET_OFFSET + dx + BRACKET, bottom),
        ));
        paint_bracket(painter, bar, stroke, p.focus);
        if let Some(message) = &self.nav.announcement {
            let r = ui.interact(
                Rect::from_min_size(bar.min, Vec2::ZERO),
                ui.scope_id().with("review-announcement"),
                Sense::hover(),
            );
            r.widget_info(|| WidgetInfo::labeled(Role::Status, true, message));
        }
    }
}

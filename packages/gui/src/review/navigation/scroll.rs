//! Bringing navigation targets into view: a glide to the nearest edge or the middle of
//! the view, which the reviewer's own scrolling interrupts.
use super::{Review, reading_focus};
use crate::review::coordinates::{content_y, document_y};
use crate::theme::{MOTION_GLIDE, space};
use egui::{Context, Key, Rect, ScrollArea, Vec2};

/// The view as it was on the last frame, and the move under way.
#[derive(Default)]
pub(super) struct ScrollState {
    motion: Motion,
    /// Vertical offset, view height and content height on the last frame.
    offset: f32,
    view: f32,
    content: f32,
}

/// What moves the view on the next frame; the latest request replaces any other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Motion {
    #[default]
    Idle,
    /// An offset to take at once.
    Jump(f32),
    Glide(Glide),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Glide {
    from: f32,
    to: f32,
    start: f64,
    duration: f32,
    /// The offset the glide set on the last frame.
    set: Option<f32>,
}

impl ScrollState {
    pub(super) fn ready(&self) -> bool {
        self.view > 0.0
    }
    pub(super) fn gliding(&self) -> bool {
        matches!(self.motion, Motion::Glide(_))
    }
    /// The span of the document the view shows at the latest offset. The scroll area
    /// applies the reviewer's scrolling after drawing, so this is a frame ahead of it.
    pub(super) fn view_in_document(&self, padding: f32) -> Option<Rect> {
        self.ready().then(|| {
            let top = document_y(self.offset) - padding;
            Rect::from_x_y_ranges(f32::NEG_INFINITY..=f32::INFINITY, top..=top + self.view)
        })
    }

    /// Take a vertical offset at once on the next frame.
    fn jump(&mut self, offset: f32) {
        self.motion = Motion::Jump(offset.max(0.0));
    }

    /// Glide from the view's offset to `offset`, starting at `now`; before the view has a
    /// size, jump there. Already there, nothing moves.
    fn glide_to(&mut self, offset: f32, now: f64, duration: f32) {
        if !self.ready() {
            self.jump(offset);
            return;
        }
        let to = offset.clamp(0.0, self.max_offset());
        self.motion = if (to - self.offset).abs() <= 1.0 {
            Motion::Idle
        } else {
            Motion::Glide(Glide {
                from: self.offset,
                to,
                start: now,
                duration,
                set: None,
            })
        };
    }

    fn max_offset(&self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    pub(super) fn remove_padding(&mut self, leading: f32, extra: f32) {
        self.content -= extra;
        self.offset = (self.offset - leading).clamp(0.0, self.max_offset());
        self.jump(self.offset);
    }

    /// The offset this frame takes at `now`, if the view moves; the reviewer scrolling
    /// by hand ends a glide.
    fn step(&mut self, now: f64, by_hand: bool) -> Option<f32> {
        match &mut self.motion {
            Motion::Idle => None,
            Motion::Jump(y) => {
                let y = *y;
                self.motion = Motion::Idle;
                Some(y)
            }
            Motion::Glide(_) if by_hand => {
                self.motion = Motion::Idle;
                None
            }
            Motion::Glide(g) => {
                let t = if g.duration > 0.0 {
                    ((now - g.start) as f32 / g.duration).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let eased = 1.0 - (1.0 - t).powi(3);
                let max = (self.content - self.view).max(0.0);
                let y = (g.from + (g.to - g.from) * eased).clamp(0.0, max);
                g.set = Some(y);
                if t >= 1.0 {
                    self.motion = Motion::Idle;
                }
                Some(y)
            }
        }
    }

    /// The view after the document scrolled; whether it moved. Something else moving the
    /// view during a glide ends it.
    fn scrolled(&mut self, offset: f32, view: f32, content: f32) -> bool {
        if let Motion::Glide(g) = self.motion
            && g.set.is_some_and(|set| (offset - set).abs() > 1.0)
        {
            self.motion = Motion::Idle;
        }
        let moved = (offset - self.offset).abs() > 0.5;
        self.offset = offset;
        self.view = view;
        self.content = content;
        moved
    }
}

/// Whether the reviewer is scrolling, or about to, by hand.
pub(super) fn scrolling_by_hand(ctx: &Context, viewport: Rect) -> bool {
    ctx.input(|i| {
        let over_viewport = i
            .pointer
            .hover_pos()
            .is_some_and(|pos| viewport.contains(pos));
        let pointer_scroll = over_viewport
            && (i.smooth_scroll_delta != Vec2::ZERO
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
                || i.pointer.any_pressed());
        let key_scroll = [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::End,
            Key::Space,
        ]
        .iter()
        .any(|&k| i.key_pressed(k));
        pointer_scroll || key_scroll
    })
}

impl Review {
    fn current_block_rect(&self) -> Option<Rect> {
        self.session
            .current
            .and_then(|c| self.session.layout()?.blocks.get(c).copied())
            .filter(Rect::is_positive)
    }

    /// Bring the current block into view, laying it out first if it is not yet.
    pub(super) fn scroll_current(&mut self, ctx: &Context) {
        if let Some(c) = self.session.current {
            self.session.extend_to_block(ctx, c);
        }
        if let Some(rect) = self.current_block_rect() {
            self.show_rect(ctx, rect);
        }
    }

    /// Pin the first line in reading focus. Otherwise move just far enough.
    pub(in crate::review) fn show_rect(&mut self, ctx: &Context, rect: Rect) {
        self.nav.reveal = Some(super::Reveal::Page);
        if !self.read_only && reading_focus::is_on(ctx) {
            self.pin_rect(ctx, rect);
        } else {
            self.reveal(ctx, rect);
        }
    }

    /// The offset that puts a document rect in the middle of the view; one taller than
    /// the view shows its top.
    pub(in crate::review) fn centered_y(&self, rect: Rect) -> f32 {
        let view = self.nav.scroll.view;
        let y = if rect.height() > view {
            rect.min.y
        } else {
            rect.center().y - view / 2.0
        };
        content_y(y) + self.nav.focus.mark()
    }

    /// Take a vertical scroll offset at once on the next frame, ending any glide.
    pub(in crate::review) fn jump(&mut self, ctx: &Context, offset: f32) {
        self.nav.scroll.jump(offset);
        ctx.request_repaint();
    }

    /// How far below the top of the view the current block starts, before a relayout
    /// moves it.
    pub(in crate::review) fn current_in_view(&self) -> Option<f32> {
        let s = &self.nav.scroll;
        let rect = self.current_block_rect()?;
        let padding = self.nav.focus.mark();
        s.view_in_document(padding)?
            .intersects(rect)
            .then_some(content_y(rect.min.y) + padding - s.offset)
    }

    /// After the text reflows, put the current block back where it was
    /// in the view, or as near as it fits, without a glide.
    pub(in crate::review) fn keep_current(&mut self, ui: &mut egui::Ui, from_top: f32) {
        if !self.read_only && reading_focus::is_on(ui.ctx()) {
            // prepare_focus will restore the word after layout.
            return;
        }
        // An explicit jump, such as opening the document discussion, takes priority.
        if matches!(self.nav.scroll.motion, Motion::Jump(_)) {
            return;
        }
        if let Some(c) = self.session.current {
            self.session.extend_to_block(ui.ctx(), c);
        }
        let Some(rect) = self.current_block_rect() else {
            return;
        };
        let height = ui.available_height();
        // The reader may be halfway through a paragraph taller than the view.
        // Preserve that negative offset while some of it would still be visible.
        let from_top = if from_top + rect.height() <= 0.0 {
            0.0
        } else if height < self.nav.scroll.view {
            from_top.min((height - rect.height()).max(0.0))
        } else {
            from_top
        };
        // After a large insertion the old viewport can be far above the new one.
        self.session.extend_layout(
            ui.ctx(),
            rect.min.y - from_top + height,
            std::time::Duration::ZERO,
        );
        let offset = content_y(rect.min.y) - from_top;
        if offset > self.nav.scroll.max_offset() {
            // egui tests overscroll against the previous frame's bounds. When the
            // document grew above us, don't spring back toward its old bottom.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
        }
        self.jump(ui.ctx(), offset);
    }

    /// Glide just far enough to show a document rect, with a little room around it.
    fn reveal(&mut self, ctx: &Context, rect: Rect) {
        let s = &self.nav.scroll;
        let top = content_y(rect.min.y) - space::S7;
        let bottom = content_y(rect.max.y) + space::S7;
        if top < s.offset {
            self.glide_to(ctx, top);
        } else if bottom > s.offset + s.view {
            self.glide_to(ctx, (bottom - s.view).min(top));
        }
    }

    /// Glide to a vertical scroll offset, or before the view has a size, jump there.
    pub(super) fn glide_to(&mut self, ctx: &Context, offset: f32) {
        let duration = if crate::platform::motion::is_reduced(ctx) {
            0.0
        } else {
            MOTION_GLIDE
        };
        let s = &mut self.nav.scroll;
        s.glide_to(offset, ctx.input(|i| i.time), duration);
        if s.motion != Motion::Idle {
            ctx.request_repaint();
        }
    }

    /// This frame's step of a glide or jump, which the reviewer's own scrolling cancels.
    pub(super) fn glide(&mut self, ctx: &Context, area: ScrollArea) -> ScrollArea {
        let s = &mut self.nav.scroll;
        let by_hand = s.gliding() && scrolling_by_hand(ctx, self.viewport);
        let step = s.step(ctx.input(|i| i.time), by_hand);
        if s.gliding() {
            ctx.request_repaint();
        }
        match step {
            Some(y) => area.vertical_scroll_offset(y),
            None => area,
        }
    }

    /// After the document scrolled: notice the reviewer's own scrolling, and hand the
    /// current block over when it left the view.
    pub(in crate::review) fn scrolled(&mut self, offset: f32, view: f32, content: f32) {
        if self.nav.scroll.scrolled(offset, view, content) {
            if self.nav.focus.mark() > 0.0 {
                self.follow_line(offset);
            } else {
                self.follow_view();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ScrollState;

    /// A view 100 high over 1000 of content, at the top.
    fn view() -> ScrollState {
        let mut s = ScrollState::default();
        s.scrolled(0.0, 100.0, 1000.0);
        s
    }

    #[test]
    fn the_latest_move_asked_for_in_a_frame_wins() {
        let mut s = view();
        s.jump(300.0);
        s.glide_to(600.0, 0.0, 0.0);
        assert_eq!(s.step(0.0, false), Some(600.0));
        assert_eq!(s.step(0.0, false), None);

        let mut s = view();
        s.glide_to(600.0, 0.0, 1.0);
        s.jump(300.0);
        assert_eq!(s.step(0.5, false), Some(300.0));
        assert_eq!(s.step(1.0, false), None);
    }
}

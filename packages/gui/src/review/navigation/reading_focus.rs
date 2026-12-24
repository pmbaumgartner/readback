//! Reading focus tracks a rendered line independently of the block used for comments.
use super::{Layout, Point, Reveal, Review};
use crate::Direction;
use crate::review::coordinates::{content_y, document_y};
use crate::theme::{
    BRACKET, BRACKET_OFFSET, BRACKET_STROKE, BRACKET_STROKE_CUE, MOTION_FAST, MOTION_NUDGE,
    MOTION_NUDGE_REDUCED, Palette, READING_FOCUS_INK, space,
};
use egui::{Context, Id, Rect, Role, Sense, Ui, Vec2, WidgetInfo, accesskit, pos2};

pub(in crate::review) fn is_on(ctx: &Context) -> bool {
    crate::preferences::get(ctx).reading_focus
}

pub(super) fn toggle(ctx: &Context) {
    crate::preferences::update(ctx, |p| p.reading_focus = !p.reading_focus);
}

#[derive(Clone, Copy)]
struct Line {
    block: usize,
    point: Option<Point>,
    rect: Rect,
}

/// Rows in screen order, extended as the document is laid out. A table row
/// may have several galleys side by side but gets only one stop per height.
#[derive(Default)]
pub(super) struct Focus {
    layout: Option<u64>,
    runs: usize,
    lines: Vec<Line>,
    current: Option<Line>,
    height: f32,
}

impl Focus {
    pub(super) fn mark(&self) -> f32 {
        self.height * 0.4
    }

    fn update(&mut self, layout: &Layout) {
        if self.layout != Some(layout.id) {
            self.lines.clear();
            self.runs = 0;
            self.layout = Some(layout.id);
        }
        let start = self.lines.len();
        for (run, r) in layout.runs.iter().enumerate().skip(self.runs) {
            let Some(block) = r.block else { continue };
            let mut ch = 0;
            for row in &r.galley.rows {
                if row.glyphs.iter().any(|g| !g.chr.is_whitespace()) {
                    self.lines.push(Line {
                        block,
                        point: Some(Point { run, ch }),
                        rect: row.rect().translate(r.pos.to_vec2()),
                    });
                }
                ch += row.glyphs.len() + usize::from(row.ends_with_newline);
            }
        }
        self.runs = layout.runs.len();
        self.lines[start..].sort_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y));
    }

    fn first(&self, block: usize, rect: Rect) -> Line {
        let i = self
            .lines
            .partition_point(|l| l.rect.center().y < rect.top());
        self.lines
            .get(i)
            .filter(|l| l.rect.center().y <= rect.bottom())
            .map_or(
                Line {
                    block,
                    rect,
                    point: None,
                },
                |l| Line { block, ..*l },
            )
    }

    /// Paragraph gaps and headings have different heights. Keep a shade
    /// change outside the row box so it never cuts through a glyph.
    fn boundary(&self, y: f32) -> f32 {
        let i = self.lines.partition_point(|line| line.rect.center().y < y);
        let end = self.lines.get(i).map_or(y, |l| y.min(l.rect.top()));
        self.lines[..i]
            .last()
            .map_or(end, |l| end.max(l.rect.bottom()))
    }
}

impl Review {
    /// Extra scroll space keeps the first and last lines at the same height.
    pub(in crate::review) fn focus_padding(&self) -> (f32, f32) {
        (self.nav.focus.mark(), self.nav.focus.height)
    }

    pub(super) fn prepare_focus(&mut self, ctx: &Context, height: f32) {
        let previous = self.nav.focus.height;
        if self.read_only || !is_on(ctx) {
            if previous > 0.0 {
                // At the document edges removing the extra scroll room would
                // move the text. Keep it until the reader next moves.
                if self.nav.pending.is_empty()
                    && previous == height
                    && self.nav.focus.layout == self.session.layout().map(|l| l.id)
                    && !super::scroll::scrolling_by_hand(ctx, self.viewport)
                {
                    return;
                }
                self.nav
                    .scroll
                    .remove_padding(self.nav.focus.mark(), previous);
                self.nav.focus = Focus::default();
            }
            return;
        }
        if previous == 0.0 {
            self.follow_view();
        }
        self.nav.focus.height = height;
        let Some(block) = self.session.current else {
            return;
        };
        let last = self.nav.focus.current.filter(|line| line.block == block);
        let Some(layout) = self.session.layout() else {
            return;
        };
        if last.is_some() && previous == height && self.nav.focus.layout == Some(layout.id) {
            return;
        }
        self.session.extend_to_block(ctx, block);
        let Some(layout) = self.session.layout() else {
            return;
        };
        let point = last
            .and_then(|l| l.point)
            .or_else(|| self.session.text_selection.caret());
        let at = point.and_then(|p| {
            let r = layout.runs.get(p.run)?;
            (r.block == Some(block)).then(|| r.anchor_line(p.ch, layout.size.x).rect)
        });
        // A task save or Undo replaces the layout without moving the line.
        // Preserve the tapped line's screen position, even away from the pin.
        if previous == height
            && !self.snap
            && let (Some(last), Some(at)) = (last, at)
            && last.rect.y_range() == at.y_range()
            && layout.task_for_block(block).is_some()
        {
            self.nav.focus.update(layout);
            return;
        }
        self.pin_rect(ctx, at.unwrap_or(layout.blocks[block]));
        if let (Some(_), Some(line)) = (at, &mut self.nav.focus.current) {
            // Keep the original word across successive resizes.
            line.point = point;
        }
    }

    /// Follow a tapped task in place. A keyboard toggle on a continuation
    /// line already has the right line marked.
    pub(in crate::review) fn mark_task_here(&mut self, ctx: &Context, block: usize) {
        self.session.current = Some(block);
        if is_on(ctx)
            && !self
                .nav
                .focus
                .current
                .is_some_and(|line| line.block == block)
            && let Some(layout) = self.session.layout()
        {
            self.nav.focus.update(layout);
            self.nav.focus.current = Some(self.nav.focus.first(block, layout.blocks[block]));
        }
    }

    pub(super) fn pin_rect(&mut self, ctx: &Context, rect: Rect) {
        let (Some(layout), Some(block)) = (self.session.layout(), self.session.current) else {
            return;
        };
        self.nav.focus.update(layout);
        let line = self.nav.focus.first(block, rect);
        self.pin(ctx, line);
    }

    fn pin(&mut self, ctx: &Context, line: Line) {
        self.nav.focus.current = Some(line);
        // Content starts one mark-height below the viewport's scroll origin.
        self.jump(ctx, content_y(line.rect.center().y));
    }

    pub(super) fn step_line(&mut self, ctx: &Context, direction: Direction) {
        let Some(current) = self.nav.focus.current else {
            return;
        };
        let Some(layout) = self.session.layout() else {
            return;
        };
        self.nav.focus.update(layout);
        let lines = &self.nav.focus.lines;
        let next = match direction {
            Direction::Forward => {
                lines.get(lines.partition_point(|l| l.rect.center().y < current.rect.bottom()))
            }
            Direction::Back => lines
                .partition_point(|l| l.rect.center().y <= current.rect.top())
                .checked_sub(1)
                .and_then(|i| lines.get(i)),
        };
        if let Some(&line) = next {
            self.session.current = Some(line.block);
            self.session.text_selection.select(None);
            self.nav.reveal = Some(Reveal::Page);
            self.pin(ctx, line);
        }
    }

    /// A wheel or page scroll is free to stop between rows. Follow the nearest
    /// line without initiating another scroll, so the next arrow starts there.
    pub(super) fn follow_line(&mut self, offset: f32) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let focus = &mut self.nav.focus;
        let y = document_y(offset);
        if focus
            .current
            .is_some_and(|l| (l.rect.center().y - y).abs() < 1.5)
        {
            return;
        }
        focus.update(layout);
        let i = focus.lines.partition_point(|l| l.rect.center().y < y);
        if let Some(&line) = focus.lines[i.saturating_sub(1)..]
            .iter()
            .take(2)
            .min_by(|a, b| {
                (a.rect.center().y - y)
                    .abs()
                    .total_cmp(&(b.rect.center().y - y).abs())
            })
        {
            focus.current = Some(line);
            self.session.current = Some(line.block);
        }
    }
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

    /// The same veil covers text, marks, list bullets and code backgrounds.
    /// Stop at the edge of the document column so the rail stays interactive.
    fn fade_context(&self, ui: &Ui, p: &Palette, line: Rect, width: f32) {
        let clip = ui.clip_rect();
        let left = self.origin.0.x - space::S5;
        let right = self.origin.0.x + width + space::S5;
        let veil = |top: f32, bottom: f32, ink: f32| {
            let band = Rect::from_x_y_ranges(left..=right, top..=bottom).intersect(clip);
            if band.is_positive() {
                ui.painter()
                    .rect_filled(band, 0.0, p.surface.gamma_multiply(1.0 - ink));
            }
        };
        let h = crate::prose::Prose::current(ui.ctx()).line_height();
        let [near, mid, far] = READING_FOCUS_INK;
        let boundary = |y| self.origin.0.y + self.nav.focus.boundary(y);
        let (a, b) = (line.top(), line.bottom());
        let (above, below) = (boundary(a - h), boundary(b + h));
        let (top, bottom) = (boundary(a - 2.0 * h), boundary(b + 2.0 * h));
        veil(clip.top(), top, far);
        veil(top, above, mid);
        veil(above, self.origin.0.y + a, near);
        veil(self.origin.0.y + b, below, near);
        veil(below, bottom, mid);
        veil(bottom, clip.bottom(), far);
    }

    /// A parent's navigation block contains all its children. Keep its task's
    /// bracket above them so the keyboard shortcut identifies a single box.
    fn reading_rect(&self, ctx: &Context, layout: &Layout, block: usize) -> Rect {
        if let Some(line) = self.nav.focus.current.filter(|_| is_on(ctx)) {
            return line.rect;
        }
        let mut rect = layout.blocks[block];
        if self
            .session
            .parsed
            .blocks
            .get(block + 1)
            .is_some_and(|b| b.parent == Some(block))
            && layout.task_for_block(block).is_some()
        {
            rect.max.y = rect.max.y.min(layout.blocks[block + 1].min.y);
        }
        rect
    }

    pub(in crate::review) fn paint_navigation(&mut self, ui: &Ui, p: &Palette) {
        self.marked_task = None;
        let Some(layout) = self.session.layout() else {
            return;
        };
        let Some(current) = self.session.current else {
            return;
        };
        let ctx = ui.ctx();
        let painter = ui.painter();
        let focus = self.nav.focus.current.filter(|_| is_on(ctx));
        let block = self.reading_rect(ctx, layout, current);
        if !block.is_positive() {
            return;
        }
        if focus.is_some() {
            self.fade_context(ui, p, block, layout.size.x);
        }
        let now = ctx.input(|i| i.time);
        let reduce = crate::platform::motion::is_reduced(ctx);
        let motion = if reduce || self.snap || focus.is_some() {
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
            if (reduce || focus.is_some()) && t < MOTION_NUDGE_REDUCED {
                stroke = BRACKET_STROKE_CUE;
                ctx.request_repaint();
            } else if !reduce && focus.is_none() && t < MOTION_NUDGE {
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
        crate::ui::Bracket::Open.paint(painter, bar, stroke, p.focus);
        if bar.intersects(ui.clip_rect())
            && (top - block.min.y).abs() < 1.0
            && (bottom - block.max.y).abs() < 1.0
        {
            self.marked_task = layout.task_for_block(current);
        }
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

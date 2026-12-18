//! Painting Review: block decorations, review marks, the composer's range, the selection
//! and the text, with an AccessKit label per run.
use super::{
    Review,
    coordinates::Coordinates,
    diagrams::{self, Rendered},
    layout::{Deco, Href, Layout, Run},
};
use crate::{
    prose::Prose,
    rects,
    theme::{
        CODE_PAD, Palette, Tone,
        reading::{MARK_UNDERLINE_RISE, TICK_BEND, TICK_INSET, TICK_LIFT, UNDERLINE},
        stroke,
    },
};
use egui::{
    Color32, Galley, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, emath::GuiRounding, pos2,
    vec2,
};
use readback_core::source_map::CharSpan;
use readback_core::{MarkKind, SourceRange};
use std::{borrow::Cow, sync::Arc};

impl Review {
    pub(super) fn paint(&self, ui: &mut Ui, p: &Palette) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let painter = ui.painter().clone();
        let clip = ui.clip_rect();
        for (index, deco) in layout.decos.iter().enumerate() {
            paint_deco(ui, p, deco, self.origin, index);
        }
        let code_pad = Prose::current(ui.ctx()).scale(CODE_PAD);
        let composer = self.composer_range();
        for (ri, run) in layout.runs.iter().enumerate() {
            let rect = self.origin.screen_rect(run.rect());
            if !rect.intersects(clip) {
                continue;
            }
            let base = self.origin.screen_pos(run.pos).to_vec2();
            let galley = current_galley(ui, &run.galley);
            // Under the text, bottom to top: inline code, review marks, the composer's
            // range, find matches, then the selection.
            let fill = |r: Rect, color| {
                painter.rect_filled(r.translate(base), 0.0, color);
            };
            for r in code_rects(&galley, run, code_pad) {
                fill(r, p.surface_subtle);
            }
            self.paint_marks(&painter, p, &galley, run);
            if let Some(range) = composer {
                for r in composer_rects(&galley, run, range) {
                    fill(r, p.comment_highlight_strong);
                }
            }
            for (a, b, current) in self.find.in_run(ri) {
                let color = if current {
                    p.text_selection
                } else {
                    p.find_match
                };
                for r in rects::chars(&galley, a, b) {
                    fill(r, color);
                }
            }
            if let Some(chars) = self
                .session
                .text_selection
                .selection()
                .and_then(|s| s.chars_in(layout, ri))
            {
                for r in rects::chars(&galley, chars.start, chars.end) {
                    fill(r, p.text_selection);
                }
            }
            painter.galley(rect.min, galley, p.text);
            self.expose_run(ui, layout, ri);
        }
        self.paint_navigation(ui, p);
    }

    /// Review marks' fills, strong for the active or previewed thread, whose comment
    /// highlights are also underlined.
    fn paint_marks(&self, painter: &Painter, p: &Palette, galley: &Galley, run: &Run) {
        let base = self.origin.screen_pos(run.pos).to_vec2();
        for m in &run.marks {
            let active = m.item.is_some()
                && (m.item == self.session.active_item() || m.item == self.rail_state.hovered);
            let kind = m.kind;
            let fill = match (kind, active) {
                (MarkKind::Highlight, false) => p.comment_highlight,
                (MarkKind::Highlight, true) => p.comment_highlight_strong,
                (MarkKind::Addition | MarkKind::SubstitutionReplacement, false) => p.addition_fill,
                (MarkKind::Addition | MarkKind::SubstitutionReplacement, true) => {
                    p.addition_fill_active
                }
                (_, false) => p.deletion_fill,
                (_, true) => p.deletion_fill_active,
            };
            for r in rects::ink(galley, m.chars.start, m.chars.end) {
                let r = r.translate(base);
                painter.rect_filled(r, 0.0, fill);
                if active && kind == MarkKind::Highlight {
                    painter.line_segment(
                        [
                            r.left_bottom() - vec2(0.0, MARK_UNDERLINE_RISE),
                            r.right_bottom() - vec2(0.0, MARK_UNDERLINE_RISE),
                        ],
                        Stroke::new(UNDERLINE, p.tone(Tone::Comment).tone),
                    );
                }
            }
        }
    }

    /// Expose a run's drawn text and its links to AccessKit, so tests and agents can
    /// find them, and mark the current block's run and the runs reading focus dims.
    fn expose_run(&self, ui: &Ui, layout: &Layout, ri: usize) {
        let run = &layout.runs[ri];
        let rect = self.origin.screen_rect(run.rect());
        let id = Id::NULL.with(("review-run", ri));
        let r = ui.interact(rect, id, Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, run_label(run)));
        // Links are hover-only here: Review's own pointer handling follows them, so a
        // drag that starts on a link still selects.
        for (li, link) in run.links.iter().enumerate() {
            let Some(r) = run.link_rects(link).reduce(Rect::union) else {
                continue;
            };
            let name = match link.href {
                Href::Footnote(_) => format!("Footnote {}", run.link_text(link)),
                Href::Url(_) => run.link_text(link),
            };
            let response = ui.interact(
                self.origin.screen_rect(r),
                Id::NULL.with(("review-link", ri, li)),
                Sense::hover(),
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &name));
            self.link_hover(ui, response, link, &name);
        }
        if self.in_current(layout, ri) {
            super::navigation::set_aria_current(ui.ctx(), id);
        }
        if run.block.is_some_and(|b| self.dimmed(ui.ctx(), b)) {
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_description("Dimmed by reading focus");
            });
        }
    }
}

/// The gap between a substitution's two halves is drawn, but has no character
/// in the source map. Spell it out so a screen reader doesn't join the words.
fn run_label(run: &Run) -> Cow<'_, str> {
    let text = &run.galley.job.text;
    let mut chars = text.chars();
    let mut label = String::new();
    let mut start = 0;
    for pair in run.marks.windows(2) {
        let (old, new) = (&pair[0], &pair[1]);
        if old.kind == MarkKind::SubstitutionOriginal
            && new.kind == MarkKind::SubstitutionReplacement
            && old.chars.end == new.chars.start
        {
            label.extend(chars.by_ref().take(new.chars.start - start));
            label.push_str(" replaced by ");
            start = new.chars.start;
        }
    }
    if label.is_empty() {
        return Cow::Borrowed(text);
    }
    label.push_str(chars.as_str());
    Cow::Owned(label)
}

/// A galley as egui's cache holds it this frame: the font atlas can be reset, and a
/// galley laid out before then would draw stale glyphs.
fn current_galley(ui: &Ui, galley: &Galley) -> Arc<Galley> {
    ui.ctx().fonts_mut(|f| f.layout_job((*galley.job).clone()))
}

/// One block decoration, placed by the document's origin.
fn paint_deco(ui: &Ui, p: &Palette, deco: &Deco, origin: Coordinates, index: usize) {
    let painter = ui.painter();
    match deco {
        Deco::Fill(r, c) => {
            painter.rect_filled(origin.screen_rect(*r), 0.0, *c);
        }
        Deco::Outline(r, s) => {
            painter.rect_stroke(origin.screen_rect(*r), 0.0, *s, StrokeKind::Inside);
        }
        Deco::Text(g, pos) => {
            let at = origin.screen_pos(*pos);
            if Rect::from_min_size(at, g.size()).intersects(ui.clip_rect()) {
                painter.galley(at, current_galley(ui, g), p.text_secondary);
            }
        }
        Deco::Disc(c, r) => {
            painter.circle_filled(origin.screen_pos(*c), *r, p.text_secondary);
        }
        Deco::Image(r, uri, alt) => {
            let r = origin.screen_rect(*r);
            if r.intersects(ui.clip_rect()) {
                egui::Image::new(uri.as_str()).paint_at(ui, r);
                let id = Id::NULL.with(("review-image", index));
                ui.interact(r, id, Sense::hover())
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, alt));
            }
        }
        Deco::Checkbox(r, checked, name) => {
            paint_checkbox(ui, p, origin.screen_rect(*r), (*checked, name), index);
        }
        Deco::Icon(r, icon, color) => {
            icon.paint(ui, origin.screen_pos(r.center()), r.width(), *color);
        }
        Deco::Diagram(r, rendered) => {
            let r = origin.screen_rect(*r);
            if r.intersects(ui.clip_rect()) {
                paint_diagram(ui, r, rendered, index);
            }
        }
        Deco::Error(g, pos) => {
            let r = Rect::from_min_size(origin.screen_pos(*pos), g.size());
            if r.intersects(ui.clip_rect()) {
                painter.galley(r.min, current_galley(ui, g), p.text);
                let id = Id::NULL.with(("review-diagram-error", index));
                ui.interact(r, id, Sense::hover())
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, g.text()));
            }
        }
    }
}

/// A diagram's pixels, at the size it is drawn so its text stays sharp, as an image
/// named for assistive technology. Pixels that cannot be made leave the rect empty.
fn paint_diagram(ui: &Ui, r: Rect, rendered: &Arc<Rendered>, index: usize) {
    let ctx = ui.ctx();
    let ppp = ctx.pixels_per_point();
    let r = r.round_to_pixels(ppp);
    let pixels = [r.width(), r.height()].map(|side| (side * ppp).round() as usize);
    match diagrams::texture(ctx, rendered, ctx.theme(), pixels) {
        Ok(texture) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), r, uv, Color32::WHITE);
        }
        Err(e) => {
            // Once per diagram: a failure here repeats every frame.
            let warned = Id::NULL.with(("review-diagram-warned", Arc::as_ptr(rendered)));
            if ctx.data(|d| d.get_temp::<()>(warned).is_none()) {
                log::warn!("{e:#}");
                ctx.data_mut(|d| d.insert_temp(warned, ()));
            }
        }
    }
    let id = Id::NULL.with(("review-diagram", index));
    ui.interact(r, id, Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, rendered.name()));
    if let Some(description) = rendered.description() {
        ctx.accesskit_node_builder(id, |node| node.set_description(description));
    }
}

/// A task's box, which Review shows but never changes.
fn paint_checkbox(ui: &Ui, p: &Palette, r: Rect, task: (bool, &str), index: usize) {
    let painter = ui.painter();
    let (checked, name) = task;
    let id = Id::NULL.with(("review-task", index));
    ui.interact(r, id, Sense::hover()).widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::CheckBox, false, name);
        info.selected = Some(checked);
        info
    });
    if checked {
        painter.rect_filled(r, 0.0, p.accent);
        let tick = Stroke::new(stroke::MARK, p.accent_foreground);
        let bend = r.center_bottom() + vec2(-TICK_BEND, -TICK_LIFT);
        painter.line_segment([r.left_center() + vec2(TICK_INSET, 0.0), bend], tick);
        painter.line_segment([bend, r.right_top() + vec2(-TICK_INSET, TICK_LIFT)], tick);
    } else {
        let edge = Stroke::new(stroke::HAIRLINE, p.border);
        painter.rect_stroke(r, 0.0, edge, StrokeKind::Inside);
    }
}

/// Inline code's fills, in run coordinates: they pad the text, but never past the
/// column's edges.
fn code_rects(galley: &Galley, run: &Run, pad: f32) -> Vec<Rect> {
    let width = galley.job.wrap.max_width;
    run.code
        .iter()
        .flat_map(|&(a, b)| rects::ink(galley, a, b))
        .map(|r| {
            let mut r = r.expand2(vec2(pad, 0.0));
            r.min.x = r.min.x.max(0.0);
            r.max.x = r.max.x.min(width);
            r
        })
        .collect()
}

/// The ink of each stretch of the run's characters whose source lies in the range,
/// in run coordinates.
fn composer_rects(galley: &Galley, run: &Run, SourceRange { from, to }: SourceRange) -> Vec<Rect> {
    let in_range = |s: CharSpan| s.range().is_some_and(|r| r.from >= from && r.to <= to);
    let mut out = vec![];
    let mut i = 0;
    while i < run.spans.len() {
        if !in_range(run.spans[i]) {
            i += 1;
            continue;
        }
        let a = i;
        while i < run.spans.len() && in_range(run.spans[i]) {
            i += 1;
        }
        out.extend(rects::ink(galley, a, i));
    }
    out
}

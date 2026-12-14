//! Edit's source editor. The text is one string, laid out a line at a time and only where
//! it is visible, so a keystroke costs the same in a 2 MiB document as in a short one.
mod highlight;
mod history;
mod input;
mod keys;
mod lines;
mod rows;
mod spell;

use crate::{
    Direction,
    change::Change,
    document::HistoryStep,
    find::{self, Find},
    prose::Prose,
    rects,
    theme::{self, EDIT_MIN_WRAP, FontKind, GUTTER, Palette, space, stroke, text, weight},
};
use egui::{
    Align2, Context, EventFilter, Galley, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke,
    Ui, WidgetInfo, pos2, text::CCursor, vec2,
};
use highlight::Highlighter;
use history::History;
use lines::Lines;
use rows::Rows;
use std::{ops::Range, sync::Arc};

/// Space above the first line.
const TOP: f32 = space::S7;
/// Lines laid out past the bottom of the view, so a short scroll finds them measured.
const OVERSCAN: usize = 8;

/// A selection as byte offsets; the caret is at head.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Selection {
    anchor: usize,
    head: usize,
    /// At a soft wrap, whether the caret shows at the start of the next row.
    next_row: bool,
    /// The x that moves up and down keep the caret at; only those moves set it.
    goal_x: Option<f32>,
}

impl Selection {
    fn span(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            next_row: false,
            goal_x: None,
        }
    }
    fn caret(at: usize) -> Self {
        Self::span(at, at)
    }
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// A line laid out this frame: its top in content space and its galley.
struct Visible {
    line: usize,
    y: f32,
    galley: Arc<Galley>,
}

pub struct SourceEditor {
    visible_lines: Range<usize>,
    id: crate::widget_id::WidgetId,
    lines: Lines,
    /// Rows each line wraps to: measured once laid out, estimated before.
    rows: Rows,
    /// The wrap width, text and pixels per point the rows are for, and how many
    /// monospace columns fit.
    wrap: f32,
    prose: Prose,
    ppp: f32,
    columns: usize,
    highlighter: Highlighter,
    history: History,
    find: Find,
    sel: Selection,
    revision: u64,
    /// The edits made since [`SourceEditor::show`] last handed them over.
    changes: Vec<Change>,
    focus_requested: bool,
    /// Frames left to bring the caret into view (estimates settle over two frames).
    reveal: u8,
    /// Escape was pressed: the next Tab leaves the editor.
    escaped: bool,
    /// Points to add to the scroll offset next frame.
    scroll_by: f32,
    offset: f32,
    view_height: f32,
    /// One row's height as egui lays it out (rounded to the pixel grid), measured by
    /// [`SourceEditor::set_wrap`].
    row_height: f32,
}

impl SourceEditor {
    pub fn text(&self) -> &str {
        self.lines.as_str()
    }
    /// Take another program's text, keeping the caret and leaving the change out of undo.
    pub fn load(&mut self, text: &str) {
        let Some(change) = Change::diff(self.lines.as_str(), text) else {
            return;
        };
        self.apply(&change);
        self.history.outside(&change);
        self.sel = Selection::span(
            self.snap_offset(change.map(self.sel.anchor)),
            self.snap_offset(change.map(self.sel.head)),
        );
    }
    /// Put the caret at a byte offset and bring it into view.
    pub fn set_caret(&mut self, byte: usize) {
        self.select(Selection::caret(self.snap_offset(byte)));
    }
    /// The caret's byte offset.
    pub fn caret(&self) -> usize {
        self.sel.head
    }
    /// Take the keyboard focus on the next frame.
    pub fn focus(&mut self) {
        self.focus_requested = true;
    }
    /// Color the text from a parse of it as it is now.
    pub(crate) fn color_from(&mut self, parse: &Arc<readback_core::ReviewDocument>) {
        self.highlighter.set_parse(parse);
    }
}

impl SourceEditor {
    pub fn new(text: &str) -> Self {
        let lines = Lines::new(text.to_owned());
        let n = lines.count();
        Self {
            id: Default::default(),
            visible_lines: 0..0,
            lines,
            rows: Rows::new(vec![1; n]),
            wrap: 0.0,
            prose: Prose::default(),
            ppp: 0.0,
            columns: 1,
            highlighter: Highlighter::default(),
            history: History::default(),
            find: Find::with_replace(),
            sel: Selection::default(),
            revision: 0,
            changes: vec![],
            focus_requested: true,
            reveal: 0,
            escaped: false,
            scroll_by: 0.0,
            offset: 0.0,
            view_height: 600.0,
            row_height: Prose::default().line_height(),
        }
    }

    /// A byte offset in the text, moved back onto a char boundary and off the middle of a
    /// CRLF line break.
    fn snap_offset(&self, byte: usize) -> usize {
        let text = self.lines.as_str();
        let mut byte = byte.min(text.len());
        while !text.is_char_boundary(byte) {
            byte -= 1;
        }
        if text[..byte].ends_with('\r') && text[byte..].starts_with('\n') {
            byte - 1
        } else {
            byte
        }
    }

    /// Estimated rows for lines not laid out yet.
    fn estimates(&self, lines: Range<usize>) -> Vec<u32> {
        lines
            .map(|i| {
                self.lines
                    .line(i)
                    .chars()
                    .count()
                    .div_ceil(self.columns)
                    .max(1) as u32
            })
            .collect()
    }

    /// Set the wrap width; when it, the text's size or face or the pixel grid changed,
    /// measure a row again and put every line's rows back to an estimate.
    fn set_wrap(&mut self, ctx: &Context, p: &Palette, wrap: f32) {
        let (prose, ppp) = (self.highlighter.prose, ctx.pixels_per_point());
        if (wrap, prose, ppp) == (self.wrap, self.prose, self.ppp) {
            return;
        }
        let (mono, _) = theme::face(prose.mono_font(), prose.size, weight::REGULAR, false);
        let advance = ctx.fonts_mut(|f| f.glyph_width(&mono, '0'));
        (self.wrap, self.prose, self.ppp) = (wrap, prose, ppp);
        self.columns = ((wrap / advance).floor() as usize).max(1);
        self.rows = Rows::new(self.estimates(0..self.lines.count()));
        // Every line is set at the same line height, so any line's first row measures one.
        let galley = self.layout(ctx, p, 0);
        self.row_height = galley
            .rows
            .first()
            .map_or(self.row_height, |r| r.rect().height());
    }

    /// A line laid out, without recording its height.
    fn layout(&mut self, ctx: &Context, p: &Palette, line: usize) -> Arc<Galley> {
        let content = self.lines.start(line)..self.lines.end(line);
        let (mut job, fills) = (self.highlighter).line_job(self.lines.as_str(), content, p);
        job.wrap.max_width = self.wrap;
        let mut galley = ctx.fonts_mut(|f| f.layout_job(job));
        for (chars, color) in fills {
            let rects = rects::ink_by_row(&galley, chars.start, chars.end);
            rects::fill_under_glyphs(&mut galley, &rects, color);
        }
        galley
    }

    /// Every change to the text goes through here.
    fn apply(&mut self, change: &Change) {
        (self.highlighter).edited(change.at, change.removed.len(), change.inserted.len());
        let (replaced, count) = self.lines.replace(
            change.at..change.at + change.removed.len(),
            &change.inserted,
        );
        let first = replaced.start;
        // An edit inside one line keeps its rows and counts as measured, so laying it out
        // again grows it downward instead of moving the view.
        if replaced.len() != 1 || count != 1 || !self.visible_lines.contains(&first) {
            self.rows
                .splice(replaced, self.estimates(first..first + count));
        }
        self.revision += 1;
        self.find.edited(self.lines.as_str(), change, self.revision);
    }

    /// Take a new selection, which ends the typing group and comes into view.
    fn select(&mut self, sel: Selection) {
        self.history.close_group();
        self.sel = sel;
        self.reveal = 2;
    }

    /// A change the user made, and the selection after it. Typing joins the typing before
    /// it in one undo step.
    fn edit(&mut self, change: Change, sel: Selection, typing: bool) {
        self.apply(&change);
        self.changes.push(change.clone());
        self.history.record(change, typing);
        self.sel = sel;
        self.reveal = 2;
    }

    /// Replace a range of the text, as `edit` does, with the caret after.
    fn replace(&mut self, range: Range<usize>, with: &str, caret: usize, typing: bool) {
        let change = Change {
            at: range.start,
            removed: self.text()[range].to_owned(),
            inserted: with.to_owned(),
        };
        self.edit(change, Selection::caret(caret), typing);
    }

    fn replace_selection(&mut self, with: &str, typing: bool) {
        let range = self.sel.range();
        if range.is_empty() && with.is_empty() {
            return;
        }
        let typing = typing && (range.is_empty() || with.is_empty());
        self.replace(range.clone(), with, range.start + with.len(), typing);
    }

    fn step_history(&mut self, step: HistoryStep) {
        if let Some(change) = self.history.step(step) {
            self.apply(&change);
            self.select(Selection::caret(change.at + change.inserted.len()));
            self.changes.push(change);
        }
    }

    /// Our history and find replace egui's, so their keys are taken before anything sees them.
    fn commands(&mut self, ctx: &Context, focused: bool) {
        use crate::shortcuts::{REDO, UNDO};
        let can_undo = focused || !ctx.text_edit_focused();
        let (redo, undo) = ctx.input_mut(|i| {
            (
                can_undo && i.consume_shortcut(&REDO),
                can_undo && i.consume_shortcut(&UNDO),
            )
        });
        if redo {
            self.step_history(HistoryStep::Redo);
        } else if undo {
            self.step_history(HistoryStep::Undo);
        }
        let (lines, sel) = (&self.lines, self.sel);
        let seed = || lines.as_str()[sel.range()].to_owned();
        if let Some(action) = self.find.shortcuts(ctx, seed) {
            self.find_action(action);
        }
    }

    fn find_action(&mut self, action: find::Action) {
        self.find.refresh(self.lines.as_str(), self.revision);
        match action {
            find::Action::Step(direction) => {
                if let Some(range) = self.find.step(self.sel.head, direction) {
                    self.select(Selection::span(range.start, range.end));
                }
            }
            find::Action::Replace => {
                if let Some(change) = self.find.replace_current(self.text()) {
                    let caret = Selection::caret(change.at + change.inserted.len());
                    self.edit(change, caret, false);
                    self.find.search(self.lines.as_str(), self.revision);
                }
                self.find_action(find::Action::Step(Direction::Forward));
            }
            find::Action::ReplaceAll => {
                if let Some(change) = self.find.replace_all(self.text()) {
                    let caret = Selection::caret(change.at + change.inserted.len());
                    self.edit(change, caret, false);
                    self.find.search(self.lines.as_str(), self.revision);
                }
            }
            find::Action::Close => {
                self.find.close();
                self.focus_requested = true;
            }
        }
    }

    /// The editor, for a frame; the edits made in it, in order, for the document to make.
    /// Text from elsewhere comes in through [`SourceEditor::load`].
    pub fn show(&mut self, ui: &mut Ui, p: &Palette) -> Vec<Change> {
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.focus_requested) {
            ctx.memory_mut(|m| m.request_focus(self.id.0));
        }
        let focused = ctx.memory(|m| m.has_focus(self.id.0));
        if focused {
            // Arrows and Tab stay with the editor; Escape, then Tab, leaves it.
            let filter = EventFilter {
                tab: !self.escaped,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ctx.memory_mut(|m| m.set_focus_lock_filter(self.id.0, filter));
        } else {
            self.escaped = false;
        }
        self.commands(&ctx, focused);
        let prose = Prose::current(&ctx);
        if prose != self.highlighter.prose {
            // Lines are measured again at the new size; keep the caret in view.
            self.highlighter.prose = prose;
            self.reveal = 2;
        }
        let column = crate::prose::column(ui, prose, false);
        let doc_x = column.x.max(GUTTER + space::S6);
        if self.find.is_open() {
            self.find.refresh(self.lines.as_str(), self.revision);
            if let Some(action) = self.find.panel(ui, p) {
                self.find_action(action);
            }
        }
        self.set_wrap(
            &ctx,
            p,
            column
                .width
                .min(ui.available_width() - doc_x - space::S7)
                .max(EDIT_MIN_WRAP),
        );
        self.highlighter.sweep(4096);
        // Asked again: opening find this frame moves focus to its field.
        if ctx.memory(|m| m.has_focus(self.id.0)) {
            self.keys(&ctx, p);
        }
        let mut scroll = ScrollArea::vertical()
            .id_salt(self.id.0)
            .auto_shrink(false)
            .scroll_source(egui::containers::scroll_area::ScrollSource {
                drag: egui::containers::scroll_area::DragScroll::Never,
                ..Default::default()
            });
        if self.scroll_by != 0.0 {
            scroll = scroll.vertical_scroll_offset((self.offset + self.scroll_by).max(0.0));
            self.scroll_by = 0.0;
        }
        let out = scroll.show_viewport(ui, |ui, viewport| self.view(ui, p, viewport, doc_x));
        self.offset = out.state.clamped_offset().y;
        // A scroll or reveal left for the next frame needs that frame.
        if self.scroll_by != 0.0 || self.reveal > 0 {
            ctx.request_repaint();
        }
        std::mem::take(&mut self.changes)
    }

    /// Lay out the visible lines, take pointer input, and paint.
    fn view(&mut self, ui: &mut Ui, p: &Palette, viewport: Rect, doc_x: f32) {
        let ctx = ui.ctx().clone();
        self.view_height = viewport.height();
        let height = TOP + self.rows.total() as f32 * self.row_height + viewport.height() * 0.5;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let response = ui
            .interact(rect, self.id.0, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Text);
        let (visible, shift) =
            self.layout_visible(&ctx, p, viewport.min.y - TOP, viewport.max.y - TOP);
        self.scroll_by += shift;
        let origin = rect.min + vec2(doc_x, TOP - shift);
        self.visible_lines = visible
            .first()
            .zip(visible.last())
            .map_or(0..0, |(first, last)| first.line..last.line + 1);
        self.pointer(ui, &response, &visible, origin);
        self.paint(ui, p, &visible, origin);
        self.show_caret(ui, p, &visible, origin);
        let (top, bottom) = (viewport.min.y - TOP + shift, viewport.max.y - TOP + shift);
        response.widget_info(|| {
            let shown = visible
                .iter()
                .filter(|v| v.y < bottom && v.y + v.galley.size().y > top)
                .map(|v| self.lines.line(v.line))
                .collect::<Vec<_>>()
                .join("\n");
            let mut info = WidgetInfo::text_edit(true, "", &shown, "Markdown source");
            info.role = Role::MultilineTextInput;
            info.label = Some("Markdown source".into());
            info
        });
    }

    /// Lay out lines from the top of the view to a little past its bottom, recording their
    /// rows. Returns them, and how far the view must move to keep its first line that was
    /// already measured where it was.
    fn layout_visible(
        &mut self,
        ctx: &Context,
        p: &Palette,
        top: f32,
        bottom: f32,
    ) -> (Vec<Visible>, f32) {
        let first = self.rows.line_at((top.max(0.0) / self.row_height) as u32);
        let mut y = self.rows.before(first) as f32 * self.row_height;
        let (mut shift_rows, mut anchored, mut past) = (0i64, false, 0);
        let mut visible = vec![];
        for line in first..self.lines.count() {
            let galley = self.layout(ctx, p, line);
            let rows = galley.rows.len() as u32;
            let estimated = self.rows.measure(line, rows);
            if !anchored {
                match estimated {
                    Some(change) => shift_rows += change,
                    None => anchored = true,
                }
            }
            visible.push(Visible { line, y, galley });
            y += rows as f32 * self.row_height;
            if y > bottom {
                past += 1;
                if past > OVERSCAN {
                    break;
                }
            }
        }
        let shift = if anchored {
            shift_rows as f32 * self.row_height
        } else {
            0.0
        };
        (visible, shift)
    }

    fn paint(&self, ui: &Ui, p: &Palette, visible: &[Visible], origin: Pos2) {
        let painter = ui.painter();
        let sel = self.sel.range();
        let head_line = self.lines.line_of(self.sel.head);
        let (gutter_font, _) = theme::face(FontKind::Mono, text::MD, weight::REGULAR, false);
        for v in visible {
            let pos = origin + vec2(0.0, v.y);
            // Find matches and the selection go inside the galley, over the code and
            // review fills its sections carry.
            let mut galley = v.galley.clone();
            let mut fill = |a, b, newline, color| {
                let rects = rects::chars_by_row(&galley, a, b, newline);
                rects::fill_under_glyphs(&mut galley, &rects, color);
            };
            let (start, end) = (self.lines.start(v.line), self.lines.end(v.line));
            for (a, b, current) in self.find.in_span(self.text(), start..end) {
                let color = if current {
                    p.text_selection
                } else {
                    p.find_match
                };
                fill(a, b, false, color);
            }
            if !sel.is_empty() && sel.start <= end && sel.end > start {
                let line = self.lines.line(v.line);
                let ch = |b: usize| line[..b.clamp(start, end) - start].chars().count();
                fill(ch(sel.start), ch(sel.end), sel.end > end, p.text_selection);
            }
            painter.galley(pos, galley, p.text);
            let number = if v.line == head_line {
                p.text_secondary
            } else {
                p.text_muted
            };
            painter.text(
                pos2(pos.x - space::S6, pos.y + self.row_height / 2.0),
                Align2::RIGHT_CENTER,
                (v.line + 1).to_string(),
                gutter_font.clone(),
                number,
            );
        }
    }

    /// The galley cursor for a byte offset on a line.
    fn cursor(&self, line: usize, at: usize) -> CCursor {
        let index = self.lines.line(line)[..at.min(self.lines.end(line)) - self.lines.start(line)]
            .chars()
            .count();
        CCursor {
            index: index.into(),
            prefer_next_row: self.sel.next_row,
        }
    }

    /// The byte offset of a char index on a line.
    fn byte(&self, line: usize, index: usize) -> usize {
        let text = self.lines.line(line);
        self.lines.start(line)
            + text
                .char_indices()
                .nth(index)
                .map_or(text.len(), |(b, _)| b)
    }

    /// Keep the caret in view; while the editor has focus, draw it and tell the platform
    /// where it is, for IME windows.
    fn show_caret(&mut self, ui: &Ui, p: &Palette, visible: &[Visible], origin: Pos2) {
        let focused = ui.memory(|m| m.has_focus(self.id.0));
        let line = self.lines.line_of(self.sel.head);
        let caret = match visible.iter().find(|v| v.line == line) {
            Some(v) => {
                let r = v
                    .galley
                    .pos_from_cursor(self.cursor(line, self.sel.head))
                    .translate(vec2(origin.x, origin.y + v.y));
                if focused {
                    ui.painter().line_segment(
                        [r.left_top(), r.left_bottom()],
                        Stroke::new(stroke::MARK, p.text),
                    );
                }
                r
            }
            None => {
                let y = origin.y + self.rows.before(line) as f32 * self.row_height;
                Rect::from_min_size(pos2(origin.x, y), vec2(2.0, self.row_height))
            }
        };
        if self.reveal > 0 {
            self.reveal -= 1;
            // Scroll by an offset of our own: a second scroll_to_rect while egui still
            // animates the first would add to it and overshoot.
            let want = caret.expand2(vec2(0.0, self.row_height * 2.0));
            let clip = ui.clip_rect();
            if want.min.y < clip.min.y {
                self.scroll_by += want.min.y - clip.min.y;
            } else if want.max.y > clip.max.y {
                self.scroll_by += (want.max.y - clip.max.y).min(want.min.y - clip.min.y);
            }
        }
        if !focused {
            return;
        }
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: ui.clip_rect(),
                cursor_rect: caret,
                should_interrupt_composition: false,
            });
        });
    }

    /// Clicks place the caret, drags select, double and triple clicks take a word or line.
    fn pointer(&mut self, ui: &Ui, response: &Response, visible: &[Visible], origin: Pos2) {
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let Some((at, next_row)) = self.hit(visible, origin, pos) else {
            return;
        };
        let sel = if response.triple_clicked() {
            let line = self.lines.line_of(at);
            let end = if line + 1 < self.lines.count() {
                self.lines.start(line + 1)
            } else {
                self.text().len()
            };
            Selection::span(self.lines.start(line), end)
        } else if response.double_clicked() {
            let word = keys::word_at(self.text(), at);
            Selection::span(word.start, word.end)
        } else if ui.input(|i| i.pointer.primary_pressed()) && response.hovered() {
            response.request_focus();
            let anchor = if ui.input(|i| i.modifiers.shift) {
                self.sel.anchor
            } else {
                at
            };
            Selection {
                next_row,
                ..Selection::span(anchor, at)
            }
        } else {
            if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
                self.drag(ui, pos, at, next_row);
            }
            return;
        };
        // What the pointer selects is in view: revealing it could scroll under a held button.
        self.history.close_group();
        self.sel = sel;
    }

    /// A drag moves the head, scrolling while the pointer is past the view's edge.
    fn drag(&mut self, ui: &Ui, pos: Pos2, at: usize, next_row: bool) {
        self.sel = Selection {
            next_row,
            ..Selection::span(self.sel.anchor, at)
        };
        let clip = ui.clip_rect();
        let beyond = if pos.y < clip.min.y {
            clip.min.y - pos.y
        } else if pos.y > clip.max.y {
            clip.max.y - pos.y
        } else {
            0.0
        };
        if beyond != 0.0 {
            self.scroll_by -= beyond.clamp(-self.row_height * 2.0, self.row_height * 2.0);
        }
    }

    /// The byte offset under a point, from the laid-out lines.
    fn hit(&self, visible: &[Visible], origin: Pos2, pos: Pos2) -> Option<(usize, bool)> {
        let v = visible
            .iter()
            .rev()
            .find(|v| origin.y + v.y <= pos.y)
            .or(visible.first())?;
        let c = v.galley.cursor_from_pos(pos - (origin + vec2(0.0, v.y)));
        Some((self.byte(v.line, c.index.0), c.prefer_next_row))
    }
}

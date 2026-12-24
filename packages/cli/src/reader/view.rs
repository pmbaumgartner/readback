use super::{
    Depth, Mode, Notice, Palette, Reader,
    block::{Block, Counts, Display, Format, Ink},
    comments::Visibility,
    edit::EditRows,
    footer::hint,
    layout::{self, Expanded, Point, Row},
    navigation::Columns,
    pointer::Target,
    text::clean,
};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use readback_core::{ComparisonKind, Projection};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

mod panel;

impl Counts {
    /// A bar is decoration between the original strings. Keep the actual
    /// digits (including leading zeroes) and never feed bars back to search.
    fn line<'a>(&self, b: &'a Block, row: &Row, width: usize, p: &Palette) -> Option<Line<'a>> {
        let (label, value) = b.text[row.range.clone()].trim_end().rsplit_once("  ")?;
        let label = label.trim_end();
        let track = width.checked_sub(self.label_width + self.value_width + 4)?;
        let style = Style::new();
        let head = row.line == 0;
        let mut spans = vec![
            Span::styled(
                label,
                if head {
                    style.fg(p.secondary).bold()
                } else {
                    style
                },
            ),
            Span::raw(" ".repeat((self.label_width + 2).checked_sub(label.width())?)),
        ];
        if head {
            spans.push(Span::raw(" ".repeat(track)));
        } else {
            let count = u128::from(*self.values.get(row.line.checked_sub(2)?)?);
            let max = u128::from(self.peak);
            let filled = ((count * track as u128 + max / 2) / max) as usize;
            spans.push(Span::styled("━".repeat(filled), style.fg(p.heading)));
            spans.push(Span::styled(
                "─".repeat(track - filled),
                style.fg(p.hairline),
            ));
        }
        spans.push(Span::raw(
            " ".repeat((self.value_width + 2).checked_sub(value.width())?),
        ));
        spans.push(Span::styled(value, style.bold()));
        Some(Line::from(spans))
    }
}

impl Reader {
    fn view_name(&self) -> &'static str {
        match self.side {
            Projection::Original => "Original",
            Projection::Proposed => "Proposed",
        }
    }

    /// Mark the words an open note is about. A change also gets the desktop's
    /// strike or underline, so removing the color never hides which it is.
    fn passage(&self, item: usize, style: Style) -> Style {
        let p = &self.palette;
        let Some(change) = self.comparison(item) else {
            let style = style.bg(p.highlight);
            return if self.depth == Depth::None {
                style.underlined()
            } else {
                style
            };
        };
        let style = style.bg(match self.side {
            Projection::Original => p.deletion_active,
            Projection::Proposed => p.addition_active,
        });
        match self.side {
            // The page has the only copy of a rewritten original. The note
            // labels it, and a line through every word would make it hard to read.
            Projection::Original if change.kind == ComparisonKind::Rewrite => style,
            Projection::Original => style.crossed_out(),
            Projection::Proposed => style.underlined(),
        }
    }

    fn line<'a>(&'a self, b: &'a Block, row: &Row, hits: &[(Point, usize)]) -> Line<'a> {
        let base = Style::new();
        let colors = &self.palette;
        let prefix = if row.range.start == 0 {
            &b.first
        } else {
            &b.rest
        };
        let prefix = match b.display {
            Display::Code { digits } => {
                let gutter = if row.line == 0 {
                    "  ".to_string()
                } else if b.text.as_bytes()[row.range.start - 1] == b'\n' {
                    format!(" {:>digits$}  ", row.line)
                } else {
                    format!(" {:>digits$}  ", "↳")
                };
                Span::styled(gutter, base.fg(colors.muted))
            }
            Display::Alert(ink) => {
                Span::styled(prefix.as_str(), colors.prose(Format::default().ink(ink)))
            }
            _ => Span::styled(prefix.as_str(), base.fg(colors.rule)),
        };
        let mut spans = vec![prefix];
        let mut hit = hits.partition_point(|(p, end)| {
            p.block < row.block || (p.block == row.block && *end <= row.range.start)
        });
        let first = b.styles.partition_point(|(r, _)| r.end <= row.range.start);
        for (r, style) in &b.styles[first..] {
            if r.start >= row.range.end {
                break;
            }
            let mut at = r.start.max(row.range.start);
            let end = r.end.min(row.range.end);
            while at < end {
                let mut next = end;
                let mut s = colors.prose(*style);
                if let Some(&(point, to)) = hits.get(hit)
                    && point.block == row.block
                {
                    if point.byte > at {
                        next = end.min(point.byte);
                    } else {
                        next = end.min(to);
                        s = if let Some(i) = self.mode.item() {
                            self.passage(i, s.fg(colors.text))
                        } else if point == self.place.point {
                            colors.selection()
                        } else {
                            s.fg(colors.text).bg(colors.find_match).underlined()
                        };
                        if next == to {
                            hit += 1;
                        }
                    }
                }
                spans.push(Span::styled(&b.text[at..next], s));
                at = next;
            }
        }
        Line::from(spans)
    }

    /// The row at the reading mark, when line focus is showing.
    fn focus_row(&self) -> Option<usize> {
        (self.focus && self.mode == Mode::Read && self.place.marked)
            .then(|| self.page.row(self.place.point))
    }

    /// Dim everything except the passage in focus and its discussion. Work on
    /// the painted cells so syntax, figures and comments fade together.
    fn fade_context(&self, buf: &mut Buffer, area: Rect, lit: &[bool]) {
        // The gutter holds the reading mark, comment dot and continuation arrow.
        let column = area.x - 2..area.right();
        let block = self.place.point.block;
        for y in area.y..area.bottom() {
            let passage = lit[usize::from(y - area.y)];
            let thread = self
                .comments
                .rail_item(y)
                .is_some_and(|i| self.page.notes[i] == block);
            for x in 0..buf.area.width {
                if passage && column.contains(&x) || thread && x >= area.right() {
                    continue;
                }
                let cell = &mut buf[(x, y)];
                cell.fg = self.palette.faded(cell.fg);
                cell.bg = self.palette.faded(cell.bg);
                if self.depth == Depth::None {
                    cell.modifier.insert(Modifier::DIM);
                }
            }
        }
    }

    /// Outside line focus the mark covers the whole block. In line focus it
    /// follows one line, or a picture, which has no lines to follow.
    fn is_marked(&self, b: &Block, row: &Row) -> bool {
        if !self.place.marked || row.block != self.place.point.block {
            return false;
        }
        let Some(at) = self.focus_row() else {
            return true;
        };
        matches!(&b.display, Display::Image(picture) if row.line < picture.rows())
            || self.page.rows[at]
                .as_ref()
                .is_some_and(|current| current.range == row.range)
    }

    fn paint_row(
        &self,
        buf: &mut Buffer,
        area: Rect,
        (b, row): (&Block, &Row),
        hits: &[(Point, usize)],
    ) {
        let selected = self.is_marked(b, row)
            && !matches!(self.mode, Mode::Edit | Mode::Inspect { .. })
            && (self.mode.item().is_none() || hits.is_empty());
        if selected {
            buf.set_string(area.x - 1, area.y, "▎", Style::new().fg(self.palette.focus));
        }
        let p = &self.palette;
        if let Display::Image(picture) = &b.display
            && row.line < picture.rows()
        {
            let covers = self.graphics.covers(picture);
            picture.paint(buf, area, row.line, covers);
            return;
        }
        let style = Style::new();
        let decorate = !self.quiet && !selected && hits.is_empty();
        if !self.quiet
            && hits.is_empty()
            && !self.pages.plain_counts
            && let Some(counts) = &b.counts
            && let Some(line) = counts.line(b, row, area.width as usize, p)
        {
            if selected {
                buf.set_style(area, style.bg(p.selected));
            }
            buf.set_line(area.x, area.y, &line, area.width);
            return;
        }
        let fill = match b.display {
            _ if selected => Some(p.selected),
            Display::Alert(ink) => Some(p.tint(ink)),
            Display::Table { stacked: false } if row.line >= 2 && row.line.is_multiple_of(2) => {
                Some(p.inset)
            }
            Display::Code { .. } if row.line == 0 && decorate => Some(p.code),
            Display::Code { .. } => Some(p.inset),
            _ => None,
        };
        if let Some(fill) = fill {
            buf.set_style(area, Style::new().bg(fill));
        }
        let line = self.line(b, row, hits);
        buf.set_line(area.x, area.y, &line, area.width);
        if !decorate {
            return;
        }
        let (x, y, w) = (area.x, area.y, area.width);
        if b.heading == 1
            && row.range.start == 0
            && !self.page.threads.contains_key(&row.block)
            && b.references.is_empty()
        {
            buf.set_string(x - 2, y, "▌", style.fg(p.heading));
        }
        if b.heading == 2 && row.range.end == b.text.len() && line.width() + 6 < usize::from(w) {
            let start = line.width() as u16 + 2;
            buf.set_string(
                x + start,
                y,
                "─".repeat((w - start) as usize),
                style.fg(p.hairline),
            );
        }
        match b.display {
            Display::Code { .. } if row.line == 0 && row.range.start == 0 => {
                let n = b.text.lines().count().saturating_sub(1);
                let label = format!("{n} {}  ", if n == 1 { "line" } else { "lines" });
                if line.width() + 2 + label.width() <= usize::from(w) {
                    buf.set_string(
                        area.right() - label.width() as u16,
                        y,
                        label,
                        style.fg(p.muted),
                    );
                }
                buf.set_style(
                    Rect::new(x, y, line.width().min(w as usize) as u16, 1),
                    style.fg(p.secondary).bold(),
                );
            }
            Display::Table { stacked: false } if row.line == 0 => {
                buf.set_style(area, style.fg(p.secondary).bold())
            }
            Display::Quote if row.range.start == 0 => {
                buf.set_string(x, y, "“", style.fg(p.rule).bold());
            }
            _ => {}
        }
    }

    fn inspect_view(&mut self, buf: &mut Buffer, block: usize, source: bool) {
        let width = usize::from(buf.area.width - 4).min(120);
        let x = (buf.area.width - width as u16) / 2;
        let height = usize::from(buf.area.height) - 4;
        let resized = self.height != height;
        self.height = height;
        if resized || self.expanded.as_ref().is_none_or(|p| p.width != width) {
            let replacement = if source {
                let current = &self.page.blocks[block];
                let text = current
                    .origin
                    .target()
                    .map_or(current.text.as_str(), |i| self.block_markdown(i));
                Some(layout::markdown_source(text))
            } else {
                self.page.resize_figure(
                    block,
                    self.revision.doc(),
                    &mut self.images,
                    (width, height),
                )
            };
            self.expanded = Some(Expanded::new(&self.page, block, width, replacement));
        }
        let Some(expanded) = &self.expanded else {
            return;
        };
        let b = expanded
            .replacement
            .as_ref()
            .unwrap_or(&self.page.blocks[block]);
        let rows = &expanded.rows;
        self.max_scroll = rows.len().saturating_sub(self.height);
        self.panel_rows = self.height;
        self.scroll = self.scroll.min(self.max_scroll);
        let offset = 2 + self.height.saturating_sub(rows.len()) / 3;
        for (i, row) in rows[self.scroll..].iter().take(self.height).enumerate() {
            let area = Rect::new(x, (offset + i) as u16, width as u16, 1);
            self.paint_row(buf, area, (b, row), &[]);
            if let Display::Image(picture) = &b.display {
                self.graphics.row(picture, row.line, area, false);
            }
        }
        let p = &self.palette;
        let image = matches!(b.display, Display::Image(_));
        let title = if source {
            "MARKDOWN SOURCE"
        } else {
            "EXPANDED VIEW"
        };
        let muted = Style::new().fg(p.muted);
        let headings = &self.page.headings;
        let section = headings[..headings.partition_point(|&id| id <= block)]
            .last()
            .map(|&id| self.page.blocks[id].text.replace('\n', " ").to_uppercase());
        let label = if self.max_scroll == 0
            && let Some(section) = section
            && title.width() + section.width() + 5 <= width
        {
            format!("{title}  /  {section}")
        } else {
            title.into()
        };
        buf.set_string(x, 0, label, muted);
        if self.max_scroll > 0 {
            let count = format!("↕ {}/{}", self.scroll + 1, self.max_scroll + 1);
            if count.width() + title.width() < width {
                buf.set_string(x + (width - count.width()) as u16, 0, count, muted);
            }
        }
        self.pointer.add(buf.area, Target::Back);
        self.draw_inspect_footer(
            buf,
            Rect::new(x, buf.area.height - 1, width as u16, 1),
            source,
            image,
        );
    }

    fn edit_line(&self, range: &Range<usize>) -> (Line<'_>, usize) {
        let b = &self.page.blocks[self.place.point.block];
        let prefix = if range.start == 0 { &b.first } else { &b.rest };
        let input = &self.input;
        let from = input.cursor.clamp(range.start, range.end);
        let to = input.selected_to.unwrap_or(from).clamp(from, range.end);
        let before = clean(&input.text[range.start..from]);
        let column = prefix.width() + before.width();
        let line = Line::from(vec![
            Span::styled(prefix.as_str(), Style::new().fg(self.palette.rule)),
            Span::raw(before),
            Span::styled(clean(&input.text[from..to]), self.palette.selection()),
            Span::raw(clean(&input.text[to..range.end])),
        ]);
        (line, column)
    }

    pub(super) fn paint(&mut self, buf: &mut Buffer) -> Option<(u16, u16)> {
        let cursor = self.draw(buf);
        self.depth.apply(&self.palette, buf);
        cursor
    }

    pub(super) fn draw(&mut self, buf: &mut Buffer) -> Option<(u16, u16)> {
        let cursor = self.draw_page(buf);
        if self.file_scroll.is_some() && self.height > 0 {
            self.draw_file(buf);
        }
        cursor
    }

    fn draw_page(&mut self, buf: &mut Buffer) -> Option<(u16, u16)> {
        self.pointer.begin(buf.area);
        self.graphics.begin(self.palette.veil());
        let (cols, rows) = (usize::from(buf.area.width), usize::from(buf.area.height));
        let base = Style::new();
        buf.set_style(
            buf.area,
            base.fg(self.palette.text).bg(self.palette.surface),
        );
        let pinned = self.outline.pinned && !self.quiet;
        let show_notes = self.mode.discussion()
            || (self.mode == Mode::Read
                && !self.quiet
                && ((self.comments.visibility == Visibility::All
                    && !self.revision.doc().items.is_empty())
                    || (pinned && self.page.has_footnotes())));
        let mut columns = Columns::new(
            buf.area,
            pinned && rows >= 20 && self.has_navigation(),
            show_notes,
        );
        let width = usize::from(columns.width);
        if self.page.width != width && !matches!(self.mode, Mode::Inspect { .. }) {
            self.layout(width);
        }
        if cols < 22 || rows < 7 {
            self.height = 0;
            if matches!(self.notice, Notice::DiscardEdit) {
                self.notice = Notice::None;
            }
            if rows > 0 && cols > 0 {
                let prompt = if self.mode == Mode::Edit {
                    "Enlarge pane to edit"
                } else if self.unsaved() {
                    "Draft open · enlarge pane"
                } else {
                    "Enlarge pane · ^C quit"
                };
                buf.set_string(0, 0, hint(cols, &[prompt, "Enlarge pane", "Resize"]), base);
            }
            return None;
        }
        if let Mode::Inspect { block, source } = self.mode {
            self.inspect_view(buf, block, source);
            return None;
        }
        let header = self.has_navigation() && rows >= 20;
        let reading = self.mode == Mode::Read || self.mode.discussion();
        let has_notes =
            !self.revision.doc().items.is_empty() && (!self.quiet || self.mode.discussion());
        let mut version = (reading && self.page.has_suggestions).then(|| self.view_name());
        let has_references = self.page.has_footnotes() && !self.quiet;
        let x = columns.x;
        let compact = rows <= 14 && columns.margin.is_none();
        let progress_room = width - version.map_or(0, |label| label.width() + 2);
        let footer = self.layout_footer(rows, progress_room);
        let available = rows - footer.reserved;
        let panel_gap = (available - 1) as u16;
        let (available, panel_cursor) = self.draw_panel(buf, x, available, compact);
        let header = header && available >= 14;
        let margin = if header {
            4
        } else {
            usize::from(
                available >= 10
                    || (has_notes && reading && !compact)
                    || (has_notes && self.mode == Mode::Read)
                    || (self.mode == Mode::Read
                        && (self.focus
                            || self.pages.released == Some(self.place)
                            || self.quiet
                            || self.return_place.is_some())),
            )
        };
        let status = (has_notes && reading && margin > 0).then(|| {
            let summary = self.revision.doc().summary();
            // Leave room for the filename and section number, or the progress bar.
            let reserve = if header {
                self.file_label(20).width() + 6
            } else {
                8
            };
            let (mut turns, toggle) = self.comments.labels(&summary, width, reserve);
            if let Some(label) = version
                && label.width() + 2 + turns.width() + toggle.width() + reserve <= width
            {
                turns = format!("{label}  {turns}");
                version = None;
            }
            (turns, toggle)
        });
        // If the version needs a separate line, share it with progress. A
        // compact discussion has no header and can use its gap above the keys.
        let margin = if margin == 1 && status.is_some() && version.is_some() {
            2
        } else {
            margin
        };
        self.height = available
            - margin
            - usize::from(available >= 5 && (!self.quiet || matches!(self.mode, Mode::Note(_))));
        columns.fit(margin as u16, self.height as u16);
        let comments_area = columns
            .margin
            .filter(|_| reading && (has_notes || matches!(self.mode, Mode::Footnote(_))));
        self.prepare_comments(comments_area, compact, rows <= 14);
        let edit = (self.mode == Mode::Edit).then(|| self.edit_rows());
        let top = if let Some(edit) = &edit {
            let caret = edit.start + edit.cursor_line;
            self.scroll = self
                .scroll
                .min(caret)
                .max((caret + 1).saturating_sub(self.height));
            self.scroll
        } else {
            if self.focus && self.mode == Mode::Read && self.place.marked {
                self.pin_line();
            } else {
                self.reveal();
            }
            self.comments.top(&self.place)
        };
        let top = self.compose_page(top, compact);
        let reserved = status.as_ref().map_or(0, |(turns, toggle)| {
            turns.width() + toggle.width() + if width >= 48 { 4 } else { 2 }
        });
        if header {
            self.navigation(buf, x, reserved);
        }
        let progress_y = if header {
            2
        } else {
            margin.saturating_sub(1) as u16
        };
        let progress_width = if let Some(version) = version {
            let left = width - version.width();
            buf.set_string(
                x + left as u16,
                if margin == 0 { panel_gap } else { progress_y },
                version,
                base.fg(self.palette.secondary),
            );
            progress_room
        } else if header {
            width
        } else {
            width.saturating_sub(reserved)
        };
        if header
            || (!footer.on_progress
                && margin > 0
                && reading
                && (self.quiet
                    || self.focus
                    || self.return_place.is_some()
                    || self.page.sections.len() > 1
                    || self.page.rows.len() > self.height))
        {
            self.progress(
                buf,
                Rect::new(
                    x,
                    progress_y,
                    progress_width as u16,
                    if header { 2 } else { 1 },
                ),
            );
        }
        let mut notes = columns.margin;
        if let Some(area) = columns.outline
            && header
            && (self.comments.rail.is_none() || columns.margin != columns.outline)
        {
            let bottom = self.outline(buf, area);
            if notes == Some(area) {
                let start = bottom.saturating_add(1).min(area.bottom());
                notes = Some(Rect::new(area.x, start, area.width, area.bottom() - start));
            }
        }
        if let Some(area) = notes
            && has_references
            && self.mode == Mode::Read
            && !self.comments.showing()
        {
            self.side_notes(buf, area, margin as u16);
        }
        if let Some((turns, label)) = status {
            let y = if header { 1 } else { 0 };
            let left = x + width.saturating_sub(label.width()) as u16;
            let p = &self.palette;
            buf.set_string(
                left - turns.width() as u16 - 1,
                y,
                turns,
                base.fg(p.secondary),
            );
            let style = if self.comments.markers() {
                base.fg(p.comment_badge).bg(p.tint(Ink::Amber)).bold()
            } else {
                base.fg(p.muted).bg(p.inset)
            };
            buf.set_stringn(left, y, label, width, style);
            self.pointer.add(
                Rect::new(left, 0, x + width as u16 - left, if header { 2 } else { 1 }),
                Target::Visibility,
            );
        }
        self.draw_rail(buf, self.pages.end);
        self.comments.focus = false;
        let area = Rect::new(x, margin as u16, columns.width, self.height as u16);
        let edit_cursor = self.draw_document(buf, area, top, edit);
        footer.draw(self, buf, x, header);

        edit_cursor.or(panel_cursor)
    }

    fn draw_document(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        top: usize,
        edit: Option<EditRows>,
    ) -> Option<(u16, u16)> {
        let x = area.x;
        let width = usize::from(area.width);
        let reading = self.mode == Mode::Read || self.mode.discussion();
        let base = Style::new();
        let mut cursor = None;
        let phrase;
        let hits = if let Some(i) = self.mode.item() {
            phrase = self.highlights(i);
            phrase.as_slice()
        } else if edit.is_some() {
            &[][..]
        } else {
            &self.search.matches
        };
        let focus_row = self.focus_row();
        let current = self.place.point.block;
        let mut lit = vec![false; self.height];
        for i in 0..self.height - self.pages.padding {
            let y = area.y + (self.pages.padding + i) as u16;
            let rect = Rect::new(x, y, width as u16, 1);
            if i < self.pages.repeat.len() {
                if let Some(row) = &self.page.rows[self.pages.repeat.start + i] {
                    lit[self.pages.padding + i] = row.block == current;
                    self.paint_row(buf, rect, (&self.page.blocks[row.block], row), hits);
                    self.pointer.add(rect, Target::Block(row.block));
                }
                continue;
            }
            let mut index = top + i - self.pages.repeat.len();
            if edit.is_none() && index >= self.pages.end {
                break;
            }
            if let Some(edit) = &edit
                && index >= edit.start
            {
                let line = index - edit.start;
                if let Some(range) = edit.lines.get(line) {
                    let (text, column) = self.edit_line(range);
                    buf.set_string(x - 1, y, "▎", base.fg(self.palette.focus));
                    buf.set_style(
                        Rect::new(x, y, width as u16, 1),
                        base.bg(self.palette.selected),
                    );
                    buf.set_line(x, y, &text, width as u16);
                    if line == edit.cursor_line && self.input.selected_to.is_none() {
                        cursor = Some((x + column.min(width) as u16, y));
                    }
                    continue;
                }
                index = edit.end + (line - edit.lines.len());
            }
            let Some(index) = self
                .comments
                .draw_comment(&mut self.pointer, buf, rect, index)
            else {
                let owner = &self.page.rows[self.comments.document_row(index)];
                lit[self.pages.padding + i] = owner.as_ref().is_some_and(|r| r.block == current);
                continue;
            };
            let Some(Some(row)) = self.page.rows.get(index) else {
                continue;
            };
            let block = row.block;
            lit[self.pages.padding + i] = block == current;
            let text = &self.page.blocks[block];
            let threads = self.page.threads.get(&block);
            let active = self
                .mode
                .item()
                .is_some_and(|i| self.page.notes[i] == block);
            let show = (!self.quiet && self.comments.markers()) || active;
            if let Some(items) = threads.filter(|_| show) {
                if row.range.start == 0 || i == 0 {
                    let count = items.len();
                    let icon = if count > 9 {
                        "+".into()
                    } else if count > 1 {
                        count.to_string()
                    } else if active {
                        "▾".into()
                    } else {
                        "●".into()
                    };
                    buf.set_string(x - 2, y, icon, base.fg(self.palette.comment).bold());
                }
                if reading {
                    self.pointer.add(
                        Rect::new(x - 2, y, width as u16 + 2, 1),
                        Target::Passage(items[0]),
                    );
                }
            }
            if reading {
                // Tap a line to read from there. A picture is a single stop,
                // so a tap marks it first and then expands it.
                let picture = matches!(text.display, Display::Image(_));
                let stop = if picture {
                    self.page.starts[block]
                } else {
                    index
                };
                if focus_row.is_some_and(|at| at != stop && !(picture && block == current)) {
                    self.pointer.add(rect, Target::Line(self.page.point(stop)));
                } else if text.expandable() || !show || threads.is_none() {
                    let target = if text.heading > 0 {
                        Target::Heading(block)
                    } else {
                        Target::Block(block)
                    };
                    self.pointer.add(rect, target);
                }
            } else if matches!(
                self.mode,
                Mode::Actions { .. }
                    | Mode::Contents
                    | Mode::Help
                    | Mode::Feedback { .. }
                    | Mode::Links(_)
            ) {
                self.pointer.add(rect, Target::Back);
            }
            self.paint_row(buf, rect, (text, row), hits);
            if let Display::Image(picture) = &text.display {
                let faded = focus_row.is_some() && block != current;
                self.graphics.row(picture, row.line, rect, faded);
            }
            if self.pages.continuation == Some(index + 1) {
                buf.set_string(x - 1, y, "↓", base.fg(self.palette.focus).bold());
                self.pointer
                    .add(Rect::new(x - 1, y, 1, 1), Target::Continue(index + 1));
            }
            if reading && !self.quiet && !text.references.is_empty() {
                let plain =
                    (!show || threads.is_none()) && !text.expandable() && focus_row.is_none();
                self.page
                    .footnote_targets(&mut self.pointer, rect, index, plain);
                if plain
                    && (row.range.start == 0 || i == 0)
                    && self.page.citations(block).next().is_some()
                {
                    let icon = if matches!(self.mode,Mode::Footnote(n) if n.point.block==block) {
                        "▾"
                    } else {
                        "▸"
                    };
                    buf.set_string(x - 2, y, icon, base.fg(self.palette.accent));
                }
            }
            // Only the first line has a box. Its trailing space is part of
            // the target, but the gutter and the first letter never are.
            if self.mode == Mode::Read && row.range.start == 0 && text.task.is_some() {
                let end = text.first.width() as u16;
                self.pointer
                    .add(Rect::new(x + end - 2, y, 2, 1), Target::Task(block));
            }
        }
        if focus_row.is_some() {
            self.fade_context(buf, area, &lit);
        }
        cursor
    }
}

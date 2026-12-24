//! Give the document the pane until the reader opens a discussion or
//! pins the outline. The two leftmost cells carry review and focus marks.
use super::{
    Mode, Notice, Palette, Reader,
    block::Ink,
    layout::{Page, Point},
    pointer::{Pointer, Target},
    text::fit,
};
use crossterm::event::KeyCode as Key;
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Outline {
    pub selected: usize,
    pub pinned: bool,
}

pub(super) struct Columns {
    pub x: u16,
    pub width: u16,
    pub outline: Option<Rect>,
    pub margin: Option<Rect>,
}

impl Columns {
    pub(super) fn new(area: Rect, outline: bool, notes: bool) -> Self {
        let mut columns = Self {
            x: 2,
            width: area.width.saturating_sub(5).max(2),
            outline: None,
            margin: None,
        };
        if area.width < 104 {
            return columns;
        }
        let side = (columns.width / 4).clamp(25, 36);
        let gap = 4;
        if outline && area.width >= 132 {
            columns.outline = Some(Rect::new(columns.x, 0, side, area.height));
            columns.x += side + gap;
            columns.width -= side + gap;
        }
        // In a split pane a discussion temporarily replaces the pinned outline.
        let shared = outline && area.width < 132;
        if notes || shared {
            columns.width -= side + gap;
            let right = Rect::new(columns.x + columns.width + gap, 0, side, area.height);
            columns.margin = notes.then_some(right);
            if shared {
                columns.outline = Some(right);
            }
        }
        columns
    }
    pub(super) fn fit(&mut self, y: u16, height: u16) {
        for area in [&mut self.margin, &mut self.outline].into_iter().flatten() {
            area.y = y;
            area.height = height;
        }
    }
}

struct Progress<'a> {
    page: &'a Page,
    palette: &'a Palette,
    top: usize,
    end: usize,
}

impl Progress<'_> {
    /// Reserve a small target for short sections, apportion the rest by
    /// wrapped length. Very dense outlines group adjacent sections.
    fn segments(
        &self,
        area: Rect,
    ) -> impl Iterator<Item = (Rect, usize, std::ops::Range<usize>)> + '_ {
        let page = self.page;
        let count = page.sections.len().max(1);
        let width = usize::from(area.width);
        let groups = count.min(width);
        let base = (width / groups).min(3);
        let boundary = move |i: usize| {
            let section = i * count / groups;
            let block = if i == 0 {
                0
            } else {
                page.sections
                    .get(section)
                    .copied()
                    .unwrap_or(page.blocks.len())
            };
            let row = page.starts.get(block).copied().unwrap_or(page.rows.len());
            let pos = base * i + (width - base * groups) * row / page.rows.len();
            (area.x + pos as u16, block, row)
        };
        (0..groups).map(move |i| {
            let (left, block, start) = boundary(i);
            let (right, _, end) = boundary(i + 1);
            (
                Rect::new(left, area.y, right - left, area.height),
                block,
                start..end,
            )
        })
    }

    fn draw(
        &self,
        area: Rect,
        buf: &mut Buffer,
        mut pointer: Option<&mut Pointer>,
        return_row: Option<usize>,
    ) {
        for (segment, block, rows) in self.segments(area) {
            let gap = u16::from(segment.width >= 3 && segment.right() < area.right());
            let width = usize::from(segment.width - gap);
            let offset = |row: usize| {
                row.saturating_sub(rows.start).min(rows.len()) * width / rows.len().max(1)
            };
            let past = offset(self.top);
            let seen = offset(self.end)
                .max(past + usize::from(self.end > rows.start && self.top < rows.end));
            for x in 0..width {
                let (symbol, fg) = if x < past {
                    ("━", self.palette.rule)
                } else if x < seen {
                    ("━", self.palette.heading)
                } else {
                    ("─", self.palette.progress_ahead)
                };
                buf.set_string(segment.x + x as u16, segment.y, symbol, Style::new().fg(fg));
            }
            if let Some(targets) = pointer.as_deref_mut() {
                if self.page.sections.len() > 1 {
                    targets.add(segment, Target::Heading(block));
                }
                // The diamond gets priority over just this cell of the segment.
                if let Some(row) = return_row.filter(|row| rows.contains(row)) {
                    let x = segment.x + offset(row) as u16;
                    buf.set_string(
                        x,
                        segment.y,
                        "◆",
                        Style::new().fg(self.palette.comment).bold(),
                    );
                    targets.add(Rect::new(x, segment.y, 1, 1), Target::Key(Key::Backspace));
                }
            }
        }
    }
}

impl Reader {
    fn navigation_block(&self) -> usize {
        if self.place.marked {
            self.place.point.block
        } else {
            self.page.point(self.place.top).block
        }
    }

    pub(super) fn current_heading(&self) -> Option<usize> {
        let at = self.navigation_block();
        let headings = &self.page.headings;
        headings[..headings.partition_point(|&id| id <= at)]
            .last()
            .copied()
    }

    fn section(&self) -> usize {
        let at = self.navigation_block();
        self.page
            .sections
            .partition_point(|&id| id <= at)
            .saturating_sub(1)
    }

    pub(super) fn move_section(&mut self, next: bool) {
        let count = self.page.sections.len();
        if count < 2 {
            self.notice = Notice::Info("o contents");
            return;
        }
        let index = if next {
            (self.section() + 1).min(count - 1)
        } else {
            self.section().saturating_sub(1)
        };
        self.go_to_section(index);
    }

    pub(super) fn go_to_section(&mut self, index: usize) {
        if index >= self.page.sections.len() {
            return;
        }
        let block = if index == 0 {
            0
        } else {
            self.page.sections[index]
        };
        self.go_to_heading(block);
    }

    pub(super) fn go_to_heading(&mut self, block: usize) {
        // The picker borrows space from the document. Restore the reading
        // viewport before saving it and keep the chosen heading selected.
        let from_contents = self.mode == Mode::Contents;
        if from_contents {
            self.close();
        }
        let origin = self.place;
        self.pages.reset();
        self.select(Point { block, byte: 0 });
        if !from_contents {
            self.place.top = self.page.starts[block];
            self.place.marked = self.focus;
        }
        if origin.point != self.place.point || origin.top != self.place.top || origin.inset != 0 {
            self.return_place = Some(origin);
        }
    }

    pub(super) fn return_to_passage(&mut self) {
        if let Some(place) = self.return_place.take() {
            self.reviewed = None;
            self.pages.reset();
            self.place = place;
            self.comments.focus = true;
        }
    }

    pub(super) fn has_navigation(&self) -> bool {
        !self.quiet && self.page.sections.len() > 1
    }

    pub(super) fn progress(&mut self, buf: &mut Buffer, area: Rect) {
        if area.width == 0 {
            return;
        }
        let visible = &self.pages.document;
        let widget = Progress {
            page: &self.page,
            palette: &self.palette,
            top: if visible.is_empty() {
                self.place.top
            } else {
                visible.start
            },
            end: visible.end,
        };
        let interactive = self.mode == Mode::Read || self.mode.discussion();
        widget.draw(
            area,
            buf,
            interactive.then_some(&mut self.pointer),
            self.return_place.map(|place| self.page.row(place.point)),
        );
    }

    pub(super) fn navigation(&mut self, buf: &mut Buffer, x: u16, reserved: usize) {
        let muted = Style::new().fg(self.palette.muted);
        let width = self.page.width.saturating_sub(reserved);
        let count = self.page.sections.len();
        let index = self.section();
        let section = self.page.sections[index];
        let current = self.page.blocks[section]
            .text
            .replace('\n', " ")
            .to_uppercase();
        let child = self
            .current_heading()
            .filter(|&id| id > section)
            .map(|id| self.page.blocks[id].text.replace('\n', " "));
        // Keep the filename. Give the section title room before spending
        // cells on a partial directory name or extra counter padding.
        let title = child.as_deref().unwrap_or(&current);
        let heading_room = title.width() + 2;
        let gap = if width < 20 { 1 } else { 2 };
        let mut path = self.file_label(width);
        let path_width = path.width();
        let padded = format!("{:02}  /  {count:02}", index + 1);
        let number = if width < 36 || path_width + heading_room + gap + padded.width() > width {
            format!("{}/{count}", index + 1)
        } else {
            padded
        };
        let mut room = width.saturating_sub(number.width() + gap);
        if path_width + heading_room > room
            && let Some((_, name)) = path.rsplit_once('/')
            && name.width() + 4 + title.width().min(6) <= room
        {
            path = format!("i {name}");
        } else if path_width > room && room >= super::file::MIN_LABEL.width() {
            path = self.file_label(room);
        }
        if !path.is_empty() {
            self.paint_file_label(buf, x, 1, &path);
            if path.width() > room {
                return;
            }
            room = room.saturating_sub(path.width() + 2);
        }
        let start = x + if path.is_empty() {
            0
        } else {
            path.width() as u16 + 2
        };
        if (self.mode == Mode::Read || self.mode.discussion()) && start < x + width as u16 {
            self.pointer.add(
                Rect::new(start, 1, x + width as u16 - start, 1),
                Target::Key(Key::Char('o')),
            );
        }
        let label = if let Some(child) = child {
            if current.width() + child.width() + 5 <= room {
                format!("{current}  /  {child}")
            } else {
                child
            }
        } else {
            current
        };
        if label.width() <= room || room >= 6 {
            buf.set_stringn(start, 1, fit(&label, room), room, muted);
        }
        if width >= number.width() {
            buf.set_string(
                x + (width - number.width()) as u16,
                1,
                number,
                Style::new().fg(self.palette.secondary),
            );
        }
    }

    /// Show the current branch, reserving the remaining rows for notes.
    pub(super) fn outline(&mut self, buf: &mut Buffer, area: Rect) -> u16 {
        let idx = self.section();
        let p = &self.palette;
        let sections = &self.page.sections;
        let active = sections[idx];
        let cap = usize::from(area.height.saturating_sub(2));
        let stride = if cap > sections.len() * 2 { 2 } else { 1 };
        let visible = sections.len().min(cap / stride);
        let from = idx
            .saturating_sub(visible / 2)
            .min(sections.len() - visible);
        let nested_start = self.page.headings.partition_point(|&h| h <= active);
        let nested_end = self
            .page
            .headings
            .partition_point(|&h| h < sections.get(idx + 1).copied().unwrap_or(usize::MAX));
        let children = &self.page.headings[nested_start..nested_end];
        let at = self.navigation_block();
        let current = children.partition_point(|&i| i <= at).saturating_sub(1);
        let count = children.len().min((cap - visible * stride).min(3));
        let first = current
            .saturating_sub(count / 2)
            .min(children.len() - count);
        let (x, w) = (area.x, area.width);
        let base = Style::new();
        let interactive = self.mode == Mode::Read || self.mode.discussion();
        buf.set_string(x + 1, area.y, "CONTENTS", base.fg(p.muted));
        if interactive {
            self.pointer
                .add(Rect::new(x, area.y, w, 2), Target::Key(Key::Char('o')));
        }
        let mut y = area.y + 2;
        for (n, &id) in sections.iter().enumerate().skip(from).take(visible) {
            let selected = n == idx;
            let color = if selected {
                base.fg(p.heading).bold()
            } else {
                base.fg(p.secondary)
            };
            let rect = Rect::new(x, y, w, 1);
            if selected {
                buf.set_style(rect, base.bg(p.tint(Ink::Heading)));
            }
            let label = format!(
                " {:02}  {}",
                n + 1,
                self.page.blocks[id].text.replace('\n', " ")
            );
            buf.set_string(x, y, fit(&label, w as usize), color);
            if interactive {
                self.pointer.add(
                    Rect::new(x, y, w, stride as u16),
                    Target::Heading(if n == 0 { 0 } else { id }),
                );
            }
            y += 1;
            if selected {
                for &child in children.iter().skip(first).take(count) {
                    let here = child <= at && children.get(current) == Some(&child);
                    let label = format!(
                        "{} {}",
                        if here { "›" } else { "╰" },
                        self.page.blocks[child].text.replace('\n', " ")
                    );
                    buf.set_string(
                        x + 5,
                        y,
                        fit(&label, w as usize - 5),
                        base.fg(if here { p.heading } else { p.muted }),
                    );
                    if interactive {
                        self.pointer
                            .add(Rect::new(x, y, w, 1), Target::Heading(child));
                    }
                    y += 1;
                }
            }
            y += stride as u16 - 1;
        }
        y
    }
}

//! Page boundaries are ephemeral. Never insert padding or repeated headers
//! into the searchable document, or change source offsets to turn a page.
use super::{
    Mode, Place, Reader,
    block::Display,
    layout::{Page, Point, Row},
};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Pagination {
    pub plain_counts: bool,
    /// Empty rows before the document when its first line is at the reading mark.
    pub padding: usize,
    /// Keep the displayed page still when the reader switches focus off.
    pub released: Option<Place>,
    pub end: usize,
    /// Document rows painted between the visual page boundaries, excluding
    /// inline comments and repeated headers.
    pub document: Range<usize>,
    pub repeat: Range<usize>,
    /// First unseen document row of the focused block, excluding repeated labels.
    pub continuation: Option<usize>,
    /// Exact viewports from the current run of forward focus steps.
    pub focus_steps: Vec<Place>,
    next: usize,
    height: usize,
    history: Vec<(usize, usize)>,
}

impl Pagination {
    pub(super) fn reset(&mut self) {
        self.history.clear();
        self.focus_steps.clear();
        self.continuation = None;
        self.released = None;
    }
}

impl Page {
    pub(super) fn stacked_table(&self, block: usize) -> bool {
        matches!(self.blocks[block].display, Display::Table { stacked: true })
    }

    fn readable(&self, row: usize) -> bool {
        self.rows[row].as_ref().is_some_and(|r| {
            let b = &self.blocks[r.block];
            match b.display {
                Display::Table { stacked: false } if r.line == 1 => false,
                Display::Image(_) => true,
                _ => !b.text[r.range.clone()].trim().is_empty(),
            }
        })
    }

    /// A picture and its caption, which line focus reads as one stop.
    fn picture(&self, row: usize) -> Option<Range<usize>> {
        let block = self.rows[row].as_ref()?.block;
        matches!(self.blocks[block].display, Display::Image(_))
            .then(|| self.starts[block]..self.end(block))
    }

    fn first_readable(&self, from: usize) -> Option<usize> {
        (from..self.rows.len()).find(|&i| self.readable(i))
    }

    /// A heading travels with up to two rendered rows from the following block.
    fn reveal_end(&self, block: usize) -> usize {
        let next = block + 1;
        if self.blocks[block].heading > 0 && next < self.blocks.len() {
            self.end(next).min(self.starts[next] + 2)
        } else {
            self.end(block)
        }
    }

    fn repeated_heading(&self, top: usize) -> Range<usize> {
        let Some(Some(row)) = self.rows.get(top) else {
            return 0..0;
        };
        let start = self.starts[row.block];
        let count = match self.blocks[row.block].display {
            Display::Table { stacked: false } => 2,
            Display::Code { .. } => 1,
            _ => 0,
        };
        start..start + count.min(top - start)
    }
}

impl Reader {
    pub(super) fn line_offset(&self) -> usize {
        (self.height.saturating_sub(1) * 2 + 2) / 5
    }

    /// Raise a picture above the usual line as far as it needs to fit.
    fn picture_offset(&self, picture: &Range<usize>) -> usize {
        self.line_offset()
            .min(self.height.saturating_sub(picture.len()))
    }

    /// Position the current text row two fifths down the reading area. Space
    /// above the document is paint-only. A repeated label uses that same budget.
    pub(super) fn pin_line(&mut self) {
        let at = self.page.row(self.place.point);
        let row = self.comments.position(at);
        let mark = self
            .page
            .picture(at)
            .map_or_else(|| self.line_offset(), |p| self.picture_offset(&p));
        self.pages.padding = mark.saturating_sub(row);
        self.comments
            .set_top(&mut self.place, row.saturating_sub(mark));
    }

    pub(super) fn visible_rows(&self) -> impl Iterator<Item = &Row> {
        self.page.rows[self.pages.document.clone()].iter().flatten()
    }

    pub(super) fn scroll_rows(&mut self, delta: isize) {
        let flow = &self.comments;
        let top = flow.top(&self.place);
        let total = flow.position(self.page.rows.len());
        let next = top.saturating_add_signed(delta).min(
            top.max(total.saturating_sub(self.height.saturating_sub(self.pages.repeat.len()))),
        );
        flow.set_top(&mut self.place, next);
        if self.mode == Mode::Read {
            self.reviewed = None;
            self.pages.focus_steps.clear();
            let at = flow.document_row((next + self.height / 3).min(total - 1));
            if self.comments.rail.is_some() && next != top {
                self.comments.focus = true;
            }
            self.place.point = self.page.point(at);
            self.place.marked = self.focus && self.place.inset == 0;
        }
    }

    pub(super) fn end_of_page(&mut self) {
        let end = self.comments.position(self.page.rows.len());
        self.jump(self.page.point(self.page.rows.len() - 1));
        if self.comments.has_inline_rows() {
            self.comments
                .set_top(&mut self.place, end.saturating_sub(self.height));
            self.place.marked = false;
        }
    }

    pub(super) fn scroll_discussion(&mut self, delta: isize) {
        if self.comments.rail.is_some() {
            self.comments.scroll(delta)
        } else {
            self.scroll_rows(delta)
        }
    }

    /// Show the start or end of the open discussion, wherever the page around it is.
    pub(super) fn discussion_edge(&mut self, end: bool) {
        let item = self.mode.item();
        if !end {
            // Drawing brings the opening of a focused discussion into view.
            self.comments.focus = true;
        } else if self.comments.rail.is_some() {
            self.comments.scroll_to_end(item);
        } else if let Some(rows) = self.comments.inline_rows(item) {
            let top = self.comments.top(&self.place);
            if !(top..top + self.height).contains(&(rows.end - 1)) {
                self.comments
                    .set_top(&mut self.place, rows.end.saturating_sub(self.height));
            }
        }
    }

    pub(super) fn reveal(&mut self) {
        let flow = &self.comments;
        let active = self.mode.discussion() && flow.showing();
        if active && !flow.focus {
            return;
        }
        let point = self.place.point;
        let row = flow.position(self.page.row(point));
        let top = flow.top(&self.place);
        let total = flow.position(self.page.rows.len());
        let mut room = 1;
        // A tapped task may wrap below the viewport. Keep a visible box
        // under the pointer across the save and its undo.
        let visible_task = self.mode == Mode::Read
            && self.page.blocks[point.block].task.is_some()
            && (top..top + self.height).contains(&row);
        if self.place.marked && point.byte == 0 && !visible_task {
            let last = self.page.reveal_end(point.block) - 1;
            room = (flow.position(last) + 1 - row).min(self.height);
        }
        let mut target = row;
        if active && flow.reuses_passage() {
            target = self.page.starts[point.block];
            room = self.page.end(point.block) - target;
        }
        if active && let Some(rows) = flow.inline_rows(self.mode.item()) {
            let start = rows.start;
            let opening = rows.len().min(self.height.saturating_sub(2));
            // Leave the passage in view when possible. For a long thread
            // begin at its opening and allow scrolling straight through it.
            target = row
                .max((start + opening).saturating_sub(self.height))
                .min(start);
            room = (rows.end - target).min(self.height);
        }
        if target < top && self.place.inset > 0 && !self.place.marked {
            return;
        }
        if target < top || target + room > top + self.height {
            let next = if active && row >= top && row < top + self.height && target >= top {
                // Move a tapped passage only as far as needed to fit its thread.
                target + room - self.height
            } else {
                target.saturating_sub((self.height / 3).min(self.height - room))
            }
            .min(total.saturating_sub(self.height));
            flow.set_top(&mut self.place, next);
        }
    }

    pub(super) fn step_line(&mut self, forward: bool) {
        let page = &self.page;
        let at = page.row(self.place.point);
        // One step passes a picture, unless it is taller than the pane.
        let screen = |picture: &Range<usize>| self.height - self.picture_offset(picture);
        let next = match page.picture(at) {
            Some(p) if forward && at + screen(&p) < p.end => Some(at + screen(&p)),
            Some(p) if forward => page.first_readable(p.end),
            Some(p) if at > p.start => Some(at.saturating_sub(screen(&p)).max(p.start)),
            _ if forward => page.first_readable(at + 1),
            _ => (0..at).rev().find(|&i| page.readable(i)).map(|i| {
                page.picture(i).map_or(i, |p| {
                    let screen = screen(&p);
                    p.start + (p.len() - 1) / screen * screen
                })
            }),
        };
        if let Some(next) = next {
            self.jump(self.page.point(next));
        }
    }

    /// Fill the page unless the last heading would lose its opening lines.
    fn page_break(&self, top: usize, edge: usize) -> usize {
        let flow = &self.comments;
        let page = &self.page;
        let count = page
            .headings
            .partition_point(|&id| flow.position(page.starts[id]) < edge);
        let Some(&heading) = page.headings[..count].last() else {
            return edge;
        };
        let start = flow.position(page.starts[heading]);
        if start <= top {
            return edge;
        }
        // Only defer it if the opening fits on a fresh page, including inline discussion.
        let keep = flow.position(page.reveal_end(heading) - 1) + 1;
        if keep > edge && keep - start <= self.height {
            start
        } else {
            edge
        }
    }

    pub(super) fn compose_page(&mut self, mut top: usize, compact: bool) -> usize {
        let flow = &self.comments;
        let page = &self.page;
        let total = flow.position(page.rows.len());
        let read = self.mode == Mode::Read;
        let pinned = read && self.focus && self.place.marked;
        if read
            && !self.focus
            && self.pages.released == Some(self.place)
            && self.pages.height == self.height
        {
            return top;
        }
        self.pages.released = None;
        if !pinned {
            self.pages.padding = 0;
        }
        let target = flow.position(page.row(self.place.point));
        let mut repeat = 0..0;
        if read
            && self.place.inset == 0
            && self.height >= 6
            && (!pinned || self.place.top >= page.starts[self.place.point.block])
        {
            repeat = page.repeated_heading(self.place.top);
            if pinned && !repeat.is_empty() {
                // Replace context above the mark, never push the active line down.
                top += repeat.len();
                flow.set_top(&mut self.place, top);
            }
        }
        let room = self.height - self.pages.padding;
        let full = (top + room).min(total);
        let edge = (top + room - repeat.len()).min(total);
        let mut end = if pinned {
            edge
        } else if read {
            self.page_break(top, edge)
        } else if compact && self.mode.item().is_some() {
            // Keep a short discussion, its menu and its reply attached to
            // the passage even when changing modes frees up document rows.
            full.min(flow.position(page.end(self.place.point.block)))
        } else {
            full
        };
        // A selected block or match always wins over a decorative break.
        if read && self.place.marked && target >= end && target < full {
            if target >= edge {
                repeat = 0..0;
                end = full
            } else {
                end = edge
            }
        }
        let mut next = end;
        while next < total {
            let raw = flow.document_row(next);
            if flow.position(raw) != next || page.rows[raw].is_some() {
                break;
            }
            next += 1;
        }
        if self.pages.height != self.height {
            self.pages.reset();
        }
        if !self.focus {
            self.pages.focus_steps.clear();
        }
        // A discussion below the last row belongs to a separate stream.
        // Only continue when there is still Markdown in this block to read.
        self.pages.continuation = (read
            && self.focus
            && target < end
            && flow.position(page.end(self.place.point.block) - 1) >= end)
            .then(|| flow.document_boundary(end));
        self.pages.repeat = repeat;
        self.pages.height = self.height;
        self.pages.end = end;
        self.pages.document = flow.document_boundary(top.min(end))..flow.document_boundary(end);
        self.pages.next = next;
        top
    }

    pub(super) fn continue_at(&mut self, mut row: usize) {
        // The first unseen line can be the gap between stacked records.
        if self.page.stacked_table(self.place.point.block) {
            let Some(next) = self.page.first_readable(row) else {
                return;
            };
            row = next;
        }
        self.pages.focus_steps.push(self.place);
        self.select(self.page.point(row));
        self.place.top = row;
    }

    pub(super) fn step_block(&mut self, forward: bool) {
        let current = self.place.point.block;
        if self.focus && forward {
            // Stacked tables put each field on its own line. Visit them even
            // when the entire table already fits below the reading mark.
            let next = if self.page.stacked_table(current) {
                Some(self.page.row(self.place.point) + 1)
            } else {
                self.pages
                    .continuation
                    .or_else(|| self.page.starts.get(current + 1).copied())
            };
            if let Some(row) = next {
                self.continue_at(row);
            }
            return;
        } else if self.focus {
            if let Some(previous) = self.pages.focus_steps.pop() {
                self.reviewed = None;
                self.place = previous;
                self.comments.focus = true;
                return;
            }
            // A detour or reflow can leave us mid-block without a prior screen.
            let start = self.page.starts[current];
            let at = self.page.row(self.place.point);
            if (at > start && self.page.stacked_table(current))
                || (at == start && current > 0 && self.page.stacked_table(current - 1))
            {
                self.step_line(false);
                return;
            }
            if at > start {
                let row = at
                    .saturating_sub(self.height - self.line_offset())
                    .max(start);
                self.select(self.page.point(row));
                self.place.top = row;
                return;
            }
        }
        let block = if forward {
            (current + 1).min(self.page.blocks.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        self.select(Point { block, byte: 0 });
    }

    pub(super) fn turn_page(&mut self, forward: bool) {
        let flow = &self.comments;
        // The first unread line, rather than the dimmed context above it,
        // identifies a focused page in the back stack.
        let top = if self.focus && self.place.marked {
            flow.position(self.page.row(self.place.point))
        } else {
            flow.top(&self.place)
        };
        let total = flow.position(self.page.rows.len());
        let to = if forward {
            let next = self.pages.next;
            if next >= total || next <= top {
                return;
            }
            self.pages.history.push((top, next));
            next
        } else if let Some((prior, at)) = self.pages.history.pop()
            && at == top
            && prior < top
        {
            prior
        } else {
            self.pages.reset();
            top.saturating_sub(self.height.saturating_sub(2).max(1))
        };
        self.reviewed = None;
        self.pages.focus_steps.clear();
        flow.set_top(&mut self.place, to);
        self.place.point = self.page.point(self.place.top);
        self.place.marked = self.focus && self.place.inset == 0;
        self.comments.focus = true;
    }
}

//! Markdown footnotes use the parser's reference and definition nodes. A
//! literal "[1]" (including one in a code fence) is never a reference.
use super::{
    Mode, Reader,
    layout::{Citation, Page},
    pointer::Target,
    text::{fit, wrap},
};
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style};
use unicode_width::UnicodeWidthStr;

impl Reader {
    pub(super) fn toggle_footnote(&mut self, note: Citation) {
        if self.mode == Mode::Footnote(note) {
            self.close();
        } else {
            self.back.get_or_insert(self.place);
            self.mode = Mode::Footnote(note);
            self.scroll = 0;
            self.comments.focus = true;
            self.jump(note.point);
        }
    }

    pub(super) fn first_footnote(&self) -> Option<Citation> {
        let nearest = self.place.point.block;
        self.page
            .visible_citations(self.pages.document.clone())
            .min_by_key(|c| {
                if self.place.marked {
                    c.point.block.abs_diff(nearest)
                } else {
                    0
                }
            })
    }
}
impl Page {
    // Offer the whole paragraph as a touch target. Each marker gets a more
    // specific target, including on a passage that also has a review thread.
    pub(super) fn footnote_targets(
        &self,
        pointer: &mut super::pointer::Pointer,
        rect: Rect,
        index: usize,
        plain: bool,
    ) {
        let Some(row) = &self.rows[index] else { return };
        let block = &self.blocks[row.block];
        let mut notes = self.citations(row.block).peekable();
        if let Some(&first) = notes.peek()
            && plain
        {
            pointer.add(
                Rect::new(rect.x - 2, rect.y, rect.width + 2, 1),
                Target::Footnote(first),
            );
        }
        for note in notes.filter(|n| row.range.contains(&n.point.byte)) {
            let prefix = if row.range.start == 0 {
                &block.first
            } else {
                &block.rest
            };
            let x = prefix.width() + block.text[row.range.start..note.point.byte].width();
            let width = (note.label(self).width() + 2).min((rect.width as usize).saturating_sub(x));
            if width > 0 {
                pointer.add(
                    Rect::new(rect.x + x as u16, rect.y, width as u16, 1),
                    Target::Footnote(note),
                );
            }
        }
    }
}
impl Reader {
    /// Side notes never overlap the outline or each other. The inline or
    /// expanded view is available when a note won't fit in the margin.
    pub(super) fn side_notes(&mut self, buf: &mut Buffer, area: Rect, top: u16) {
        let page = &self.page;
        let p = &self.palette;
        let style = Style::new();
        let mut first_free = area.y;
        let mut shown = Vec::new();
        for note in page.visible_citations(self.pages.document.clone()) {
            if shown.contains(&note.definition) {
                continue;
            }
            let text = note.text(page);
            let lines = wrap(text, area.width as usize - 1);
            let available = area.bottom().saturating_sub(first_free);
            if available < 3 {
                break;
            }
            let h = (lines.len() + 1).min(available as usize) as u16;
            let desired = top
                + (page.row(note.point) - self.pages.document.start
                    + self.pages.repeat.len()
                    + self.pages.padding) as u16;
            let y = desired.max(first_free).min(area.bottom() - h);
            let title = fit(
                &format!("[{}]   FOOTNOTE", note.label(page)),
                area.width as usize,
            );
            buf.set_string(area.x, y, title, style.fg(p.accent).bold());
            for (i, range) in lines.iter().take(h as usize - 1).enumerate() {
                let line = if i + 2 == h as usize && lines.len() + 1 > h as usize {
                    fit(&format!("{} …", &text[range.clone()]), area.width as usize)
                } else {
                    text[range.clone()].to_owned()
                };
                buf.set_string(area.x, y + 1 + i as u16, line, style.fg(p.secondary));
            }
            self.pointer
                .add(Rect::new(area.x, y, area.width, h), Target::Footnote(note));
            shown.push(note.definition);
            first_free = y + h + 1;
        }
    }
}

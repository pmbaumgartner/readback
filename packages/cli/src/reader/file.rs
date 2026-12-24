//! File identity is based on the resolved path on the reader's host.
use super::{Mode, Reader, pointer::Target};
use crossterm::event::KeyCode as Key;
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style};
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) fn display(path: &Path) -> String {
    let mut name = String::new();
    for ch in path.to_string_lossy().chars() {
        if ch.is_control() {
            name.extend(ch.escape_default());
        } else {
            name.push(ch);
        }
    }
    name
}

pub(crate) fn short_path(path: &Path) -> String {
    let short = path
        .parent()
        .and_then(Path::parent)
        .and_then(|base| path.strip_prefix(base).ok())
        .unwrap_or(path);
    display(short)
}

pub(super) const MIN_LABEL: &str = "i File";

impl Reader {
    pub(super) fn file_label(&self, room: usize) -> String {
        if room < MIN_LABEL.width()
            || self.quiet
            || !(self.mode == Mode::Read || self.mode.discussion())
        {
            return String::new();
        }
        let short = short_path(&self.revision.snapshot().path);
        let available = room - 2;
        if short.width() <= available {
            return format!("i {short}");
        }
        let name = short.rsplit('/').next().unwrap_or(&short);
        if name.width() > available {
            return MIN_LABEL.to_owned();
        }
        if name.width() + 2 > available {
            return format!("i {name}");
        }
        let mut used = 1; // ellipsis
        let mut from = short.len();
        for (at, g) in short.grapheme_indices(true).rev() {
            used += g.width();
            if used > available {
                break;
            }
            from = at;
        }
        format!("i …{}", &short[from..])
    }

    pub(super) fn paint_file_label(&mut self, buf: &mut Buffer, x: u16, y: u16, label: &str) {
        if !label.is_empty() {
            let (end, _) = buf.set_stringn(
                x,
                y,
                label,
                label.width(),
                Style::new().fg(self.palette.muted),
            );
            self.pointer
                .add(Rect::new(x, y, end - x, 1), Target::Key(Key::Char('i')));
        }
    }

    pub(super) fn scroll_file(&mut self, delta: isize) {
        if let Some(offset) = &mut self.file_scroll {
            *offset = offset.saturating_add_signed(delta);
        }
    }
}

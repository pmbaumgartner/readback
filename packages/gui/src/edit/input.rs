//! Keys: caret motion, deletion, the Markdown keys, and the clipboard.
use super::{Selection, SourceEditor, keys};
use crate::shortcuts::{INDENT, OUTDENT, SELECT_ALL, exactly};
use crate::{change::Change, find, theme::Palette};
use egui::{Context, Event, ImeEvent, Key, Modifiers, vec2};

#[derive(Clone, Copy)]
enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    RowStart,
    RowEnd,
    LineStart,
    LineEnd,
    Up,
    Down,
    PageUp,
    PageDown,
    DocStart,
    DocEnd,
}

impl SourceEditor {
    pub(super) fn keys(&mut self, ctx: &Context, p: &Palette) {
        let events = ctx.input(|i| i.events.clone());
        let mut handled = Vec::new();
        for (index, event) in events.into_iter().enumerate() {
            match event {
                Event::Text(text) => {
                    self.escaped = false;
                    self.replace_selection(&text, true);
                }
                // Composition (preedit) text is not shown; only the committed text lands.
                Event::Ime(ImeEvent::Commit(text))
                    if !text.is_empty() && text != "\n" && text != "\r" =>
                {
                    self.escaped = false;
                    self.replace_selection(&text, true);
                }
                Event::Paste(text) => {
                    self.escaped = false;
                    let text = text.replace("\r\n", "\n").replace('\n', self.newline());
                    self.paste(&text);
                }
                Event::Copy => self.copy(ctx),
                Event::Cut => {
                    self.escaped = false;
                    self.copy(ctx);
                    self.replace_selection("", false);
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if !self.key(ctx, p, key, modifiers) {
                        continue;
                    }
                }
                _ => continue,
            }
            handled.push(index);
        }
        ctx.input_mut(|i| {
            let mut index = 0;
            i.events.retain(|_| {
                let keep = !handled.contains(&index);
                index += 1;
                keep
            });
        });
    }

    fn newline(&self) -> &'static str {
        if self.text().contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// Paste; a URL pasted over selected text links the text to it.
    fn paste(&mut self, text: &str) {
        let range = self.sel.range();
        let selected = &self.text()[range];
        let link = (!selected.is_empty() && keys::is_url(text.trim()))
            .then(|| format!("[{selected}]({})", text.trim()));
        self.replace_selection(link.as_deref().unwrap_or(text), false);
    }

    fn copy(&self, ctx: &Context) {
        if !self.sel.is_empty() {
            ctx.copy_text(self.text()[self.sel.range()].to_owned());
        }
    }

    fn key(&mut self, ctx: &Context, p: &Palette, key: Key, m: Modifiers) -> bool {
        let mac = cfg!(target_os = "macos");
        let ctrl = mac && m.ctrl && !m.command;
        let word = if mac { m.alt } else { m.ctrl };
        let row = mac && m.command;
        // Enter and Tab type with Shift at most; other chords are the window's.
        let typed = !m.ctrl && !m.alt && !m.command;
        let motion = match key {
            Key::ArrowLeft if row => Some(Motion::RowStart),
            Key::ArrowLeft if word => Some(Motion::WordLeft),
            Key::ArrowLeft => Some(Motion::Left),
            Key::ArrowRight if row => Some(Motion::RowEnd),
            Key::ArrowRight if word => Some(Motion::WordRight),
            Key::ArrowRight => Some(Motion::Right),
            Key::ArrowUp if row => Some(Motion::DocStart),
            Key::ArrowUp => Some(Motion::Up),
            Key::ArrowDown if row => Some(Motion::DocEnd),
            Key::ArrowDown => Some(Motion::Down),
            // Ctrl elsewhere, which egui reports as the command key.
            Key::Home if !mac && m.command => Some(Motion::DocStart),
            Key::Home => Some(Motion::RowStart),
            Key::End if !mac && m.command => Some(Motion::DocEnd),
            Key::End => Some(Motion::RowEnd),
            Key::PageUp => Some(Motion::PageUp),
            Key::PageDown => Some(Motion::PageDown),
            Key::A if ctrl => Some(Motion::LineStart),
            Key::E if ctrl => Some(Motion::LineEnd),
            _ => None,
        };
        if key != Key::Escape && key != Key::Tab {
            self.escaped = false;
        }
        if let Some(motion) = motion {
            self.travel(ctx, p, motion, m.shift);
            return true;
        }
        match key {
            Key::Backspace if m.is_none() && self.sel.is_empty() && self.remove_marker() => {}
            Key::Backspace => {
                let to = if row {
                    Motion::RowStart
                } else if word {
                    Motion::WordLeft
                } else {
                    Motion::Left
                };
                self.delete(ctx, p, to);
            }
            Key::Delete => {
                let to = if row {
                    Motion::RowEnd
                } else if word {
                    Motion::WordRight
                } else {
                    Motion::Right
                };
                self.delete(ctx, p, to);
            }
            Key::K if ctrl => self.delete(ctx, p, Motion::LineEnd),
            Key::Enter if typed => self.enter(),
            Key::Tab if typed && !self.escaped => self.indent(m.shift),
            _ if exactly(key, m, INDENT) => self.indent(false),
            _ if exactly(key, m, OUTDENT) => self.indent(true),
            Key::Escape if self.find.is_open() => self.find_action(find::Action::Close),
            Key::Escape => self.escaped = true,
            _ if exactly(key, m, SELECT_ALL) => {
                // Selecting everything ends the typing group but keeps the view in place.
                self.history.close_group();
                self.sel = Selection::span(0, self.text().len());
            }
            _ => return false,
        }
        true
    }

    /// Move the caret, or with extend the selection's head.
    fn travel(&mut self, ctx: &Context, p: &Palette, motion: Motion, extend: bool) {
        let range = self.sel.range();
        let sel = if !extend && !range.is_empty() && matches!(motion, Motion::Left | Motion::Right)
        {
            let at = if matches!(motion, Motion::Left) {
                range.start
            } else {
                range.end
            };
            Selection::caret(at)
        } else {
            let to = self.target(ctx, p, motion);
            let anchor = if extend { self.sel.anchor } else { to.head };
            Selection { anchor, ..to }
        };
        if matches!(motion, Motion::PageUp | Motion::PageDown) {
            let page = self.page_height();
            self.scroll_by += if matches!(motion, Motion::PageDown) {
                page
            } else {
                -page
            };
        }
        self.select(sel);
    }

    /// How far Page Up and Page Down go: the view less two rows, keeping them for context.
    fn page_height(&self) -> f32 {
        (self.view_height - self.row_height * 2.0).max(self.row_height)
    }

    /// Delete the selection, or from the caret to a motion's target. Only backspacing
    /// joins one undo step; deleting forward or a selection starts a new one.
    fn delete(&mut self, ctx: &Context, p: &Palette, motion: Motion) {
        let was_empty = self.sel.is_empty();
        if was_empty {
            self.sel.anchor = self.target(ctx, p, motion).head;
        }
        self.replace_selection("", was_empty && matches!(motion, Motion::Left));
    }

    /// Backspace right after a list or quote marker removes the marker.
    fn remove_marker(&mut self) -> bool {
        let at = self.sel.head;
        let line = self.lines.line_of(at);
        let start = self.lines.start(line);
        let Some(marker) = keys::marker_before(self.lines.line(line), at - start) else {
            return false;
        };
        let marker = start + marker.start..start + marker.end;
        self.replace(marker.clone(), "", marker.start, false);
        true
    }

    /// Enter: a newline that continues a list item or quote, or ends an empty item.
    fn enter(&mut self) {
        let range = self.sel.range();
        let line = self.lines.line_of(range.start);
        let start = self.lines.start(line);
        match keys::newline(self.lines.line(line), range.start - start) {
            keys::Newline::EndItem(len) if range.is_empty() => {
                self.replace(start..start + len, "", start, false);
            }
            keys::Newline::Insert(text) => {
                let text = text.replace('\n', self.newline());
                self.replace_selection(&text, false);
            }
            keys::Newline::EndItem(_) => self.replace_selection(self.newline(), false),
        }
    }

    /// Tab and Shift+Tab: move the selected lines by their list marker's width.
    fn indent(&mut self, outdent: bool) {
        let range = self.sel.range();
        let first = self.lines.line_of(range.start);
        let mut last = self.lines.line_of(range.end);
        // A selection ending at a line start does not take in that line.
        if last > first && range.end == self.lines.start(last) {
            last -= 1;
        }
        let (start, end) = (self.lines.start(first), self.lines.end(last));
        let block = keys::reindent(&self.text()[start..end], outdent);
        let Some(change) = Change::diff(&self.text()[start..end], &block.text) else {
            return;
        };
        let change = Change {
            at: start + change.at,
            ..change
        };
        let sel = Selection::span(
            start + block.map(self.sel.anchor - start),
            start + block.map(self.sel.head - start),
        );
        self.edit(change, sel, false);
    }

    /// The caret a motion takes the selection's head to. Moves up and down keep the x
    /// they started from.
    fn target(&mut self, ctx: &Context, p: &Palette, motion: Motion) -> Selection {
        let text = self.lines.as_str();
        let head = self.sel.head;
        let line = self.lines.line_of(head);
        let at = match motion {
            Motion::Left if text[..head].ends_with("\r\n") => head - 2,
            Motion::Right if text[head..].starts_with("\r\n") => head + 2,
            Motion::Left => text[..head]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i),
            Motion::Right => text[head..]
                .chars()
                .next()
                .map_or(head, |c| head + c.len_utf8()),
            Motion::WordLeft => keys::word_left(text, head),
            Motion::WordRight => keys::word_right(text, head),
            Motion::LineStart => self.lines.start(line),
            Motion::LineEnd => self.lines.end(line),
            Motion::DocStart => 0,
            Motion::DocEnd => text.len(),
            Motion::RowStart | Motion::RowEnd => {
                let galley = self.layout(ctx, p, line);
                let c = self.cursor(line, head);
                let c = if matches!(motion, Motion::RowStart) {
                    galley.cursor_begin_of_row(&c)
                } else {
                    galley.cursor_end_of_row(&c)
                };
                return Selection {
                    next_row: matches!(motion, Motion::RowStart),
                    ..Selection::caret(self.byte(line, c.index.0))
                };
            }
            Motion::Up | Motion::Down => {
                return self.vertical(ctx, p, line, matches!(motion, Motion::Down));
            }
            Motion::PageUp | Motion::PageDown => {
                let down = matches!(motion, Motion::PageDown);
                let page = self.page_height();
                let galley = self.layout(ctx, p, line);
                let caret = galley.pos_from_cursor(self.cursor(line, head));
                let x = self.sel.goal_x.unwrap_or(caret.min.x);
                let y = self.rows.before(line) as f32 * self.row_height + caret.center().y;
                let y = if down { y + page } else { (y - page).max(0.0) };
                let target = self.rows.line_at((y / self.row_height) as u32);
                let galley = self.layout(ctx, p, target);
                let within = y - self.rows.before(target) as f32 * self.row_height;
                let c = galley.cursor_from_pos(vec2(x, within));
                return Selection {
                    next_row: c.prefer_next_row,
                    goal_x: Some(x),
                    ..Selection::caret(self.byte(target, c.index.0))
                };
            }
        };
        Selection::caret(at)
    }

    /// Up or down a visual row, keeping the caret's x, across lines at their edges.
    fn vertical(&mut self, ctx: &Context, p: &Palette, line: usize, down: bool) -> Selection {
        let galley = self.layout(ctx, p, line);
        let c = self.cursor(line, self.sel.head);
        let x = self
            .sel
            .goal_x
            .unwrap_or_else(|| galley.pos_from_cursor(c).min.x);
        let row = galley.layout_from_cursor(c).row;
        let (target, galley, y) = if down && row + 1 < galley.rows.len() {
            (line, galley.clone(), galley.rows[row + 1].rect().center().y)
        } else if !down && row > 0 {
            (line, galley.clone(), galley.rows[row - 1].rect().center().y)
        } else if down && line + 1 < self.lines.count() {
            let g = self.layout(ctx, p, line + 1);
            let y = g.rows.first().map_or(0.0, |r| r.rect().center().y);
            (line + 1, g, y)
        } else if !down && line > 0 {
            let g = self.layout(ctx, p, line - 1);
            let y = g.rows.last().map_or(0.0, |r| r.rect().center().y);
            (line - 1, g, y)
        } else {
            let end = if down { self.lines.as_str().len() } else { 0 };
            return Selection {
                goal_x: Some(x),
                ..Selection::caret(end)
            };
        };
        let c = galley.cursor_from_pos(vec2(x, y));
        Selection {
            next_row: c.prefer_next_row,
            goal_x: Some(x),
            ..Selection::caret(self.byte(target, c.index.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_continues_crlf_lists_without_mixing_line_endings() {
        let mut editor = SourceEditor::new("- one\r\n- two");
        editor.sel = Selection::caret(5);
        editor.enter();
        assert_eq!(editor.text(), "- one\r\n- \r\n- two");
        assert_eq!(editor.sel.head, 9);
    }
}

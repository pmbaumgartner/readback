//! Editable text for search, discussions and paragraph drafts. Cursor and
//! selection offsets are bytes. Arrow and deletion keys move by grapheme.
use crossterm::event::KeyCode as Key;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(super) struct Input {
    pub text: String,
    pub cursor: usize,
    /// A find result selected for replacement, starting at the cursor.
    pub selected_to: Option<usize>,
    /// The rendered match can't be replaced verbatim. Wait for manual editing.
    pub manual_pending: bool,
}

impl Input {
    pub(super) fn insert(&mut self, s: &str) {
        let end = self.selected_to.take().unwrap_or(self.cursor);
        self.text.replace_range(self.cursor..end, s);
        self.cursor += s.len();
    }

    pub(super) fn delete_before(&mut self) {
        self.selected_to = None;
        self.text.drain(..self.cursor);
        self.cursor = 0;
    }

    pub(super) fn delete_word(&mut self) {
        if self.selected_to.is_some() {
            return self.insert("");
        }
        let before = self.text[..self.cursor].trim_end();
        let from = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, c)| at + c.len_utf8());
        self.text.drain(from..self.cursor);
        self.cursor = from;
    }

    pub(super) fn edit(&mut self, key: Key) {
        if let Some(end) = self.selected_to {
            match key {
                Key::Left | Key::Right => {
                    self.selected_to = None;
                    if key == Key::Right {
                        self.cursor = end;
                    }
                    return;
                }
                Key::Backspace | Key::Delete => return self.insert(""),
                Key::Home | Key::End => self.selected_to = None,
                _ => {}
            }
        }
        let left = || {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || {
            self.cursor
                + self.text[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        };
        match key {
            Key::Char(c) => self.insert(&c.to_string()),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Left => self.cursor = left(),
            Key::Right => self.cursor = right(),
            Key::Backspace => {
                let i = left();
                self.text.drain(i..self.cursor);
                self.cursor = i;
            }
            Key::Delete => {
                self.text.drain(self.cursor..right());
            }
            _ => {}
        }
    }
}

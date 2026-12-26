//! Editable text for search, discussions and paragraph drafts. Cursor and
//! selection offsets are bytes. Arrow and deletion keys move by grapheme.
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub(super) enum Motion {
    Start,
    End,
    Left,
    Right,
    PreviousWord,
    NextWord,
    LineEnd,
}

/// In either direction, skip whitespace and then cross one word. Paths and
/// identifiers stay together, and deletion uses the same stops as movement.
fn word_bytes<'a>(graphemes: impl Iterator<Item = &'a str>) -> usize {
    let mut bytes = 0;
    let mut in_word = false;
    for g in graphemes {
        let space = g.starts_with(char::is_whitespace);
        if space && in_word {
            break;
        }
        in_word = !space;
        bytes += g.len();
    }
    bytes
}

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

    fn target(&self, motion: Motion) -> usize {
        let (before, after) = self.text.split_at(self.cursor);
        match motion {
            Motion::Start => 0,
            Motion::End => self.text.len(),
            Motion::Left => before
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i),
            Motion::Right => self.cursor + after.graphemes(true).next().map_or(0, str::len),
            Motion::PreviousWord => self.cursor - word_bytes(before.graphemes(true).rev()),
            Motion::NextWord => self.cursor + word_bytes(after.graphemes(true)),
            Motion::LineEnd => self.cursor + after.find(['\r', '\n']).unwrap_or(after.len()),
        }
    }

    /// The first horizontal move collapses a selected match to that edge.
    pub(super) fn move_cursor(&mut self, motion: Motion) {
        self.cursor = match (self.selected_to.take(), motion) {
            (Some(_), Motion::Left | Motion::PreviousWord) => self.cursor,
            (Some(end), Motion::Right | Motion::NextWord) => end,
            _ => self.target(motion),
        };
    }

    pub(super) fn delete_to(&mut self, motion: Motion) {
        // Delete the selection first, except when clearing the text before it.
        if self.selected_to.is_none() || matches!(motion, Motion::Start) {
            let to = self.target(motion);
            self.selected_to = Some(self.cursor.max(to));
            self.cursor = self.cursor.min(to);
        }
        self.insert("");
    }
}

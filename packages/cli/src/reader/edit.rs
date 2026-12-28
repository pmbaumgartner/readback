//! Edit one source paragraph. The rest of the page, including the reading
//! position and find results, stays untouched until a successful save.
use super::{
    Mode, Notice, Reader,
    buffer::{Input, Motion},
    document::ParsedText,
    layout::Point,
    text::{clean, wrap_input},
};
use anyhow::{Result, bail, ensure};
use crossterm::event::{KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers};
use readback_core::{
    ReviewDocument,
    mdast::{self, Kind, Node},
    source_map::{CharSpan, map_text},
};
use std::{io, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Start a new line in a comment or an edit. Terminals that keep Alt+Enter for themselves
/// still pass on Ctrl+J.
pub(super) fn breaks_line(key: KeyEvent) -> bool {
    match key.code {
        Key::Enter => key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT),
        Key::Char('j') => key.modifiers.contains(KeyModifiers::CONTROL),
        _ => false,
    }
}

/// Save a comment or an edit.
pub(super) fn saves(key: KeyEvent) -> bool {
    match key.code {
        Key::Enter => !breaks_line(key),
        Key::Char('s') => key.modifiers.contains(KeyModifiers::CONTROL),
        _ => false,
    }
}

fn paragraph(doc: &ReviewDocument, id: usize) -> Result<&Node> {
    let block = &doc.blocks[id];
    ensure!(
        !doc.items.iter().any(|item| item.block == Some(id))
            && !doc
                .markup_parts
                .iter()
                .any(|(r, _)| r.start < block.to && block.from < r.end),
        "Use . to review"
    );
    let node = block.path.iter().fold(&doc.mdast, |n, &i| &n.children[i]);
    match (&node.kind, &node.children[..]) {
        (Kind::Paragraph, _) => Ok(node),
        (Kind::Blockquote | Kind::ListItem { .. }, [child]) if child.kind == Kind::Paragraph => {
            Ok(child)
        }
        _ => bail!("j/k move to a paragraph"),
    }
}

/// Compare the parsed document outside the one editable block. Spans and
/// task marker offsets can move, but resolved URLs, text and structure must
/// stay the same. A missing path means this entire subtree must match.
fn same_context(before: &Node, after: &Node, path: Option<&[usize]>) -> bool {
    let same_kind = match (&before.kind, &after.kind) {
        (Kind::ListItem { checked: a, .. }, Kind::ListItem { checked: b, .. }) => a == b,
        (a, b) => a == b,
    };
    if !same_kind || matches!(path, Some([])) {
        return same_kind;
    }
    before.children.len() == after.children.len()
        && before
            .children
            .iter()
            .zip(&after.children)
            .enumerate()
            .all(|(i, (a, b))| same_context(a, b, path.and_then(|p| p.strip_prefix(&[i]))))
}

// Only build the character map for the paragraph being edited. A link label
// and its destination can contain identical words at different source offsets.
fn characters(node: &Node, doc: &ReviewDocument, out: &mut Vec<CharSpan>) {
    if mdast::value(node).is_some() {
        out.extend(map_text(node, &doc.clean).spans);
    } else if node.kind == Kind::Break {
        out.push(CharSpan::Generated);
    } else {
        for child in &node.children {
            characters(child, doc, out);
        }
    }
}

pub(super) struct EditRows {
    pub start: usize,
    pub end: usize,
    pub lines: Vec<Range<usize>>,
    pub cursor_line: usize,
}

impl Reader {
    pub(super) fn can_edit(&self) -> bool {
        *self.page.blocks[self.place.point.block]
            .editable
            .get_or_init(|| self.edit_target().is_ok())
    }

    fn edit_source(&self) -> Result<usize> {
        self.page.blocks[self.place.point.block]
            .origin
            .target()
            .ok_or_else(|| anyhow::anyhow!("j/k move to a paragraph"))
    }

    /// Only offer edits we can map back to the exact source paragraph. A
    /// rendered image or footnote label can introduce characters of its own.
    fn edit_target(&self) -> Result<(usize, Vec<CharSpan>)> {
        let id = self.edit_source()?;
        let node = paragraph(self.revision.doc(), id)?;
        let block = &self.page.blocks[self.place.point.block];
        let rendered = &block.text;
        ensure!(
            !block.expandable()
                && clean(&mdast::text(node)).replace('\n', " ") == rendered.replace('\n', " "),
            "Plain paragraphs only"
        );
        let mut spans = Vec::new();
        characters(node, self.revision.doc(), &mut spans);
        ensure!(
            spans.len() == rendered.chars().count(),
            "Plain paragraphs only"
        );
        Ok((id, spans))
    }

    pub(super) fn begin_edit(&mut self) -> Result<()> {
        let point = self.place.point;
        let (id, spans) = self.edit_target()?;
        let rendered = &self.page.blocks[point.block].text;
        let range = self.revision.doc().blocks[id].prose;
        let text = &self.revision.snapshot().content[range.from..range.to];
        let char_index = rendered
            .char_indices()
            .take_while(|(at, _)| *at < point.byte)
            .count();
        let hit = self.search.matches.iter().find(|(p, _)| *p == point);
        let at = if point.byte == 0 && hit.is_none() {
            0
        } else {
            spans[char_index..]
                .iter()
                .find_map(|s| s.range())
                .map_or(text.len(), |s| s.from.saturating_sub(range.from))
        };
        let cursor = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([text.len()])
            .take_while(|&i| i <= at)
            .last()
            .unwrap_or_default();
        // Select only a verbatim match. Across emphasis boundaries or entities,
        // place the caret at the match without swallowing invisible syntax.
        let selected_to = hit.and_then(|&(_, end)| {
            let needle = rendered.get(point.byte..end)?;
            let to = cursor + needle.len();
            let last = spans[char_index + needle.chars().count() - 1].range()?;
            (cursor == at
                && last.to == range.from + to
                && text.get(cursor..to) == Some(needle)
                && (to == text.len() || text.grapheme_indices(true).any(|(i, _)| i == to)))
            .then_some(to)
        });
        self.input = Input {
            text: text.to_owned(),
            cursor,
            selected_to,
            manual_pending: hit.is_some() && selected_to.is_none(),
        };
        self.mode = Mode::Edit;
        self.align_edit();
        Ok(())
    }

    pub(super) fn edit_rows(&self) -> EditRows {
        let block = self.place.point.block;
        let prefix = self.page.blocks[block].first.width();
        let width = self.page.width.saturating_sub(prefix).max(2);
        let (lines, cursor_line) = wrap_input(&self.input.text, self.input.cursor, width);
        EditRows {
            start: self.page.starts[block],
            end: self.page.end(block),
            lines,
            cursor_line,
        }
    }

    pub(super) fn align_edit(&mut self) {
        let rows = self.edit_rows();
        let y = self
            .page
            .row(self.place.point)
            .saturating_sub(self.place.top);
        self.scroll = (rows.start + rows.cursor_line).saturating_sub(y);
    }

    /// Move between wrapped rows, keeping the caret near its column.
    pub(super) fn vertical(&mut self, lines: &[Range<usize>], row: usize, down: bool) {
        let target = if down { row + 1 } else { row.saturating_sub(1) };
        let Some(next) = lines.get(target) else {
            return;
        };
        let text = &self.input.text;
        let mut col = clean(&text[lines[row].start..self.input.cursor]).width();
        self.input.cursor = next.start;
        for g in text[next.clone()].graphemes(true) {
            let Some(rest) = col.checked_sub(g.width()) else {
                break;
            };
            col = rest;
            self.input.cursor += g.len();
        }
        self.input.selected_to = None;
    }

    /// Shared by search, discussions and paragraph edits. A formatted search
    /// match allows these moves before it allows any changes to the source.
    fn move_cursor(&mut self, key: KeyEvent) -> bool {
        use KeyModifiers as Mods;
        let motion = match (key.modifiers, key.code) {
            (Mods::CONTROL, Key::Char('a')) | (Mods::NONE | Mods::SHIFT, Key::Home) => {
                Motion::Start
            }
            (Mods::CONTROL, Key::Char('e')) | (Mods::NONE | Mods::SHIFT, Key::End) => Motion::End,
            (Mods::CONTROL, Key::Char('b')) | (Mods::NONE | Mods::SHIFT, Key::Left) => Motion::Left,
            (Mods::CONTROL, Key::Char('f')) | (Mods::NONE | Mods::SHIFT, Key::Right) => {
                Motion::Right
            }
            (Mods::ALT, Key::Char('b')) | (Mods::CONTROL | Mods::ALT, Key::Left) => {
                Motion::PreviousWord
            }
            (Mods::ALT, Key::Char('f')) | (Mods::CONTROL | Mods::ALT, Key::Right) => {
                Motion::NextWord
            }
            _ => return false,
        };
        self.input.move_cursor(motion);
        true
    }

    pub(super) fn type_key(&mut self, key: KeyEvent) {
        use KeyModifiers as Mods;
        if self.move_cursor(key) {
            return;
        }
        let motion = match (key.modifiers, key.code) {
            (Mods::NONE | Mods::SHIFT, Key::Char(c)) => return self.input.insert(&c.to_string()),
            (Mods::NONE | Mods::SHIFT, Key::Backspace) => Motion::Left,
            (Mods::NONE | Mods::SHIFT, Key::Delete) | (Mods::CONTROL, Key::Char('d')) => {
                Motion::Right
            }
            (Mods::CONTROL, Key::Char('w')) | (Mods::ALT, Key::Backspace) => Motion::PreviousWord,
            (Mods::ALT, Key::Char('d')) => Motion::NextWord,
            (Mods::CONTROL, Key::Char('k')) => Motion::LineEnd,
            (Mods::CONTROL, Key::Char('u')) => Motion::Start,
            _ => return,
        };
        self.input.delete_to(motion);
    }

    /// Copy an unsaved edit or comment, and keep it open.
    pub(super) fn copy_draft(&mut self) -> Result<()> {
        self.clipboard.copy(io::stdout(), &self.input.text)?;
        self.notice = Notice::Info("Copy requested · Esc cancel");
        Ok(())
    }

    pub(super) fn insert_prose(&mut self, text: &str) {
        if text.contains('\n') && self.revision.snapshot().content.contains("\r\n") {
            self.input.insert(&text.replace('\n', "\r\n"));
        } else {
            self.input.insert(text);
        }
    }

    pub(super) fn edit_key(&mut self, key: KeyEvent) -> Result<()> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let cancel = key.code == Key::Esc || (ctrl && key.code == Key::Char('c'));
        let confirming = matches!(std::mem::take(&mut self.notice), Notice::DiscardEdit);
        // When the resize prompt hides the draft, only a recoverable cancel is safe.
        if self.height == 0 && (self.changed() || !cancel) {
            return Ok(());
        }
        if ctrl && key.code == Key::Char('y') {
            return self.copy_draft();
        }
        if confirming {
            if key.code == Key::Enter && key.kind == KeyEventKind::Press && key.modifiers.is_empty()
            {
                self.close();
            }
            return Ok(());
        }
        if cancel {
            let range = self.revision.doc().blocks[self.edit_source()?].prose;
            if self.input.text != self.revision.snapshot().content[range.from..range.to] {
                if self.changed() {
                    self.notice = Notice::DiscardEdit;
                    return Ok(());
                }
                self.canceled = Some((self.mode, std::mem::take(&mut self.input)));
            }
            self.close();
            return Ok(());
        }
        let held = ctrl || key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            Key::Up | Key::Down if !held => {
                self.input.manual_pending = false;
                let rows = self.edit_rows();
                self.vertical(&rows.lines, rows.cursor_line, key.code == Key::Down);
            }
            // A formatted match can't be replaced verbatim. Require Enter or
            // a deliberate cursor move before accepting any edit or paste.
            Key::Enter if self.input.manual_pending && !held => self.input.manual_pending = false,
            _ if self.input.manual_pending => {
                self.input.manual_pending = !self.move_cursor(key);
            }
            _ if breaks_line(key) => self.insert_prose("\n"),
            _ if saves(key) => self.save_edit()?,
            _ => self.type_key(key),
        }
        Ok(())
    }

    /// Keep paragraph edits local, even if a pasted fence or review marker
    /// would change how the rest of the file parses.
    fn validate_edit(&self, next: &ReviewDocument) -> Result<()> {
        let id = self.edit_source()?;
        let current = self.revision.doc();
        let old = &current.blocks[id];
        let end = old.prose.from + self.input.text.len();
        ensure!(
            current.blocks.len() == next.blocks.len(),
            "One paragraph per edit"
        );
        let new = &next.blocks[id];
        // Reference definitions can disappear from the tree entirely. Only
        // whitespace may fall outside the paragraph after reparsing.
        ensure!(
            new.path == old.path
                && new.prose.from >= old.prose.from
                && new.prose.to <= end
                && self.input.text[..new.prose.from - old.prose.from]
                    .trim()
                    .is_empty()
                && self.input.text[new.prose.to - old.prose.from..]
                    .trim()
                    .is_empty()
                && same_context(&current.mdast, &next.mdast, Some(&old.path)),
            "One paragraph per edit"
        );
        paragraph(next, id)?;
        let shifted = |offset: usize| {
            if offset < old.prose.to {
                offset
            } else {
                end + (offset - old.prose.to)
            }
        };
        let expected = current
            .markup_parts
            .iter()
            .map(|(r, part)| (shifted(r.start)..shifted(r.end), *part));
        ensure!(
            !next.has_errors() && expected.eq(next.markup_parts.iter().cloned()),
            "Check review markup"
        );
        Ok(())
    }

    fn save_edit(&mut self) -> Result<()> {
        let id = self.edit_source()?;
        let range = self.revision.doc().blocks[id].prose;
        if self.revision.snapshot().content[range.from..range.to] == self.input.text {
            self.close();
            return Ok(());
        }
        ensure!(!self.input.text.trim().is_empty(), "Paragraph is empty");
        let mut text = self.revision.snapshot().content.clone();
        text.replace_range(range.from..range.to, &self.input.text);
        let cursor = range.from + self.input.cursor;
        let rows = self.edit_rows();
        let y = (rows.start + rows.cursor_line).saturating_sub(self.scroll);
        let next = ParsedText::new(text);
        self.validate_edit(next.doc())?;
        self.save_paragraph(next)?;
        if self.search.matches.is_empty() {
            self.search.query.clear();
        }

        // Use the source block even if the edit made two paragraphs identical.
        let block = self.page.at_source(Some(id));
        let mut spans = Vec::new();
        characters(
            paragraph(self.revision.doc(), id)?,
            self.revision.doc(),
            &mut spans,
        );
        let rendered = &self.page.blocks[block].text;
        let byte = rendered
            .char_indices()
            .zip(spans)
            .find(|(_, span)| span.range().is_some_and(|r| r.to > cursor))
            .map_or(rendered.len(), |((i, _), _)| i);
        self.jump(Point { block, byte });
        self.place.top = self.page.row(self.place.point).saturating_sub(y);
        Ok(())
    }
}

#[test]
fn paragraph_context_includes_link_destinations_in_other_blocks() {
    use readback_core::review_document;

    // A pasted definition also fails the source range check. Check the parsed
    // context independently, since the first paragraph's source stays identical.
    let parse = |edit: &str| review_document(&format!("See [site].\n\n{edit}\n\n[site]: /old"));
    let before = parse("Draft.");
    let unchanged = parse("A **longer** draft.");
    let redirected = parse("[site]: /new\nA **longer** draft.");
    let path = Some(before.blocks[1].path.as_slice());
    assert!(same_context(&before.mdast, &unchanged.mdast, path));
    assert!(!same_context(&before.mdast, &redirected.mdast, path));
}

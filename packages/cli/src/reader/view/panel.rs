//! Panel content, scrolling, pointer targets and input cursors.
use crate::reader::{
    Decision, Mode, Palette, Reader, Theme, ThemeMode,
    action::Action,
    comments::Visibility,
    document::DraftAnchor,
    footer::hint,
    input::PROMPT,
    navigation::Columns,
    pointer::Target,
    text::{clean, fit, source_rows, wrap},
};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use readback_core::{Markup, Projection, Severity, is_agent_handle, mark_question};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

impl Action {
    fn label(self, reader: &Reader) -> &'static str {
        match self {
            Self::Edit => "Edit paragraph",
            Self::ToggleTask { checked: true } => "Uncheck task",
            Self::ToggleTask { checked: false } => "Check task",
            Self::Expand if reader.page.width < "› v Expand · view source".width() => "Expand",
            Self::Expand => "Expand · view source",
            Self::Links => match reader.page.blocks[reader.place.point.block].links.len() {
                1 => "Show link",
                _ => "Show links",
            },
            Self::Comment if reader.page.width < 19 => "Comment",
            Self::Comment => "Leave a comment",
            Self::Question(_) => "Ask a question",
            Self::Discussion(_) if reader.page.width < 19 => "Discussion",
            Self::Discussion(_) => "View discussion",
            Self::Reply(_) => "Reply",
            Self::Decide(Decision::Accept) => "Accept",
            Self::Decide(Decision::Reject) => "Reject",
            Self::Decide(Decision::Resolve) if reader.page.width < 18 => "Resolve…",
            Self::Decide(Decision::Resolve) => "Resolve thread…",
            Self::Markdown(_) => "Exact Markdown",
            Self::NextNote => "Next note",
            Self::Compare => match reader.side {
                Projection::Original => "Show proposed",
                Projection::Proposed => "Show original",
            },
            Self::Comments => match reader.comments.visibility {
                Visibility::Auto => "Show all notes",
                Visibility::All => "Hide notes",
                Visibility::Hidden => "Show markers",
            },
            Self::Theme if reader.theme_mode != ThemeMode::Remember => match reader.palette.theme {
                Theme::Dark if reader.page.width < 22 => "Light for now",
                Theme::Light if reader.page.width < 22 => "Dark for now",
                Theme::Dark => "Light this session",
                Theme::Light => "Dark this session",
            },
            Self::Theme => match reader.palette.theme {
                Theme::Dark if reader.page.width < 19 => "Light theme",
                Theme::Light if reader.page.width < 19 => "Dark theme",
                Theme::Dark => "Use light theme",
                Theme::Light => "Use dark theme",
            },
            Self::Quiet if reader.quiet => "Show controls",
            Self::Quiet => "Quiet reading",
        }
    }
}

struct Panel {
    title: String,
    lines: Vec<Line<'static>>,
    width: usize,
    selected: Option<usize>,
    /// Input row and cell column before scrolling or adding reply context.
    cursor: Option<(usize, usize)>,
    follow_latest: bool,
    response: Option<Range<usize>>,
    reply_context: Option<String>,
}
impl Panel {
    fn new(width: usize) -> Self {
        Self {
            title: String::new(),
            lines: vec![],
            width,
            selected: None,
            cursor: None,
            follow_latest: false,
            response: None,
            reply_context: None,
        }
    }

    fn add(&mut self, text: &str, style: Style) {
        let text = clean(text);
        self.lines.extend(
            wrap(&text, self.width)
                .into_iter()
                .map(|r| Line::styled(text[r].to_owned(), style)),
        );
    }

    fn heading(&self, reader: &Reader) -> Line<'static> {
        let colors = &reader.palette;
        let mut style = Style::new().bold();
        let position = if reader.max_scroll > 0 {
            format!("  ↕ {}/{}", reader.scroll + 1, reader.max_scroll + 1)
        } else {
            String::new()
        };
        let room = self.width.saturating_sub(position.width());
        let mut title = self.title.clone();
        if let Mode::Resolve(i) = reader.mode {
            let count = reader.revision.doc().items[i].thread.len();
            let comments = if count == 1 {
                "1 comment".into()
            } else {
                format!("{count} comments")
            };
            title = format!("Remove {comments} from the file?");
            if title.width() > self.width {
                title = format!("Remove {comments}?");
            }
            if title.width() > self.width {
                title = format!("Remove all {count}?");
            }
        } else if let Mode::Note(i) = reader.mode {
            let total = reader.revision.doc().items.len();
            if let Some(diff) = reader.comparison(i) {
                let count = diff.edits.len();
                let scope = if count <= 1 {
                    "1 edit".into()
                } else {
                    format!("{count} edits")
                };
                let detailed = format!("{title} · {scope}");
                let number = format!(" {}/{total}", i + 1);
                title = if detailed.width() + number.width() <= room {
                    detailed
                } else {
                    scope
                };
            }
            let full = format!("{title}   {} / {total}", i + 1);
            let short = format!("{title} {}/{total}", i + 1);
            title = if full.width() <= room {
                full
            } else if short.width() <= self.width {
                short
            } else {
                format!("Note {}/{total}", i + 1)
            };
        } else if matches!(reader.mode, Mode::Feedback { .. }) {
            if reader.revision.doc().has_errors() {
                style = style.fg(colors.danger);
            }
            if title.width() > room {
                let short = if reader.revision.doc().has_errors() {
                    "Errors"
                } else {
                    "Feedback"
                };
                title = short.into();
            }
        }
        // A scroll position is secondary to the note number, prompt or match count.
        let scroll = match self.width.saturating_sub(title.width()) {
            space if space >= position.width() => position.as_str(),
            0 | 1 => "",
            2 => " ↕",
            _ => "  ↕",
        };
        Self::heading_line(self.width, &title, style, scroll, colors)
    }

    fn heading_line(
        width: usize,
        title: &str,
        style: Style,
        scroll: &str,
        colors: &Palette,
    ) -> Line<'static> {
        let mut line = Line::from(Span::styled(fit(title, width), style));
        let gap = width - line.width() - scroll.width();
        if gap >= 6 {
            line.push_span("  ");
            line.push_span(Span::styled(
                "─".repeat(gap - 2),
                Style::new().fg(colors.hairline),
            ));
        } else if !scroll.is_empty() {
            line.push_span(" ".repeat(gap));
        }
        if !scroll.is_empty() {
            line.push_span(Span::styled(
                scroll.to_owned(),
                Style::new().fg(colors.muted),
            ));
        }
        line
    }

    fn feedback(&mut self, reader: &Reader, follow_response: bool) {
        let doc = reader.revision.doc();
        let colors = &reader.palette;
        let base = Style::new();
        self.title = "Feedback preview".into();
        if reader.page.summary.waiting_on_agent == 0 {
            if doc.has_errors() {
                self.add(
                    "Markup errors may hide feedback. Fix them in the file.",
                    base,
                );
            } else {
                self.add("Nothing to copy.", base);
                let hint = if !doc.items.is_empty() {
                    "Esc, then . to review a note."
                } else if reader.block_target().is_ok() {
                    "Esc, then c to comment."
                } else if doc.blocks.is_empty() {
                    "Add text to the file first."
                } else {
                    "Esc to pick another passage."
                };
                self.add(hint, base.fg(colors.secondary));
            }
            for d in &doc.diagnostics {
                let (label, color) = match d.severity {
                    Severity::Error => ("Error", colors.danger),
                    Severity::Warning => ("Warning", colors.warning),
                };
                self.add(
                    &format!("{label} {}:{}  {}", d.line, d.column, d.message),
                    base.fg(color),
                );
            }
            return;
        }

        // Keep the warning visible even when the first response is below the errors.
        if doc.has_errors() {
            self.title = "Markup errors".into();
        }
        let preview = reader.revision.feedback();
        for (index, line) in preview.lines.iter().enumerate() {
            if Some(index) == preview.first_response {
                let start = self.lines.len();
                self.add(line, base.fg(colors.reviewer));
                if follow_response {
                    self.response = Some(start..self.lines.len());
                }
            } else {
                self.add(line, base);
            }
        }
    }

    /// Keep an excerpt outside the scrolling draft. Even at minimum height
    /// there is one row for the message and another for the insertion point.
    fn excerpt(&self, capacity: usize, colors: &Palette) -> Vec<Line<'static>> {
        let Some(text) = &self.reply_context else {
            return Vec::new();
        };
        let limit = (capacity / 2).min(3);
        let width = self.width - 2;
        let rows = wrap(text, width);
        rows.iter()
            .take(limit)
            .enumerate()
            .map(|(n, r)| {
                let line = if n + 1 == limit && rows.len() > limit {
                    fit(&text[r.start..], width)
                } else {
                    text[r.clone()].to_owned()
                };
                Line::from(vec![
                    Span::styled("│ ", Style::new().fg(colors.rule)),
                    Span::styled(line, Style::new().fg(colors.secondary)),
                ])
            })
            .collect()
    }

    fn note(&mut self, reader: &Reader, index: usize, compact: bool) {
        let item = &reader.revision.doc().items[index];
        let base = Style::new();
        let colors = &reader.palette;
        let (name, question) = match &item.markup {
            Markup::Suggestion { .. } => {
                self.lines.extend(reader.comparison_lines(
                    index,
                    self.width,
                    reader.visible_passage(index, 1),
                ));
                ("Suggestion", false)
            }
            Markup::Comment { anchor_text } => {
                // The passage is already highlighted above the panel. Keep a
                // quote when the source is ambiguous or absent in this view.
                if let Some(quote) = anchor_text
                    && (!compact || reader.phrase(index).is_none())
                {
                    self.add(&format!("“{quote}”"), base.fg(colors.secondary));
                }
                self.follow_latest = compact || self.width < 40;
                if item.is_question() {
                    ("Question", true)
                } else {
                    ("Comment", false)
                }
            }
        };
        self.title = name.into();
        if !compact && !self.lines.is_empty() && !item.thread.is_empty() {
            self.lines.push(Line::default());
        }
        for (n, c) in item.thread.iter().enumerate() {
            let by = c.handle.as_deref().unwrap_or("You");
            let author = if is_agent_handle(by) {
                colors.agent
            } else {
                colors.reviewer
            };
            let plain =
                (question && n + 1 == item.thread.len()).then(|| mark_question(&c.content, false));
            let content = plain.as_ref().unwrap_or(&c.content);
            let text = clean(&format!("{by}  {content}"));
            for r in wrap(&text, self.width) {
                let split = by.len().clamp(r.start, r.end);
                self.lines.push(Line::from(vec![
                    Span::styled(text[r.start..split].to_owned(), base.fg(author).bold()),
                    Span::raw(text[split..r.end].to_owned()),
                ]));
            }
        }
    }
}

impl Reader {
    fn panel(&self, compact: bool) -> Panel {
        let width = self.page.width;
        let mut p = Panel::new(width);
        let base = Style::new();
        let colors = &self.palette;
        match self.mode {
            Mode::Read | Mode::Inspect { .. } | Mode::Edit | Mode::Footnote(_) => {}
            Mode::Note(i) => {
                if compact {
                    p.note(self, i, true);
                }
            }
            Mode::Resolve(i) => p.note(self, i, compact),
            Mode::Markdown(i) => {
                p.title = "Exact Markdown".into();
                let item = &self.revision.doc().items[i];
                let marker = &self.revision.snapshot().content[item.offset..item.marker_end_offset];
                p.lines
                    .extend(source_rows(marker, width).into_iter().map(Line::raw));
            }
            Mode::Links(block) => {
                let links = &self.page.blocks[block].links;
                p.title = if links.len() == 1 {
                    "Link address".into()
                } else {
                    "Link addresses".into()
                };
                for link in links {
                    let mut indent = "";
                    if !link.is_plain() {
                        let label = match link.label.trim() {
                            "" => "No link text",
                            label => label,
                        };
                        p.add(label, base.fg(colors.text));
                        indent = "  ";
                    }
                    if link.address.is_empty() {
                        p.add("  No address", base.fg(colors.warning));
                        continue;
                    }
                    let style = base.fg(colors.accent);
                    for row in source_rows(&link.address, width - indent.len()) {
                        p.lines.push(Line::styled(format!("{indent}{row}"), style));
                    }
                }
            }
            Mode::Reattach { reply, .. } => {
                // Both destinations must be visible together even at minimum height.
                let excerpt = |label: &str, text: &str| {
                    fit(
                        &format!("{label} “{}”", clean(text).replace('\n', " ")),
                        width,
                    )
                };
                if let Some(draft) = &self.draft {
                    p.title = match draft.anchor {
                        DraftAnchor::Reply(_) => "Move reply here?",
                        DraftAnchor::Passage(_) => "Move draft here?",
                    }
                    .into();
                    p.add(&excerpt("From", &draft.passage), base.fg(colors.muted));
                }
                let target = &self.page.blocks[self.place.point.block].text;
                p.add(&excerpt("To", target), base.fg(colors.accent));
                if let Some(i) = reply
                    && let Some(last) = self.revision.doc().items[i].thread.last()
                {
                    p.add(&last.content, base.fg(colors.secondary));
                }
            }
            Mode::Actions { note, selected } => {
                let actions = self.actions(note);
                if actions.is_empty() {
                    p.title = "Actions paused".into();
                    return p;
                }
                p.title = if note.is_some() {
                    "Note actions".into()
                } else if width >= 28 && self.page.has_suggestions() {
                    format!("Actions · {}", self.view_name())
                } else {
                    "Actions".into()
                };
                p.selected = Some(selected);
                // All shortcuts share a column, even when only one label needs the space.
                let tight = actions.iter().any(|a| a.label(self).width() + 4 > width);
                for (i, action) in actions.into_iter().enumerate() {
                    let label = action.label(self);
                    let style = if i == selected {
                        colors.menu_choice()
                    } else {
                        base
                    };
                    let marker = if i == selected { "›" } else { " " };
                    let space = if tight { "" } else { " " };
                    let key = action.key().unwrap_or(' ');
                    p.lines.push(
                        Line::from(vec![
                            Span::styled(format!("{marker}{space}{key} "), style.fg(colors.accent)),
                            Span::raw(label),
                        ])
                        .style(style),
                    );
                }
            }
            Mode::Help => {
                p.title = "Help".into();
                let key = |action: Action| action.key().map(String::from).unwrap_or_default();
                let reading: [(String, &str); 28] = [
                    ("← →".into(), "Previous / next block or note"),
                    ("Enter".into(), "Actions for this block or note"),
                    ("j k".into(), "Next / previous block"),
                    ("Shift+T".into(), "Check or uncheck the marked task"),
                    (
                        "f".into(),
                        "Focus on one passage. ↑↓ step by line. j/k move by passage or by line in stacked tables.",
                    ),
                    ("↑ ↓".into(), "Scroll one row"),
                    ("Space b".into(), "Page down / up"),
                    ("g G".into(), "Start / end"),
                    ("i".into(), "Show full file path, then y to copy"),
                    ("o".into(), "Jump to a heading"),
                    ("Shift+O".into(), "Pin or hide the outline in wide panes"),
                    ("[ ]".into(), "Previous / next section"),
                    ("1–9".into(), "Jump to a numbered section"),
                    ("⌫".into(), "Backspace or tap ◆ to return after a jump"),
                    (key(Action::Expand), "Expand a figure or block"),
                    ("↵".into(), "Toggle source while expanded"),
                    (key(Action::Links), "Show where links go"),
                    ("/ n N".into(), "Find, next, previous"),
                    ("n".into(), "Open footnote when not searching"),
                    ("d".into(), "Toggle bars in count tables"),
                    (key(Action::Edit), "Edit paragraph or match"),
                    (
                        "Alt+↵".into(),
                        "New line in an edit or comment. Ctrl+J works too.",
                    ),
                    (key(Action::Quiet), "Toggle quiet reading"),
                    (key(Action::Theme), "Switch between light and dark"),
                    ("u".into(), "Restore canceled draft or undo save"),
                    ("R".into(), "Reload from disk"),
                    (
                        "Esc".into(),
                        "Go back. The key that opened a panel also closes it.",
                    ),
                    ("q".into(), "Quit without sending"),
                ];
                let review: [(String, &str); 11] = [
                    (". ,".into(), "Next / previous note"),
                    (key(Action::Comment), "Comment or reply"),
                    ("s".into(), "Preview feedback"),
                    ("y".into(), "Copy from preview"),
                    ("a x".into(), "Accept / reject and go to the next note"),
                    (
                        key(Action::Decide(Decision::Resolve)),
                        "Resolve a thread without edits",
                    ),
                    ("Enter".into(), "Menu for the open note"),
                    (key(Action::Question(None)), "Ask a question"),
                    (
                        key(Action::Markdown(0)),
                        "Exact Markdown of an open suggestion",
                    ),
                    (key(Action::Compare), "Show proposed / Show original"),
                    (key(Action::Comments), "Cycle comment visibility"),
                ];
                let typing = [
                    ("Ctrl+A/E".into(), "Start / end of draft"),
                    ("Ctrl+B/F".into(), "Back / forward one character"),
                    ("Alt+B/F".into(), "Back / forward one word"),
                    ("Ctrl+←/→".into(), "Move by word. Alt+←/→ works too."),
                    ("Ctrl+D".into(), "Delete next character"),
                    (
                        "Ctrl+W".into(),
                        "Delete word to the left (also Alt+Backspace)",
                    ),
                    ("Alt+D".into(), "Delete word to the right"),
                    ("Ctrl+U".into(), "Delete everything before the cursor"),
                    (
                        "Ctrl+K".into(),
                        "Delete to end of line, keeping the line break",
                    ),
                ];
                let mut groups = [
                    ("Read & edit", reading.as_slice()),
                    ("Review", review.as_slice()),
                    ("While typing", typing.as_slice()),
                ];
                if !self.revision.doc().items.is_empty() {
                    groups.swap(0, 1);
                }
                for (title, shortcuts) in groups {
                    p.lines
                        .push(Line::styled(title, base.fg(colors.heading).bold()));
                    for (keys, action) in shortcuts {
                        for r in wrap(action, width - 9) {
                            let key = if r.start == 0 { keys.as_str() } else { "" };
                            p.lines.push(Line::from(vec![
                                Span::styled(format!("{key:<9}"), base.fg(colors.accent)),
                                Span::raw(&action[r]),
                            ]));
                        }
                    }
                }
                p.add(
                    "\nEnter or Ctrl+S saves an edit, comment or reply. Ctrl+Y copies it instead. If the file changes, Esc or Ctrl+C asks before discarding your edit. After an ordinary cancel, press u immediately to restore an edit, comment or reply. Accept and Reject apply to the whole suggestion and save immediately. Begin a comment with Q: for an answer without a rewrite.",
                    base.fg(colors.secondary),
                );
            }
            Mode::Contents => {
                p.title = "Contents".into();
                p.selected = Some(self.outline.selected);
                for (j, i) in self.page.headings.iter().enumerate() {
                    let b = &self.page.blocks[*i];
                    let label = format!(
                        "{} {}{}",
                        if j == self.outline.selected {
                            "›"
                        } else {
                            " "
                        },
                        "  ".repeat(usize::from(b.heading - 1)),
                        b.text
                    );
                    p.lines.push(Line::styled(
                        fit(&label, width),
                        if j == self.outline.selected {
                            colors.menu_choice()
                        } else {
                            base
                        },
                    ));
                }
            }
            Mode::Find | Mode::Compose { .. } => {
                if self.mode == Mode::Find {
                    p.title = "Find".into();
                    if !self.input.text.is_empty() {
                        let count = self.match_count();
                        p.title = if p.title.width() + 3 + count.width() <= width {
                            format!("Find   {count}")
                        } else {
                            format!("Find {}", count.replace(' ', ""))
                        };
                    }
                } else if let Mode::Compose { reply, question } = self.mode {
                    p.title = match (reply, question) {
                        (_, true) => "Ask a question",
                        (Some(_), _) => "Reply",
                        _ => "Comment on block",
                    }
                    .into();
                    if let Some(i) = reply
                        && let Some(last) = self.revision.doc().items[i].thread.last()
                    {
                        if let Some(by) = &last.handle
                            && p.title.width() + 5 <= width
                        {
                            let by = clean(by);
                            let gap = if p.title.width() + 3 + by.width() <= width {
                                " · "
                            } else {
                                " "
                            };
                            p.title.push_str(gap);
                            p.title.push_str(&by);
                        }
                        p.reply_context = Some(clean(&last.content).replace('\n', " "));
                    }
                }
                let prompt = PROMPT;
                let (lines, row) = self.prompt_rows();
                let before = &self.input.text[lines[row].start..self.input.cursor];
                p.cursor = Some((row, prompt.width() + before.width()));
                for (i, range) in lines.into_iter().enumerate() {
                    let prefix = if i == 0 { prompt } else { "  " };
                    p.lines.push(
                        Line::from(vec![
                            Span::styled(prefix, base.fg(colors.focus).bold()),
                            Span::raw(self.input.text[range].to_owned()),
                        ])
                        .style(base.bg(colors.inset)),
                    );
                }
            }
            Mode::Feedback { follow_response } => p.feedback(self, follow_response),
        }
        p
    }

    pub(super) fn draw_file(&mut self, buf: &mut Buffer) {
        // A path can contain runs of spaces. Wrap without dropping any of them.
        let path = crate::reader::file::display(&self.revision.snapshot().path);
        let columns = Columns::new(buf.area, false, false);
        let width = usize::from(columns.width);
        let x = columns.x;
        let lines = source_rows(&path, width);
        let capacity = usize::from(buf.area.height) - 4;
        let limit = lines.len().saturating_sub(capacity);
        let offset = self.file_scroll.unwrap_or(0).min(limit);
        self.file_scroll = Some(offset);

        // Overlay just the rows the path needs. The page behind it can
        // dismiss the panel, but its own actions must not receive taps.
        let top = buf.area.height - lines.len().min(capacity) as u16 - 3;
        self.graphics.recede(top);
        self.pointer.begin(buf.area);
        self.pointer
            .add(Rect::new(0, 0, buf.area.width, top), Target::Back);
        let (page, panel) = buf
            .content
            .split_at_mut(usize::from(top) * usize::from(buf.area.width));
        let base = Style::new().fg(self.palette.text).bg(self.palette.surface);
        let muted = base.fg(self.palette.muted);
        for cell in page {
            // One color would turn a picture's half blocks into stripes.
            if cell.symbol() == "▀" {
                cell.fg = self.palette.faded(cell.fg);
                cell.bg = self.palette.faded(cell.bg);
            } else {
                cell.set_style(muted);
            }
        }
        for cell in panel {
            cell.reset();
            cell.set_style(base);
        }

        let title = "File path";
        let scroll = if limit > 0 {
            hint(width - title.width(), &["  ↑↓ scroll", "  ↑↓"])
        } else {
            ""
        };
        let heading = Panel::heading_line(width, title, base.bold(), scroll, &self.palette);
        buf.set_line(x, top, &heading, columns.width);
        for (n, line) in lines.iter().skip(offset).take(capacity).enumerate() {
            buf.set_string(x, top + 1 + n as u16, line, base);
        }
        self.draw_file_footer(buf, Rect::new(x, buf.area.height - 1, columns.width, 1));
    }

    /// Return the space left for the document and the panel's input cursor.
    pub(super) fn draw_panel(
        &mut self,
        buf: &mut Buffer,
        x: u16,
        mut available: usize,
        compact: bool,
    ) -> (usize, Option<(u16, u16)>) {
        let expanded_note =
            self.mode.discussion() && (!compact || matches!(self.mode, Mode::Footnote(_)));

        if matches!(self.mode, Mode::Read | Mode::Edit) || expanded_note {
            return (available, None);
        }
        let p = self.panel(compact);
        let width = self.page.width;
        let base = Style::new();
        let mut cursor = None;
        let keep = match self.mode {
            Mode::Note(_)
            | Mode::Reattach { .. }
            | Mode::Compose { .. }
            | Mode::Resolve(_)
            | Mode::Actions { .. } => available.saturating_sub(5).clamp(1, 3),
            _ => 1,
        };
        let capacity = available.saturating_sub(keep + 2);
        let context = p.excerpt(capacity, &self.palette);
        let count = p.lines.len().min(capacity - context.len());
        let follow = p.follow_latest && self.scroll == self.max_scroll;
        self.max_scroll = p.lines.len() - count;
        self.panel_rows = count;
        if follow {
            self.scroll = self.max_scroll;
        } else if let Some(reply) = &p.response {
            // Keep as much preceding discussion as fits. For a reply longer
            // than the panel, show its beginning and let the reader scroll.
            self.scroll = reply.end.saturating_sub(count).min(reply.start);
        } else if let Some(index) = p.selected.or(p.cursor.map(|(row, _)| row)) {
            self.scroll = self
                .scroll
                .min(index)
                .max((index + 1).saturating_sub(count));
        }
        self.scroll = self.scroll.min(self.max_scroll);
        available -= count + context.len() + 2;
        if let Some((row, column)) = p.cursor
            && (self.scroll..self.scroll + count).contains(&row)
        {
            let y = available + 1 + context.len() + (row - self.scroll);
            cursor = Some((x + column as u16, y as u16));
        }
        buf.set_line(x, available as u16, &p.heading(self), width as u16);
        if !matches!(self.mode, Mode::Find | Mode::Compose { .. }) {
            self.pointer.add(
                Rect::new(x, available as u16, width as u16, 1),
                Target::Back,
            );
        }
        let lines = context
            .iter()
            .chain(p.lines[self.scroll..].iter().take(count));
        for (i, line) in lines.enumerate() {
            let y = (available + 1 + i) as u16;
            let area = Rect::new(x, y, width as u16, 1);
            if matches!(self.mode, Mode::Actions { note: Some(_), .. }) {
                let label_width = line.width().min(width) as u16;
                self.pointer.add(
                    Rect::new(x, y, label_width, 1),
                    Target::Choice(self.scroll + i),
                );
            } else if matches!(self.mode, Mode::Actions { .. } | Mode::Contents) {
                self.pointer.add(area, Target::Choice(self.scroll + i));
            } else if matches!(self.mode, Mode::Note(_)) {
                self.pointer
                    .add(area, Target::Key(crossterm::event::KeyCode::Enter));
            }
            if let Some(background) = line.style.bg {
                buf.set_style(Rect::new(x, y, width as u16, 1), base.bg(background));
            }
            buf.set_line(x, y, line, width as u16);
            if p.cursor.is_some() && self.scroll > 0 && i == context.len() {
                buf.set_string(x, y, "↳", base.fg(self.palette.focus).bold());
            }
        }
        (available, cursor)
    }
}

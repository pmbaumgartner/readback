//! Discussions are a second stream of rows. The reading position, search,
//! edits and review anchors always refer to the original page.
use super::{
    Mode, Palette, Place, Reader,
    block::Ink,
    layout::{Citation, Page},
    pointer::Target,
    review::Controls,
    text::{clean, fit, wrap},
};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
};
use readback_core::{ComparisonKind, ReviewSummary, is_agent_handle, mark_question};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Visibility {
    #[default]
    Auto,
    All,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonPlacement {
    Inline,
    ActiveInFooter,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Layout {
    width: usize,
    height: usize,
    pinned: bool,
    /// None means show every block.
    block: Option<usize>,
    footnote: Option<Citation>,
    current: Option<usize>,
    buttons: ButtonPlacement,
    reuse_passage: bool,
}

impl Citation {
    fn lines(self, page: &Page, p: &Palette, width: usize) -> Vec<Line<'static>> {
        let base = Style::new().bg(p.tint(Ink::Accent));
        let title = fit(&format!("  [{}]  Footnote", self.label(page)), width - 3);
        let gap = " ".repeat(width - 3 - title.width());
        let mut lines = vec![Line::styled(
            format!("{title}{gap} × "),
            base.fg(p.accent).bold(),
        )];
        let text = self.text(page);
        for range in wrap(text, width - 3) {
            lines.push(Line::styled(
                format!("  {}", &text[range]),
                base.fg(p.secondary),
            ));
        }
        lines
    }
}

struct Entry {
    item: Option<usize>,
    /// Row in the document before which this line belongs.
    before: usize,
    /// Row in the combined view, including earlier comments.
    at: usize,
    text: Line<'static>,
    buttons: Option<Controls>,
}

/// Keep the edit in the margin, borrowing a second row for a long phrase.
fn edit_excerpt(text: &str, start: usize, end: usize, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    // Reserve both ellipses. Spend unused trailing space on earlier words.
    let needed = text[start..end].width() + 2;
    let room = width.saturating_sub(needed);
    let mut left = room - (room / 2).min(text[end..].width());
    let mut from = start;
    for (at, word) in text[..start].split_word_bound_indices().rev() {
        let Some(rest) = left.checked_sub(word.width()) else {
            break;
        };
        from = at;
        left = rest;
    }
    let lead = if from == 0 { "" } else { "…" };
    let limit = needed.clamp(width, width * 2) - lead.width();
    let excerpt = format!("{lead}{}", fit(text[from..].trim_start(), limit));
    if needed <= width {
        return excerpt;
    }
    let rows = wrap(&excerpt, width);
    if rows.len() <= 2 {
        return excerpt;
    }
    let cut = rows[1].start;
    format!("{}{}", &excerpt[..cut], fit(&excerpt[cut..], width))
}

/// The margin's title and the gap below it.
const RAIL_HEADER: u16 = 2;

#[derive(Default)]
pub(super) struct Comments {
    pub visibility: Visibility,
    layout: Option<Layout>,
    // Styled lines can change without changing geometry or the scroll position.
    palette: Option<Palette>,
    entries: Vec<Entry>,
    pub focus: bool,
    pub rail: Option<Rect>,
    offset: usize,
    limit: usize,
    pub local_controls: bool,
}

impl Comments {
    pub(super) fn showing(&self) -> bool {
        !self.entries.is_empty()
    }

    pub(super) fn invalidate(&mut self) {
        self.layout = None;
        self.entries.clear();
        self.focus = true;
    }

    pub(super) fn cycle_visibility(&mut self) {
        self.visibility = match self.visibility {
            Visibility::Auto => Visibility::All,
            Visibility::All => Visibility::Hidden,
            Visibility::Hidden => Visibility::Auto,
        };
        self.offset = 0;
    }

    pub(super) fn markers(&self) -> bool {
        self.visibility != Visibility::Hidden
    }

    /// Keep the turn counts separate from the control that cycles visibility.
    pub(super) fn labels(
        &self,
        summary: &ReviewSummary,
        width: usize,
        reserve: usize,
    ) -> (String, String) {
        let mode = match self.visibility {
            Visibility::Auto => "Auto",
            Visibility::All => "All",
            Visibility::Hidden => "Hidden",
        };
        let you = summary.waiting_on_reviewer;
        let agent = summary.waiting_on_agent;
        let toggle = format!(" ● {} {mode} ↻ ", you + agent);
        let turns = match (you, agent) {
            (0, _) => format!("{agent} for agent"),
            (_, 0) => format!("{you} for you"),
            _ => format!("{you} for you · {agent} for agent"),
        };
        // Leave space for section navigation or the progress bar.
        if turns.width() + toggle.width() + reserve <= width {
            return (turns, toggle);
        }
        let short = match (you, agent) {
            (0, _) => format!("Agent {agent}"),
            (_, 0) => format!("You {you}"),
            _ => format!("You {you} · Agent {agent}"),
        };
        let compact = format!(" {mode} ");
        if short.width() + compact.width() + 9 <= width {
            return (short, compact);
        }
        let mut small = short.replace(" · ", " ");
        if small.width() + 4 > width && agent > 0 {
            // Keep the preview count whole when both counts cannot fit.
            small = format!("Agent {agent}");
        }
        (fit(&small, width.saturating_sub(4)), "↻".into())
    }

    fn inline(&self) -> &[Entry] {
        if self.layout.is_some_and(|l| l.pinned) {
            &[]
        } else {
            &self.entries
        }
    }

    pub(super) fn has_inline_rows(&self) -> bool {
        !self.inline().is_empty()
    }

    /// A footnote has no review item and occupies its own run of rows.
    pub(super) fn inline_rows(&self, item: Option<usize>) -> Option<std::ops::Range<usize>> {
        let entries = self.inline();
        let first = entries.iter().position(|e| e.item == item)?;
        let start = entries[first].at;
        let count = entries[first..]
            .iter()
            .take_while(|e| e.item == item)
            .count();
        Some(start..start + count)
    }

    pub(super) fn reuses_passage(&self) -> bool {
        self.rail.is_some() && self.layout.is_some_and(|l| l.reuse_passage)
    }

    pub(super) fn position(&self, raw: usize) -> usize {
        raw + self.inline().partition_point(|e| e.before <= raw)
    }

    pub(super) fn top(&self, place: &Place) -> usize {
        let first = self.position(place.top);
        first + place.inset.min(self.position(place.top + 1) - first - 1)
    }

    /// Number of document rows strictly before this visual boundary. At
    /// either edge of a page a comment contributes no document rows.
    pub(super) fn document_boundary(&self, visual: usize) -> usize {
        visual - self.inline().partition_point(|e| e.at < visual)
    }

    /// Return the owning document row even if the entire viewport is one long reply.
    pub(super) fn document_row(&self, visual: usize) -> usize {
        self.document_boundary(visual + 1) - 1
    }

    pub(super) fn set_top(&self, place: &mut Place, visual: usize) {
        place.top = self.document_row(visual);
        place.inset = visual - self.position(place.top);
    }

    pub(super) fn scroll(&mut self, delta: isize) {
        self.offset = self.offset.saturating_add_signed(delta).min(self.limit);
    }

    /// The thread painted on this row of the margin.
    pub(super) fn rail_item(&self, y: u16) -> Option<usize> {
        let line = y.checked_sub(self.rail?.y + RAIL_HEADER)?;
        self.entries.get(self.offset + usize::from(line))?.item
    }

    /// Scroll the margin just far enough to show the last line of `item`'s thread.
    pub(super) fn scroll_to_end(&mut self, item: Option<usize>) {
        let Some(last) = self.entries.iter().rposition(|e| e.item == item) else {
            return;
        };
        let rows = self.entries.len() - self.limit;
        if !(self.offset..self.offset + rows).contains(&last) {
            self.offset = (last + 1).saturating_sub(rows).min(self.limit);
        }
    }
}

impl Reader {
    /// Wrap once per layout, not on wheel or drag events. In Auto a passage
    /// with several threads opens them together, with separate action targets.
    pub(super) fn prepare_comments(&mut self, rail: Option<Rect>, compact: bool, short: bool) {
        self.comments.local_controls = false;
        let current = match self.mode {
            Mode::Footnote(_) => None,
            Mode::Note(i) if rail.is_some() || !compact => Some(i),
            Mode::Read if !self.quiet && self.comments.visibility == Visibility::All => None,
            _ => {
                self.comments.invalidate();
                self.comments.rail = None;
                return;
            }
        };
        let layout = Layout {
            width: rail.map_or(self.page.width, |r| usize::from(r.width)),
            height: self.height,
            pinned: rail.is_some(),
            current,
            buttons: if !self.actions_available() {
                ButtonPlacement::Hidden
            } else if short {
                ButtonPlacement::ActiveInFooter
            } else {
                ButtonPlacement::Inline
            },
            reuse_passage: current.is_some_and(|i| {
                self.comparison(i)
                    .is_some_and(|d| rail.is_some() || d.kind == ComparisonKind::Rewrite)
                    && self.visible_passage(i, self.height)
            }),
            footnote: if let Mode::Footnote(note) = self.mode {
                Some(note)
            } else {
                None
            },
            block: current
                .filter(|_| self.comments.visibility != Visibility::All)
                .map(|i| self.page.notes[i]),
        };
        if self.comments.rail != rail {
            self.comments.focus = true
        }
        self.comments.rail = rail;
        if self.comments.layout == Some(layout)
            && self.comments.palette.as_ref() == Some(&self.palette)
        {
            return;
        }
        self.comments.palette = Some(self.palette.clone());
        let mut entries = Vec::new();
        if let Some(note) = layout.footnote {
            let before = self.page.end(note.point.block);
            for text in note.lines(&self.page, &self.palette, layout.width) {
                entries.push(Entry {
                    before,
                    at: before + entries.len(),
                    item: None,
                    text,
                    buttons: None,
                });
            }
        } else {
            for (&block, threads) in &self.page.threads {
                if layout.block.is_some_and(|b| b != block) {
                    continue;
                }
                let before = self.page.end(block);
                for &item in threads {
                    let gap = (!layout.pinned || !entries.is_empty()).then(Line::default);
                    let buttons = match layout.buttons {
                        ButtonPlacement::Hidden => Vec::new(),
                        ButtonPlacement::ActiveInFooter if current == Some(item) => Vec::new(),
                        _ => self.controls(item, layout.width),
                    };
                    let reuse = layout.reuse_passage && current == Some(item) && threads.len() == 1;
                    let mut lines = self.discussion(item, layout, threads.len() > 1, reuse);
                    if reuse && !layout.pinned {
                        let required =
                            before - self.page.starts[block] + 1 + lines.len() + buttons.len();
                        if required > self.height {
                            lines = self.discussion(item, layout, threads.len() > 1, false);
                        }
                    }
                    for text in gap.into_iter().chain(lines) {
                        entries.push(Entry {
                            before,
                            at: before + entries.len(),
                            item: Some(item),
                            text,
                            buttons: None,
                        });
                    }
                    for row in buttons {
                        entries.push(Entry {
                            before,
                            at: before + entries.len(),
                            item: Some(item),
                            text: Line::default(),
                            buttons: Some(row),
                        });
                    }
                }
            }
        }
        self.comments.entries = entries;
        if self.comments.layout.is_none_or(|prev| {
            Layout {
                reuse_passage: layout.reuse_passage,
                ..prev
            } != layout
        }) {
            self.comments.focus = true;
        }
        self.comments.layout = Some(layout);
        if rail.is_none() {
            let top = self.comments.top(&self.place);
            self.comments.set_top(&mut self.place, top);
        }
    }

    /// Reuse the visible paragraph only when it is the entire side and can
    /// stay in view. Ambiguous anchors and clipped passages need both sides.
    pub(super) fn visible_passage(&self, index: usize, room: usize) -> bool {
        if self.mode.item() != Some(index) {
            return false;
        }
        let Some((point, end)) = self.phrase(index) else {
            return false;
        };
        let block = point.block;
        let start = self.page.starts[block];
        let whole = point.byte == 0 && end == self.page.blocks[block].text.len();
        (whole
            || self
                .comparison(index)
                .is_some_and(|d| d.kind != ComparisonKind::Rewrite))
            && self.page.end(block) - start <= room
            && (self.comments.focus
                || (self.place.top <= start && self.page.end(block) <= self.place.top + room))
    }

    fn discussion(
        &self,
        index: usize,
        layout: Layout,
        multiple: bool,
        reuse: bool,
    ) -> Vec<Line<'static>> {
        let item = &self.revision.doc().items[index];
        let p = &self.palette;
        let w = layout.width - 2 - usize::from(layout.pinned);
        let mut lines = Vec::new();
        let add = |lines: &mut Vec<Line<'static>>, text: &str, rail: Color, style: Style| {
            let text = clean(text);
            for range in wrap(&text, w) {
                lines.push(Line::from(vec![
                    Span::styled("▏ ", Style::new().fg(rail)),
                    Span::styled(text[range].to_owned(), style),
                ]));
            }
        };
        let base = Style::new();
        let block = self.page.notes[index];
        let anchor = item.markup.anchor_text().filter(|t| !t.is_empty());
        let phrase = self.phrase(index);
        let unmarked = phrase.is_none_or(|(at, end)| {
            (multiple || layout.block.is_none())
                && (at.byte != 0 || end != self.page.blocks[block].text.len())
        });
        if layout.pinned
            && !reuse
            && self
                .comparison(index)
                .is_none_or(|diff| diff.kind != ComparisonKind::Rewrite)
            || unmarked && anchor.is_some()
        {
            let quote = anchor
                .unwrap_or(&self.page.blocks[block].text)
                .replace('\n', " ");
            if !quote.is_empty() {
                let excerpt = match (anchor, phrase) {
                    (None, Some((at, end))) => edit_excerpt(&quote, at.byte, end, w),
                    _ => fit(&clean(&quote), w),
                };
                add(&mut lines, &excerpt, p.rule, base.fg(p.muted).italic());
            }
        }
        if let Some(diff) = self.comparison(index)
            && diff.edits.len() > 1
        {
            let scope = format!("{} edits together", diff.edits.len());
            add(&mut lines, &scope, p.rule, base.fg(p.secondary));
        }
        for mut line in self.comparison_lines(index, w, reuse) {
            let prefix = if layout.pinned {
                Span::styled("▏ ", base.fg(p.rule))
            } else {
                Span::raw("  ")
            };
            line.spans.insert(0, prefix);
            lines.push(line);
        }
        for (n, message) in item.thread.iter().enumerate() {
            let name = message.handle.as_deref().unwrap_or("You");
            let agent = is_agent_handle(name);
            let (rail, author) = if agent {
                (p.heading, p.agent)
            } else {
                (p.comment, p.reviewer)
            };
            let question = n + 1 == item.thread.len() && item.is_question();
            let label = if question {
                format!("{name}  ·  Question")
            } else {
                name.into()
            };
            add(&mut lines, &label, rail, base.fg(author).bold());
            let plain;
            let content = if question {
                plain = mark_question(&message.content, false);
                &plain
            } else {
                &message.content
            };
            add(
                &mut lines,
                content,
                rail,
                base.fg(if agent { p.secondary } else { p.text }),
            );
        }
        lines
    }
}

impl Comments {
    /// Never split a group of actions between the discussion and footer.
    fn locate_controls(&mut self, start: usize, end: usize) {
        let Some(layout) = self.layout else { return };
        let Some(item) = layout.current else { return };
        if layout.buttons != ButtonPlacement::Inline {
            return;
        }
        let first = self
            .entries
            .partition_point(|entry| entry.item < Some(item));
        let after = self
            .entries
            .partition_point(|entry| entry.item <= Some(item));
        let visible = |i: usize| {
            let at = if layout.pinned { i } else { self.entries[i].at };
            (start..end).contains(&at)
        };
        self.local_controls = (first..after)
            .rev()
            .take_while(|&i| self.entries[i].buttons.is_some())
            .all(visible);
    }

    fn paint(
        &self,
        pointer: &mut super::pointer::Pointer,
        buf: &mut Buffer,
        area: Rect,
        index: usize,
    ) {
        let entry = &self.entries[index];
        if let (Some(buttons), Some(item)) = (&entry.buttons, entry.item) {
            let active = self.layout.is_some_and(|l| l.current == Some(item));
            if !active || self.local_controls {
                buttons.paint(pointer, buf, area);
            }
            return;
        }
        if entry.text.spans.is_empty() {
            return;
        }
        if entry.item.is_none() {
            buf.set_style(area, entry.text.style);
        }
        buf.set_line(area.x, area.y, &entry.text, area.width);
        let Some(item) = entry.item else {
            pointer.add(area, Target::Back);
            return;
        };
        pointer.add(
            Rect {
                width: area.width.min(entry.text.width() as u16),
                ..area
            },
            Target::Thread(item),
        );
    }

    pub(super) fn draw_comment(
        &self,
        pointer: &mut super::pointer::Pointer,
        buf: &mut Buffer,
        area: Rect,
        visual: usize,
    ) -> Option<usize> {
        let entries = self.inline();
        let index = entries.partition_point(|e| e.at < visual);
        if entries.get(index).is_some_and(|e| e.at == visual) {
            self.paint(pointer, buf, area, index);
            None
        } else {
            Some(visual - index)
        }
    }
}
impl Reader {
    pub(super) fn draw_rail(&mut self, buf: &mut Buffer, end: usize) {
        let flow = &mut self.comments;
        let Some(area) = flow.rail else {
            flow.locate_controls(flow.top(&self.place), end);
            return;
        };
        let footnote = matches!(self.mode, Mode::Footnote(_));
        let header = if footnote { 0 } else { RAIL_HEADER };
        let available = usize::from(area.height.saturating_sub(header));
        flow.limit = flow.entries.len().saturating_sub(available);
        let active = self.mode.item();
        if flow.focus {
            if footnote {
                flow.offset = 0;
            } else if let Some(i) = active
                && let Some(row) = flow.entries.iter().position(|e| e.item == Some(i))
            {
                flow.offset = row;
            } else {
                flow.offset = flow.entries.partition_point(|e| e.before <= self.place.top);
            }
        }
        flow.offset = flow.offset.min(flow.limit);
        flow.locate_controls(flow.offset, flow.offset + available);
        let p = &self.palette;
        if !footnote {
            let all = flow.visibility == Visibility::All;
            let title = if all { "ALL THREADS" } else { "DISCUSSION" };
            buf.set_string(area.x, area.y, title, Style::new().fg(p.comment).bold());
            let label = if all { "Hide" } else { "× Close" };
            buf.set_string(
                area.right() - label.width() as u16,
                area.y,
                label,
                Style::new().fg(p.muted),
            );
            self.pointer.add(
                Rect::new(area.x, area.y, area.width, 2),
                if all {
                    Target::Visibility
                } else {
                    Target::Back
                },
            );
        }
        for (line, entry) in flow
            .entries
            .iter()
            .skip(flow.offset)
            .take(available)
            .enumerate()
        {
            let y = area.y + header + line as u16;
            if footnote && line == 0 {
                self.pointer
                    .add(Rect::new(area.x, y, area.width, 1), Target::Back);
            }
            let row = Rect::new(area.x, y, area.width, 1);
            if !footnote
                && active == entry.item
                && (!entry.text.spans.is_empty() || entry.buttons.is_some())
            {
                buf.set_style(row, Style::new().bg(p.inset));
            }
            flow.paint(&mut self.pointer, buf, row, flow.offset + line);
        }
        if let Some(limit) = std::num::NonZeroUsize::new(flow.limit) {
            let thumb = available * available / flow.entries.len();
            let thumb = thumb.max(1);
            let from = flow.offset * (available - thumb) / limit;
            for i in 0..available {
                let color = if (from..from + thumb).contains(&i) {
                    p.comment
                } else {
                    p.hairline
                };
                buf.set_string(
                    area.right(),
                    area.y + header + i as u16,
                    "▏",
                    Style::new().fg(color),
                );
            }
        }
    }
}

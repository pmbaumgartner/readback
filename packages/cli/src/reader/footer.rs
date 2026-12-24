//! Lay out footer labels and their hit areas together. Only a fixed label
//! with an explicit target can register a command.
use super::{Decision, Mode, Notice, Reader, action::Action, pointer::Target, text::fit};
use crossterm::event::KeyCode as Key;
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use readback_core::{Projection, WaitsOn};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

mod notice;

#[derive(Clone, Copy)]
struct Label {
    text: &'static str,
    target: Option<Target>,
}

const fn button(text: &'static str, target: Target) -> Label {
    Label {
        text,
        target: Some(target),
    }
}

const fn key(label: &'static str, key: Key) -> Label {
    button(label, Target::Key(key))
}

/// A hint for an action, whose tap presses the action's own key.
const fn action(label: &'static str, action: Action) -> Label {
    match action.key() {
        Some(c) => key(label, Key::Char(c)),
        None => text(label),
    }
}

const fn text(text: &'static str) -> Label {
    Label { text, target: None }
}

const BACK: Label = button("Esc back", Target::Back);
const ESC: Label = button("Esc", Target::Back);
const MENU: Label = key("↵ menu", Key::Enter);
const ACTIONS: Label = key("↵ actions", Key::Enter);
const HELP: Label = key("? keys", Key::Char('?'));
const SHORT_HELP: Label = key("?", Key::Char('?'));
const NOTE: Label = action(". note", Action::NextNote);
const COMMENT: Label = action("c comment", Action::Comment);
const EDIT: Label = action("e edit", Action::Edit);
const EXPAND: Label = action("v expand", Action::Expand);
const RESUME: Label = action("c resume", Action::Comment);
const ORIGINAL: Label = action("p Show original", Action::Compare);
const PROPOSED: Label = action("p Show proposed", Action::Compare);
const GAP: Label = text("  ");
const WIDE: Label = text("   ");

#[derive(Default)]
struct Footer {
    text: String,
    buttons: Vec<(Range<usize>, usize, Target)>,
}

#[derive(Clone, Copy)]
enum Paint {
    Controls(Style),
    Notice(Color),
    Success(usize),
}

impl Footer {
    fn plain(message: &str) -> Self {
        Self {
            text: message.into(),
            buttons: Vec::new(),
        }
    }

    fn push(&mut self, label: Label) {
        if let Some(target) = label.target {
            let start = self.text.width();
            // Panel buttons begin with the literal key shown to the reader.
            let key = label
                .text
                .split_once(' ')
                .map_or(label.text, |(key, _)| key);
            self.buttons
                .push((start..start + label.text.width(), key.width(), target));
        }
        self.text.push_str(label.text);
    }

    fn labels(labels: &[Label]) -> Self {
        let mut footer = Self::default();
        for &label in labels {
            footer.push(label);
        }
        footer
    }

    // Select one complete row before registering any of its controls.
    fn choose(width: usize, rows: &[&[Label]]) -> Self {
        rows.iter()
            .copied()
            .find(|row| row.iter().map(|label| label.text.width()).sum::<usize>() <= width)
            .map(Self::labels)
            .unwrap_or_default()
    }
}

/// Prefer complete key hints over cutting a command off at the pane edge.
pub(super) fn hint(width: usize, choices: &[&'static str]) -> &'static str {
    choices
        .iter()
        .copied()
        .find(|s| s.width() <= width)
        .unwrap_or_default()
}

impl Reader {
    fn paint_footer(&mut self, buf: &mut Buffer, area: Rect, row: Footer, style: Style) {
        self.paint_footer_row(buf, area, row, Paint::Controls(style));
    }

    fn paint_footer_row(&mut self, buf: &mut Buffer, area: Rect, row: Footer, paint: Paint) {
        let style = match paint {
            Paint::Controls(style) => style,
            Paint::Notice(color) => Style::new().fg(color),
            Paint::Success(_) => Style::new().fg(self.palette.muted),
        };
        let width = usize::from(area.width);
        let clipped = row.text.width() > width;
        let text = if clipped {
            fit(&row.text, width)
        } else {
            row.text
        };
        let (end, _) = buf.set_stringn(area.x, area.y, &text, width, style);
        if let Paint::Success(len) = paint {
            let label = Rect {
                width: (len as u16).min(end - area.x),
                ..area
            };
            buf.set_style(label, style.fg(self.palette.success).bold());
        }
        let controls = matches!(paint, Paint::Controls(_));
        if controls
            && self.file_scroll.is_none()
            && (self.changed() || !matches!(self.notice, Notice::None) || self.canceled.is_some())
        {
            return;
        }
        // The ellipsis replaces part of a label and never belongs to its target.
        let visible = usize::from(end - area.x).saturating_sub(usize::from(clipped));
        for (cells, key_width, target) in row.buttons {
            if cells.end <= visible {
                let rect = Rect::new(area.x + cells.start as u16, area.y, cells.len() as u16, 1);
                if !controls {
                    buf.set_style(rect, style.fg(self.palette.accent));
                } else if self.mode == Mode::Read && target == Target::Key(Key::Char('.')) {
                    buf.set_style(rect, style.fg(self.palette.comment).bold());
                } else if self.mode != Mode::Read || self.file_scroll.is_some() {
                    buf.set_style(
                        Rect {
                            width: key_width as u16,
                            ..rect
                        },
                        style.fg(self.palette.accent),
                    );
                }
                self.pointer.add(rect, target);
            }
        }
    }

    pub(super) fn draw_file_footer(&mut self, buf: &mut Buffer, area: Rect) {
        const COPY: Label = key("y Copy path", Key::Char('y'));
        let row = Footer::choose(
            usize::from(area.width),
            &[&[COPY, WIDE, BACK], &[COPY, GAP, ESC]],
        );
        self.paint_footer(buf, area, row, Style::new().fg(self.palette.text));
    }

    pub(super) fn draw_inspect_footer(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        source: bool,
        image: bool,
    ) {
        const PREVIEW: Label = key("↵ preview", Key::Enter);
        const SOURCE: Label = key("↵ source", Key::Enter);
        const HD: Label = key("g HD", Key::Char('g'));
        const LEFT: Label = key("←", Key::Left);
        const RIGHT: Label = key("→", Key::Right);
        let width = usize::from(area.width);
        let row = if source {
            Footer::choose(
                width,
                &[
                    &[text("↑↓ scroll    "), PREVIEW, text("    "), BACK],
                    &[PREVIEW, GAP, BACK],
                    &[PREVIEW, GAP, ESC],
                ],
            )
        } else if image {
            Footer::choose(
                width,
                &[
                    &[
                        HD,
                        text("    "),
                        LEFT,
                        RIGHT,
                        text(" figures    "),
                        SOURCE,
                        text("    "),
                        BACK,
                    ],
                    &[HD, WIDE, SOURCE, WIDE, BACK],
                    &[HD, GAP, SOURCE, text(" "), ESC],
                ],
            )
        } else {
            Footer::choose(
                width,
                &[
                    &[
                        LEFT,
                        RIGHT,
                        text(" figures    ↑↓ scroll    "),
                        SOURCE,
                        text("    "),
                        BACK,
                    ],
                    &[LEFT, RIGHT, text(" figures  "), SOURCE, GAP, BACK],
                    &[SOURCE, GAP, BACK],
                ],
            )
        };
        self.paint_footer(buf, area, row, Style::new().fg(self.palette.muted));
    }

    // In a tall pane a second footer row can borrow the gap below the
    // document. A short pane has a compact panel in that space instead.
    fn extra_review_row(&self, rows: usize) -> bool {
        match self.mode {
            Mode::Decide(..) => {
                self.page.width < 32 || self.pointer.decision_row == Some(rows as u16 - 1)
            }
            Mode::Note(i) => {
                (10..=14).contains(&rows) && self.control_rows(i, self.page.width) == 2
            }
            _ => false,
        }
    }

    fn decision_footer(&mut self, buf: &mut Buffer, area: Rect, decision: Decision) {
        let (long, short) = match decision {
            Decision::Accept => ("Enter Accept & save", "↵ Accept & save"),
            Decision::Reject => ("Enter Reject & save", "↵ Reject & save"),
            Decision::Resolve => ("Enter Resolve & save", "↵ Resolve & save"),
        };
        let cancel = button("Esc Cancel", Target::Back);
        let style = Style::new().fg(self.palette.text);
        let mut save_area = area;
        if self.pointer.decision_row == Some(area.y) {
            save_area.y -= 1;
        }
        if area.width >= 32 {
            let row = Footer::choose(
                area.width.into(),
                &[
                    &[key(long, Key::Enter), WIDE, cancel],
                    &[key(short, Key::Enter), WIDE, cancel],
                ],
            );
            self.paint_footer(buf, save_area, row, style);
        } else {
            let save = key(hint(area.width.into(), &[long, short]), Key::Enter);
            let mut cancel_area = area;
            if save_area.y == area.y {
                cancel_area.y -= 1;
            }
            self.paint_footer(
                buf,
                save_area,
                Footer::choose(area.width.into(), &[&[save]]),
                style,
            );
            self.paint_footer(
                buf,
                cancel_area,
                Footer::choose(area.width.into(), &[&[cancel]]),
                style,
            );
        }
    }

    fn note_footer(&mut self, buf: &mut Buffer, area: Rect, index: usize) {
        const PREV: Label = key("←", Key::Char(','));
        const NEXT: Label = key("→", Key::Char('.'));
        const MENU: Label = key("↵ Menu", Key::Enter);
        let style = Style::new().fg(self.palette.text);
        let width = usize::from(area.width);
        let preview = self.other_side();
        if !self.comments.local_controls {
            let rows = self.controls(index, width);
            if rows.len() > 2 || rows.len() > 1 && buf.area.height < 10 {
                // Keep Reply and Menu on one line when Resolve only fits in the menu.
                if let [_, reply] = rows.as_slice()
                    && self.comparison(index).is_none()
                {
                    reply.paint(&mut self.pointer, buf, area);
                } else {
                    let row = Footer::choose(width, &[&[MENU, GAP, BACK]]);
                    self.paint_footer(buf, area, row, style);
                }
                return;
            }
            for (i, buttons) in rows.iter().rev().enumerate() {
                let row = Rect {
                    y: area.y - i as u16,
                    ..area
                };
                buttons.paint(&mut self.pointer, buf, row);
            }
            // A 38-column pane has exactly 33 cells for each row. Put Back
            // after the decisions, and the preview switch after Reply and Menu.
            if rows.len() == 2 && width >= 33 {
                for (y, label) in [(area.y - 1, BACK), (area.y, preview)] {
                    let size = label.text.width() as u16;
                    self.paint_footer(
                        buf,
                        Rect::new(area.right() - size, y, size, 1),
                        Footer::choose(size.into(), &[&[label]]),
                        style,
                    );
                }
                return;
            }
            // Leave room for Back or a document-wide comparison when possible.
            let used = rows.last().map_or(0, |row| row.width());
            if width > used + 2 {
                let room = width - used - 2;
                let tail = if self.revision.doc().summary().suggestions > 0 {
                    Footer::choose(room, &[&[preview, GAP, BACK], &[BACK]])
                } else {
                    Footer::choose(room, &[&[BACK]])
                };
                let x = area.x + used as u16 + 2;
                self.paint_footer(buf, Rect::new(x, area.y, room as u16, 1), tail, style);
            }
            return;
        }
        let movement = if self.revision.doc().summary().suggestions > 0 {
            Footer::choose(
                width,
                &[
                    &[
                        PREV,
                        text(" "),
                        NEXT,
                        text(" Notes   "),
                        preview,
                        WIDE,
                        BACK,
                    ],
                    &[PREV, NEXT, text(" Notes  "), preview, GAP, ESC],
                    &[PREV, NEXT, GAP, preview, GAP, ESC],
                    &[preview, GAP, ESC],
                    &[preview],
                ],
            )
        } else {
            Footer::choose(
                width,
                &[
                    &[PREV, text(" "), NEXT, text(" Notes   "), BACK],
                    &[PREV, NEXT, text(" Notes  "), ESC],
                ],
            )
        };
        self.paint_footer(buf, area, movement, style);
    }

    fn panel_footer(&self) -> Footer {
        let width = self.page.width;
        match self.mode {
            Mode::Footnote(_) => Footer::choose(
                width,
                &[
                    &[text("↑↓ scroll   n close   "), BACK],
                    &[text("↑↓ scroll   "), BACK],
                    &[text("↑↓   "), BACK],
                ],
            ),
            Mode::Note(_) | Mode::Decide(..) => Footer::default(),
            Mode::Reattach { .. } => Footer::choose(
                width,
                &[
                    &[
                        key("↵ attach here", Key::Enter),
                        WIDE,
                        key("Esc keep draft", Key::Esc),
                    ],
                    &[key("↵ attach", Key::Enter), GAP, BACK],
                    &[key("↵ attach", Key::Enter), GAP, ESC],
                ],
            ),
            Mode::Actions { .. } => {
                const CHOOSE: Label = key("↵ choose", Key::Enter);
                Footer::choose(
                    width,
                    &[
                        &[text("↑↓ move   "), CHOOSE, WIDE, BACK],
                        &[text("↑↓  "), CHOOSE, GAP, ESC],
                    ],
                )
            }
            Mode::Contents => {
                const JUMP: Label = key("Enter jump", Key::Enter);
                Footer::choose(
                    width,
                    &[
                        &[text("j k move   "), JUMP, WIDE, BACK],
                        &[text("j k move  "), JUMP, GAP, ESC],
                        &[text("j k  "), key("↵ jump", Key::Enter), GAP, ESC],
                    ],
                )
            }
            Mode::Links(_) => {
                const COPY: Label = key("y copy", Key::Char('y'));
                if self.max_scroll > 0 {
                    Footer::choose(
                        width,
                        &[
                            &[text("↑↓ scroll"), GAP, COPY, GAP, BACK],
                            &[text("↑↓"), GAP, COPY, GAP, ESC],
                        ],
                    )
                } else {
                    Footer::choose(width, &[&[COPY, WIDE, BACK], &[COPY, GAP, ESC]])
                }
            }
            Mode::Feedback { .. }
                if self
                    .revision
                    .doc()
                    .waiting_on(WaitsOn::Agent)
                    .next()
                    .is_some() =>
            {
                const COPY: Label = key("y copy", Key::Char('y'));
                const COPY_MESSAGE: Label = key("y copy message", Key::Char('y'));
                if self.max_scroll > 0 {
                    Footer::choose(
                        width,
                        &[
                            &[text("↑↓ scroll"), GAP, COPY_MESSAGE, GAP, BACK],
                            &[text("↑↓ scroll"), GAP, COPY, GAP, BACK],
                            &[text("↑↓"), GAP, COPY, GAP, BACK],
                            &[text("↑↓"), GAP, COPY, GAP, ESC],
                        ],
                    )
                } else {
                    Footer::choose(width, &[&[COPY_MESSAGE, WIDE, BACK], &[COPY, GAP, BACK]])
                }
            }
            Mode::Feedback { .. } if self.max_scroll == 0 => Footer::choose(width, &[&[BACK]]),
            Mode::Help | Mode::Feedback { .. } | Mode::Markdown(_) => Footer::choose(
                width,
                &[&[text("↑↓ scroll   "), BACK], &[text("↑↓ scroll  "), ESC]],
            ),
            Mode::Find => {
                Footer::plain(hint(width, &["Enter keep   Esc back", "↵ keep  Esc back"]))
            }
            Mode::Compose { .. } => Footer::plain(hint(
                width,
                &[
                    "Enter save to file   Alt+Enter new line   Esc cancel",
                    "Enter save to file   Esc cancel",
                    "Enter save  Esc cancel",
                    "↵ save Esc cancel",
                ],
            )),
            Mode::Edit => Footer::plain(self.edit_hint()),
            Mode::Read | Mode::Inspect { .. } => Footer::default(),
        }
    }

    fn edit_hint(&self) -> &'static str {
        let width = self.page.width;
        if self.input.manual_pending {
            hint(
                width,
                &[
                    "Can't select this match · Enter to edit manually",
                    "No selection · Enter to edit manually",
                    "No selection · ↵ to edit",
                    "Enter manual edit",
                ],
            )
        } else if self.input.selected_to.is_some() {
            hint(
                width,
                &[
                    "Type to replace   ↵ save   Esc cancel",
                    "Replace  ↵ save  Esc",
                    "Replace  ↵ save",
                ],
            )
        } else {
            hint(
                width,
                &[
                    "Editing   Enter save   Alt+Enter new line   Esc cancel",
                    "Editing   ↵ save   Esc cancel",
                    "↵ save  Esc cancel",
                    "↵ save Esc cancel",
                ],
            )
        }
    }

    pub(super) fn match_count(&self) -> String {
        let found = &self.search.matches;
        if found.is_empty() {
            return "No matches".into();
        }
        let n = found.partition_point(|(p, _)| *p <= self.place.point);
        format!("{} / {}", n.max(1), found.len())
    }

    /// The key and the view it switches to.
    fn other_side(&self) -> Label {
        match self.side {
            Projection::Original => PROPOSED,
            Projection::Proposed => ORIGINAL,
        }
    }

    fn focus_hint(&self) -> Label {
        if self.page.stacked_table(self.place.point.block) {
            text("↑↓  j/k  ←→ line  ")
        } else {
            text("↑↓ line  j/k passage  ")
        }
    }

    fn page_controls(&self, room: usize) -> Footer {
        if self.focus {
            return Footer::choose(room, &[&[self.focus_hint()], &[text("↑↓ line  ")]]);
        }
        if self.place.marked {
            return if self.page.blocks[self.place.point.block].expandable() {
                Footer::choose(room, &[&[EXPAND, GAP]])
            } else if self.can_edit() {
                Footer::choose(room, &[&[EDIT, GAP]])
            } else {
                Footer::default()
            };
        }
        let (next, short) = if self.pages.end >= self.comments.position(self.page.rows.len()) {
            if self.comments.top(&self.place) == 0 {
                return Footer::default();
            }
            (key("Top ↑", Key::Home), key("Top", Key::Home))
        } else {
            (key("Next ›", Key::PageDown), key("›", Key::PageDown))
        };
        Footer::choose(
            room,
            &[
                &[key("‹ Back", Key::PageUp), GAP, next, GAP],
                &[key("‹", Key::PageUp), text(" "), short, GAP],
            ],
        )
    }

    fn page_min_width(&self) -> usize {
        let mut width = MENU.text.width() + GAP.text.width() + SHORT_HELP.text.width();
        if !self.page.notes.is_empty() {
            width += NOTE.text.width() + GAP.text.width();
        }
        width
    }

    fn page_footer(&self, width: usize) -> Footer {
        let notes = !self.page.notes.is_empty();
        // Reserve review, menu and help before adding page or display controls.
        // A pending preview already owns the rightmost cells, even at 22 columns.
        let gap = GAP.text.width();
        let review = if notes { NOTE.text.width() + gap } else { 0 };
        let menu = MENU.text.width() + gap;
        let required = self.page_min_width();
        if width < required {
            let dot = key(".", Key::Char('.'));
            let enter = key("↵", Key::Enter);
            let space = text(" ");
            return Footer::choose(
                width,
                &[
                    &[NOTE, space, MENU, space, SHORT_HELP],
                    &[NOTE, GAP, enter, GAP, SHORT_HELP],
                    &[dot, space, MENU, space, SHORT_HELP],
                    &[dot, space, enter, space, SHORT_HELP],
                ],
            );
        }
        let mut row = self.page_controls(width - required);
        let help = if row.text.width() + review + menu + HELP.text.width() <= width {
            HELP
        } else {
            SHORT_HELP
        };
        let menu_at = width - menu - help.text.width();
        if notes {
            if !row.text.is_empty() && row.text.width() + gap + review <= menu_at {
                row.push(GAP);
            }
            row.push(NOTE);
            row.push(GAP);
        }
        let has_counts = self
            .visible_rows()
            .any(|r| self.page.blocks[r.block].counts.is_some());
        for (show, label) in [
            (
                self.revision.doc().summary().suggestions > 0,
                self.other_side(),
            ),
            (
                self.first_footnote().is_some(),
                key("n footnote", Key::Char('n')),
            ),
            (has_counts, key("d bars", Key::Char('d'))),
        ] {
            if show && row.text.width() + label.text.width() + gap <= menu_at {
                row.push(label);
                row.push(GAP);
            }
        }
        row.text.push_str(&" ".repeat(menu_at - row.text.width()));
        row.push(MENU);
        row.push(GAP);
        row.push(help);
        row
    }

    fn reading_detail(&self, width: usize) -> Footer {
        let mut row = Footer::default();
        let editable = self.place.marked && self.can_edit();
        if !self.search.query.is_empty() {
            if self.search.matches.is_empty() {
                return Footer::plain(hint(width, &["No matches", "0 hits"]));
            }
            // The preview button can leave as few as six cells. Keep the
            // current match legible before offering navigation or editing.
            let count = self.match_count();
            let full = format!("{count}   n N");
            let compact = count.replace(' ', "");
            let navigation = format!("{compact}  n N");
            let edit_width = if editable {
                GAP.text.width() + EDIT.text.width()
            } else {
                0
            };
            row.text = if full.width() + edit_width <= width {
                full
            } else if navigation.width() <= width {
                navigation
            } else if compact.width() <= width {
                compact
            } else {
                "n N".into()
            };
            if editable && row.text.width() + edit_width <= width {
                row.push(GAP);
                row.push(EDIT);
            }
        } else if self.place.marked {
            return if editable {
                Footer::choose(width, &[&[EDIT, GAP, COMMENT], &[EDIT]])
            } else if self.block_target().is_ok() {
                Footer::choose(width, &[&[COMMENT]])
            } else {
                Footer::default()
            };
        }
        row
    }

    fn reading_keys(&self, room: usize) -> Footer {
        if self.focus {
            Footer::choose(
                room,
                &[
                    &[self.focus_hint(), ACTIONS, WIDE, HELP],
                    &[text("↑↓ line  "), MENU],
                    &[MENU],
                ],
            )
        } else if self.page.width >= 48 {
            Footer::choose(room, &[&[ACTIONS, WIDE, HELP, text("   q quit")], &[MENU]])
        } else if !self.place.marked && self.search.query.is_empty() {
            Footer::choose(
                room,
                &[
                    &[
                        text("↑↓ scroll  ←→ blocks  "),
                        MENU,
                        GAP,
                        SHORT_HELP,
                        text(" q"),
                    ],
                    &[text("←→ blocks  "), MENU, GAP, SHORT_HELP, text("  q")],
                    &[text("←→ blocks  "), MENU],
                    &[text("←→  "), MENU],
                    &[MENU],
                ],
            )
        } else {
            Footer::choose(room, &[&[MENU, GAP, SHORT_HELP, text("  q")], &[MENU]])
        }
    }

    fn draw_reading_footer(&mut self, buf: &mut Buffer, area: Rect) {
        let width = usize::from(area.width);
        let muted = Style::new().fg(self.palette.muted);
        let secondary = Style::new().fg(self.palette.secondary);
        let detail = self.reading_detail(width);
        let room = if detail.text.is_empty() {
            width
        } else {
            width.saturating_sub(detail.text.width() + 2)
        };
        let keys = self.reading_keys(room);
        if keys.text.is_empty() {
            self.paint_footer(buf, area, detail, secondary);
            return;
        }

        let total = self.comments.position(self.page.rows.len());
        let percent = self.pages.end.min(total) * 100 / total;
        let mut prefix = format!("{percent}%   ");
        if prefix.width() + keys.text.width() > room {
            prefix.clear();
        }
        let tail = prefix.width() + keys.text.width();
        let detail_width = detail.text.width();
        let x = area.x;
        self.paint_footer(
            buf,
            Rect::new(x, area.y, detail_width as u16, 1),
            detail,
            secondary,
        );
        let x = x + detail_width as u16;
        let gap = if self.has_navigation() && detail_width == 0 {
            0
        } else {
            usize::from(area.right() - x) - tail
        };
        let (x, _) = buf.set_stringn(
            x,
            area.y,
            format!("{}{prefix}", " ".repeat(gap)),
            usize::from(area.right() - x),
            muted,
        );
        self.paint_footer(buf, Rect::new(x, area.y, area.right() - x, 1), keys, muted);
    }

    fn reading_controls_width(&self, width: usize) -> usize {
        let gap = GAP.text.width();
        let menu = MENU.text.width();
        if !self.page.notes.is_empty() || (!self.place.marked && self.has_navigation()) {
            let basic = self.page_min_width();
            let compare = basic + self.other_side().text.width() + gap;
            if self.revision.doc().summary().suggestions > 0
                && width >= compare + super::file::MIN_LABEL.width() + gap
            {
                return compare;
            }
            return basic;
        }
        if !self.place.marked {
            return menu;
        }
        let detail = if self.page.blocks[self.place.point.block].expandable() {
            EXPAND.text.width()
        } else {
            self.reading_detail(width).text.width()
        };
        detail + gap + menu
    }

    fn draw_footer(&mut self, buf: &mut Buffer, mut area: Rect, header: bool) {
        match self.mode {
            Mode::Note(i) => return self.note_footer(buf, area, i),
            Mode::Decide(_, d) => return self.decision_footer(buf, area, d),
            _ => {}
        }
        // A saved reply is still pending after its one-command save notice goes away.
        // Reserve the same cells across page turns, selections and focus changes.
        if self.mode == Mode::Read
            && self.draft.is_none()
            && !self.revision.doc().has_errors()
            && self
                .revision
                .doc()
                .waiting_on(WaitsOn::Agent)
                .next()
                .is_some()
        {
            const PREVIEW: Label = key("s preview", Key::Char('s'));
            let size = PREVIEW.text.width() as u16;
            let button = Rect::new(area.right() - size, area.y, size, 1);
            self.paint_footer(
                buf,
                button,
                Footer::choose(size.into(), &[&[PREVIEW]]),
                Style::new().fg(self.palette.accent),
            );
            area.width -= size + 2;
        }
        // Reserve the pending preview and complete review actions first. A
        // short pane can have sections without space for a navigation line.
        if self.mode == Mode::Read
            && !header
            && self.draft.is_none()
            && !self.revision.doc().has_errors()
            && self.first_change.is_none()
            && self.search.query.is_empty()
        {
            let width = usize::from(area.width);
            let gap = GAP.text.width();
            let reserve = self.reading_controls_width(width);
            let path = self.file_label(width.saturating_sub(reserve + gap));
            if !path.is_empty() {
                self.paint_file_label(buf, area.x, area.y, &path);
                let used = (path.width() + gap) as u16;
                area.x += used;
                area.width -= used;
                // Short panes have no navigation row. Keep the current heading
                // beside the path only if both it and the actions fit in full.
                if let Some(id) = self.current_heading()
                    && let title = self.page.blocks[id].text.replace('\n', " ")
                    && title.width() + gap + reserve <= usize::from(area.width)
                {
                    let style = Style::new().fg(self.palette.muted);
                    let (end, _) = buf.set_stringn(area.x, area.y, &title, title.width(), style);
                    self.pointer.add(
                        Rect::new(area.x, area.y, end - area.x, 1),
                        Target::Key(Key::Char('o')),
                    );
                    let used = end - area.x + gap as u16;
                    area.x += used;
                    area.width -= used;
                }
            }
        }
        let width = usize::from(area.width);
        let p = &self.palette;
        let (row, color) = if self.mode != Mode::Read {
            let color = if self.input.manual_pending {
                p.warning
            } else {
                p.muted
            };
            (self.panel_footer(), color)
        } else if self.draft.is_some() {
            (
                Footer::choose(
                    width,
                    &[
                        &[text("Draft kept · "), RESUME],
                        &[key("c resume draft", Key::Char('c'))],
                    ],
                ),
                p.warning,
            )
        } else if self.first_change.is_some() {
            const REVIEW: Label = key(". review", Key::Char('.'));
            (
                Footer::choose(
                    width,
                    &[
                        &[text("Updated · "), REVIEW],
                        &[REVIEW, text(" update")],
                        &[REVIEW],
                        &[key(". new", Key::Char('.'))],
                    ],
                ),
                p.comment,
            )
        } else if self.revision.doc().has_errors() {
            (
                Footer::plain(hint(
                    width,
                    &["Markup error · s details", "Error · s details"],
                )),
                p.danger,
            )
        } else if self.search.query.is_empty()
            && ((!self.place.marked && self.has_navigation()) || !self.page.notes.is_empty())
        {
            (self.page_footer(width), p.muted)
        } else if self.place.marked
            && self.page.blocks[self.place.point.block].expandable()
            && self.search.query.is_empty()
        {
            (
                Footer::choose(
                    width,
                    &[
                        &[EXPAND, WIDE, ACTIONS, WIDE, COMMENT, WIDE, HELP],
                        &[EXPAND, WIDE, MENU, WIDE, HELP],
                        &[EXPAND, GAP, MENU],
                        &[MENU],
                    ],
                ),
                p.secondary,
            )
        } else {
            return self.draw_reading_footer(buf, area);
        };
        self.paint_footer(buf, area, row, Style::new().fg(color));
    }
}

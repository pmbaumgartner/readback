//! Plan the page footer before pagination so a wrapped message reserves
//! exactly the space its labels will occupy.
use super::{
    Footer, GAP, Key, Label, Mode, Notice, ORIGINAL, Paint, RESUME, Reader, hint, key, text,
};
use crate::reader::text::{clean, wrap};
use ratatui_core::{buffer::Buffer, layout::Rect};
use unicode_width::UnicodeWidthStr;

const UNDO: Label = key("u Undo", Key::Char('u'));
const PREVIEW: Label = key("s Preview", Key::Char('s'));
const RESTORE: Label = key("u restore draft", Key::Char('u'));
const DOT: Label = text(" · ");
const SPACE: Label = text("    ");
const SAVED: Label = text(" · saved");

struct Message {
    above: Option<Footer>,
    last: Footer,
    paint: Paint,
}

impl Message {
    fn suggestion(width: usize, remaining: usize) -> Self {
        let progress = match remaining {
            0 => "Saved · No notes left".to_owned(),
            1 => "Saved · 1 note left".to_owned(),
            n => format!("Saved · {n} notes left"),
        };
        let room = width.saturating_sub(GAP.text.width() + UNDO.text.width());
        let mut row = Footer::plain(hint(
            room,
            &[&progress, &format!("Saved · {remaining} left"), "Saved"],
        ));
        row.push(GAP);
        row.push(UNDO);
        Self::one(row, Paint::Success("Saved".width()))
    }

    fn one(last: Footer, paint: Paint) -> Self {
        Self {
            above: None,
            last,
            paint,
        }
    }

    fn success(width: usize, label: Label, gap: Label, actions: &[Label]) -> Self {
        Self::pair(
            width,
            &[label],
            gap,
            actions,
            Paint::Success(label.text.width()),
        )
    }

    /// Keep each group intact, including the keys and verbs of both actions.
    fn pair(width: usize, left: &[Label], gap: Label, right: &[Label], paint: Paint) -> Self {
        let mut row = Footer::labels(left);
        let needed = gap.text.width() + right.iter().map(|l| l.text.width()).sum::<usize>();
        if row.text.width() + needed > width {
            return Self {
                above: Some(row),
                last: Footer::labels(right),
                paint,
            };
        }
        row.push(gap);
        for &label in right {
            row.push(label);
        }
        Self::one(row, paint)
    }

    /// Free text may contain paths, errors or apparent shortcuts. It never
    /// contributes a button. Prefer a break between hints where possible.
    fn plain(width: usize, message: &str, paint: Paint) -> Self {
        let s = clean(message).replace('\n', " ");
        if s.width() <= width {
            return Self::one(Footer::plain(&s), paint);
        }
        let end = wrap(&s, width)[0].end;
        let at = s[..end]
            .rfind("  ")
            .filter(|&at| s[at..].trim_start().width() <= width)
            .unwrap_or(end);
        Self {
            above: Some(Footer::plain(&s[..at])),
            last: Footer::plain(s[at..].trim_start()),
            paint,
        }
    }
}

pub(in crate::reader) struct PageFooter {
    pub(in crate::reader) reserved: usize,
    pub(in crate::reader) on_progress: bool,
    message: Option<Message>,
}

impl PageFooter {
    pub(in crate::reader) fn draw(
        self,
        reader: &mut Reader,
        buf: &mut Buffer,
        x: u16,
        header: bool,
    ) {
        let y = if self.on_progress {
            0
        } else {
            buf.area.bottom() - 1
        };
        let area = Rect::new(x, y, reader.page.width as u16, 1);
        let Some(Message {
            above,
            last,
            mut paint,
        }) = self.message
        else {
            if self.reserved > 0 {
                reader.draw_footer(buf, area, header);
            }
            return;
        };
        if matches!(reader.notice, Notice::SuggestionSaved)
            && let Mode::Note(i) = reader.mode
        {
            reader.note_footer(buf, Rect { y: y - 1, ..area }, i);
        }
        if let Some(first) = above {
            reader.paint_footer_row(buf, Rect { y: y - 1, ..area }, first, paint);
            if matches!(paint, Paint::Success(_)) {
                paint = Paint::Notice(reader.palette.muted);
            }
        }
        reader.paint_footer_row(buf, area, last, paint);
    }
}

impl Reader {
    pub(in crate::reader) fn layout_footer(&self, rows: usize, progress_room: usize) -> PageFooter {
        let quiet = self.quiet && self.mode == Mode::Read && self.draft.is_none();
        let message = self.message(if quiet {
            progress_room
        } else {
            self.page.width
        });
        // Borrow the progress line for brief confirmations so quiet mode
        // keeps even the last task on the page under the pointer.
        let on_progress = quiet
            && matches!(
                self.notice,
                Notice::TaskSaved(_)
                    | Notice::Saved
                    | Notice::SuggestionSaved
                    | Notice::FeedbackSaved
                    | Notice::Undone
                    | Notice::ThreadResolved
                    | Notice::ShowOriginal
            )
            && message
                .as_ref()
                .is_some_and(|m| m.above.is_none() && m.last.text.width() <= progress_room);
        let reserved = if on_progress {
            0
        } else if matches!(self.notice, Notice::SuggestionSaved)
            && matches!(self.mode, Mode::Note(_))
        {
            // Keep the next discussion's actions available alongside Undo.
            2 + usize::from(self.extra_review_row(rows))
        } else if let Some(message) = &message {
            // Reading and editing already have a blank row above the keys.
            let gap = !self.quiet && matches!(self.mode, Mode::Read | Mode::Edit);
            1 + usize::from(message.above.is_some() && !gap)
        } else if quiet && self.first_change.is_none() {
            0
        } else {
            1 + usize::from(self.extra_review_row(rows))
        };
        PageFooter {
            reserved,
            on_progress,
            message,
        }
    }

    fn message(&self, room: usize) -> Option<Message> {
        let width = self.page.width;
        let p = &self.palette;
        let warning = Paint::Notice(p.warning);
        let secondary = Paint::Notice(p.secondary);
        Some(match &self.notice {
            Notice::Saved => Message::success(width, text("Saved"), DOT, &[UNDO]),
            Notice::SuggestionSaved => Message::suggestion(width, self.page.notes.len()),
            Notice::FeedbackSaved => {
                Message::success(width, text("Saved"), SPACE, &[PREVIEW, GAP, UNDO])
            }
            Notice::ThreadResolved => Message::success(width, text("Resolved"), DOT, &[UNDO]),
            Notice::TaskSaved(checked) => {
                let label = text(if *checked { "Checked" } else { "Unchecked" });
                let success = Paint::Success(label.text.width());
                if self.quiet {
                    let row = Footer::choose(
                        room,
                        &[&[label, SAVED, SPACE, UNDO], &[label, GAP, UNDO], &[UNDO]],
                    );
                    Message::one(row, success)
                } else {
                    Message::pair(width, &[label, SAVED], SPACE, &[UNDO], success)
                }
            }
            Notice::Undone => {
                let label = text("Undone");
                let row = Footer::choose(room, &[&[label, SAVED], &[label]]);
                Message::one(row, Paint::Success(label.text.width()))
            }
            Notice::ShowOriginal => Message::one(Footer::labels(&[ORIGINAL]), secondary),
            Notice::UnsavedDraft => Message::pair(
                width,
                &[text("Draft not saved")],
                GAP,
                &[text("q quit"), GAP, RESUME],
                warning,
            ),
            Notice::DiscardEdit => {
                let keep = text("Esc Keep editing");
                let long = text("Enter Discard edit");
                let room = width.saturating_sub(GAP.text.width() + keep.text.width());
                let discard = if long.text.width() <= room {
                    long
                } else {
                    text("↵ Discard edit")
                };
                Message::pair(width, &[discard], GAP, &[keep], warning)
            }
            Notice::Info(s) => Message::plain(width, s, secondary),
            Notice::Warning(s) => Message::plain(width, s, warning),
            Notice::Error(s) => Message::plain(width, s, Paint::Notice(p.danger)),
            Notice::None if self.changed() && self.mode == Mode::Edit => {
                Message::plain(width, Notice::EDIT_CONFLICT, warning)
            }
            Notice::None if let Some((mode, _)) = &self.canceled => {
                let label = text(match mode {
                    Mode::Edit => "Edit canceled",
                    Mode::Compose { reply: Some(_), .. } => "Reply canceled",
                    _ => "Comment canceled",
                });
                let row = Footer::choose(
                    width,
                    &[
                        &[label, DOT, RESTORE],
                        &[text("Canceled"), DOT, RESTORE],
                        &[RESTORE],
                    ],
                );
                Message::one(row, secondary)
            }
            Notice::None if self.changed() => Message::plain(
                width,
                hint(width, &["File changed · Esc reload", "Esc reload"]),
                warning,
            ),
            Notice::None => return None,
        })
    }
}

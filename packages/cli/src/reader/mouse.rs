//! Turn presses, drags and the wheel over painted targets into reader commands.
use super::{Mode, Notice, Reader, input::HeldKey, layout::Point, pointer::Target};
use anyhow::Result;
use crossterm::event::{KeyCode as Key, MouseButton, MouseEvent, MouseEventKind as Kind};
use ratatui_core::layout::Position;

impl Reader {
    pub(super) fn mouse(&mut self, event: MouseEvent) -> Result<bool> {
        if self.height == 0 || matches!(self.mode, Mode::Edit | Mode::Find | Mode::Compose { .. }) {
            return Ok(false);
        }
        let point = Position::new(event.column, event.row);
        let pinned = (self.mode == Mode::Read || self.mode.discussion())
            && self.comments.rail.is_some_and(|r| r.contains(point));
        match event.kind {
            Kind::Down(MouseButton::Left) => {
                self.held_key = HeldKey::default();
                self.pointer.press(point, pinned);
                return Ok(false);
            }
            Kind::Up(MouseButton::Left) => {
                let Some(hit) = self.pointer.release(point) else {
                    return Ok(false);
                };
                if self.changed() && self.file_scroll.is_none() && !matches!(hit, Target::Back) {
                    return Ok(false);
                }
                self.notice = Notice::None;
                // Key dispatch consumes the restore offer itself. Clearing it
                // here would turn a tap on "u restore" into an on-disk undo.
                if !matches!(hit, Target::Key(_)) {
                    self.canceled = None;
                }
                self.activate(hit)?;
                if matches!(self.mode, Mode::Resolve(_)) {
                    self.pointer.decision_row = Some(point.y);
                } else if matches!(self.notice, Notice::SuggestionSaved) {
                    self.pointer.saved_at(point);
                }
            }
            Kind::ScrollUp | Kind::ScrollDown => {
                self.pointer.cancel();
                self.wheel(
                    if event.kind == Kind::ScrollDown {
                        2
                    } else {
                        -2
                    },
                    pinned,
                )?;
            }
            Kind::Drag(MouseButton::Left) => {
                let Some((delta, in_rail)) = self.pointer.drag(point.y) else {
                    return Ok(false);
                };
                self.wheel(delta, in_rail)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn wheel(&mut self, delta: isize, pinned: bool) -> Result<()> {
        self.canceled = None;
        if self.file_scroll.is_some() {
            self.scroll_file(delta);
            return Ok(());
        }
        match self.mode {
            _ if pinned => self.comments.scroll(delta),
            Mode::Read if self.focus => {
                for _ in 0..delta.unsigned_abs() {
                    self.step_line(delta > 0);
                }
            }
            Mode::Read => self.scroll_rows(delta),
            Mode::Note(_) | Mode::Footnote(_) if self.comments.showing() => self.scroll_rows(delta),
            Mode::Actions { .. } | Mode::Contents => {
                self.panel_key(if delta > 0 { Key::Down } else { Key::Up })?
            }
            _ => self.scroll_panel(delta),
        }
        Ok(())
    }

    fn activate(&mut self, hit: Target) -> Result<()> {
        match hit {
            Target::Line(point) => self.jump(point),
            Target::Task(block) => self.toggle_task(block)?,
            Target::Continue(row) => self.continue_at(row),
            Target::Footnote(note) => self.toggle_footnote(note),
            Target::Visibility => self.cycle_comments(),
            Target::Back => self.cancel(),
            Target::Key(k) => {
                self.key(k.into())?;
                // The changed table is immediate feedback. Keep the control tappable.
                if self.mode == Mode::Read && k == Key::Char('d') {
                    self.notice = Notice::None;
                }
            }
            Target::Choice(selected) => {
                match self.mode {
                    Mode::Contents => self.outline.selected = selected,
                    Mode::Actions { note, .. } => self.mode = Mode::Actions { note, selected },
                    _ => return Ok(()),
                }
                self.panel_key(Key::Enter)?;
            }
            Target::Passage(i) => {
                if let Mode::Note(active) = self.mode
                    && self.page.notes[active] == self.page.notes[i]
                {
                    self.close();
                } else {
                    self.show_note(i);
                }
            }
            Target::Reply(i) => {
                self.show_note(i);
                self.compose(Some(i), false);
            }
            Target::Decide(i, decision) => self.decide_from_control(i, decision)?,
            Target::Thread(i) => {
                self.show_note(i);
                self.open_actions(Some(i));
            }
            Target::Heading(block) | Target::Block(block) => {
                if self.mode.discussion() {
                    self.stay_here();
                }
                if matches!(hit, Target::Heading(_)) {
                    self.go_to_heading(block);
                } else if self.page.blocks[block].expandable() {
                    self.inspect(block);
                } else {
                    if !self.focus || self.place.point.block != block {
                        self.jump(Point { block, byte: 0 });
                    }
                    self.open_actions(None);
                }
            }
        }
        Ok(())
    }
}

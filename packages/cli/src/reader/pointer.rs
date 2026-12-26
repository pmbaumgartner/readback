//! Hit-test the cells we actually painted. Terminal clients can translate a
//! touch into the same press / drag / release events as a mouse.
use super::{
    Decision,
    layout::{Citation, Point},
};
use crossterm::event::KeyCode as Key;
use ratatui_core::layout::{Position, Rect};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Block(usize),
    Task(usize),
    Line(Point),
    Continue(usize),
    Passage(usize),
    Footnote(Citation),
    Thread(usize),
    Reply(usize),
    Decide(usize, Decision),
    Choice(usize),
    Heading(usize),
    Visibility,
    Back,
    Key(Key),
}

struct Press {
    start: Position,
    last: u16,
    target: Option<Target>,
    pinned: bool,
    dragged: bool,
}

#[derive(Default)]
pub(super) struct Pointer {
    targets: Vec<(Rect, Target)>,
    size: Rect,
    press: Option<Press>,
    last_save: Option<(Position, Instant)>,
    /// Don't put a save button on the row that opened its preview.
    pub decision_row: Option<u16>,
}

impl Pointer {
    pub(super) fn begin(&mut self, area: Rect) {
        if area != self.size {
            self.cancel()
        }
        self.size = area;
        self.targets.clear();
    }
    pub(super) fn cancel(&mut self) {
        self.press = None;
        self.last_save = None;
    }
    pub(super) fn saved_at(&mut self, point: Position) {
        self.last_save = Some((point, Instant::now()));
    }
    /// `pinned` records that the press began in the independently scrolled rail.
    pub(super) fn press(&mut self, point: Position, pinned: bool) {
        // The next discussion can put a different action under the pointer.
        // Ignore the second half of a double-click on Accept or Reject.
        if let Some((previous, at)) = self.last_save.take()
            && point == previous
            && at.elapsed() < Duration::from_millis(400)
        {
            self.press = None;
            return;
        }
        self.press = Some(Press {
            start: point,
            last: point.y,
            target: self.at(point),
            pinned,
            dragged: false,
        });
    }
    /// End the press. A click stays within a cell of where it started, on the
    /// same target, without dragging.
    pub(super) fn release(&mut self, point: Position) -> Option<Target> {
        let press = self.press.take()?;
        if press.dragged
            || point.x.abs_diff(press.start.x) > 1
            || point.y.abs_diff(press.start.y) > 1
            || self.at(point) != press.target
        {
            return None;
        }
        press.target
    }
    /// The rows a held press has moved since its last event, and whether it is
    /// pinned. Any drag event, even along a row, rules out a click.
    pub(super) fn drag(&mut self, row: u16) -> Option<(isize, bool)> {
        let press = self.press.as_mut()?;
        let delta = press.last as isize - row as isize;
        press.last = row;
        press.dragged = true;
        (delta != 0).then_some((delta, press.pinned))
    }
    pub(super) fn add(&mut self, rect: Rect, target: Target) {
        self.targets.push((rect, target))
    }
    pub(super) fn at(&self, point: Position) -> Option<Target> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(point))
            .map(|(_, t)| *t)
    }
}

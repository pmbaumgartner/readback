//! Find in Review: the find panel, without replace, over the text Review draws, so
//! review markup never stands between the words of a match.
use super::{Review, layout::Layout, selection};
use crate::Direction;
use crate::{
    find::{Action, Find},
    rects,
    theme::Palette,
};
use egui::{Context, Key, Modifiers, Rect, Ui};
use std::ops::Range;

/// The find panel and the drawn text it searches.
#[derive(Default)]
pub(super) struct FindState {
    pub(super) find: Find,
    /// Every run's text on a line of its own, and where each run starts in it.
    text: String,
    starts: Vec<usize>,
    /// The layout the text was gathered from.
    layout: Option<u64>,
}

impl FindState {
    /// Refresh the searchable projection when the drawn layout changes.
    fn refresh(&mut self, layout: &Layout) {
        let f = self;
        if f.layout != Some(layout.id) {
            f.layout = Some(layout.id);
            f.text.clear();
            f.starts.clear();
            for run in &layout.runs {
                f.starts.push(f.text.len());
                f.text.push_str(&run.galley.job.text);
                f.text.push('\n');
            }
        }
        f.find.refresh(&f.text, layout.id);
    }

    /// Step through the projection and return document-space navigation targets.
    fn step(
        &mut self,
        layout: &Layout,
        current: Option<usize>,
        direction: Direction,
    ) -> (Option<usize>, Option<Rect>) {
        let from = current
            .and_then(|c| layout.blocks.get(c))
            .and_then(|block| layout.runs.iter().position(|r| r.pos.y >= block.min.y))
            .and_then(|run| self.starts.get(run).copied())
            .unwrap_or(0);
        let Some(range) = self.find.step(from, direction) else {
            return (None, None);
        };
        (
            layout.runs[self.run_at(range.start)].block,
            self.current_rect(layout, &range),
        )
    }

    /// The char range of each match drawn in a run, and whether it is the current one.
    pub(super) fn in_run(&self, run: usize) -> impl Iterator<Item = (usize, usize, bool)> {
        // Each run's text ends before the line break that follows it.
        let span = match self.starts.get(run) {
            Some(&start) => start..self.starts.get(run + 1).copied().unwrap_or(self.text.len()) - 1,
            None => 0..0,
        };
        self.find.in_span(&self.text, span)
    }

    /// The run a text offset falls in.
    fn run_at(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|&s| s <= offset)
            .saturating_sub(1)
    }

    /// Where the current match is drawn, in document space.
    fn current_rect(&self, layout: &Layout, range: &Range<usize>) -> Option<Rect> {
        let mut drawn = vec![];
        let mut run = self.run_at(range.start);
        while run < self.starts.len() && self.starts[run] < range.end {
            let at = layout.runs[run].pos.to_vec2();
            for (a, b, _) in self.in_run(run).filter(|m| m.2) {
                drawn.extend(
                    rects::chars(&layout.runs[run].galley, a, b)
                        .into_iter()
                        .map(|r| r.translate(at)),
                );
            }
            run += 1;
        }
        drawn.into_iter().reduce(Rect::union)
    }
}

impl Review {
    /// Cmd+F opens find, or closes it from its field; while it is open, Cmd+G and
    /// Shift+Cmd+G step and the panel sits under the header.
    pub(super) fn find_bar(&mut self, ui: &mut Ui, p: &Palette) {
        let (selection, layout) = (
            self.session.text_selection.selection(),
            self.session.layout.as_ref(),
        );
        let mut action = self
            .find
            .find
            .shortcuts(ui.ctx(), || match (selection, layout) {
                (Some(sel), Some(layout)) => selection::selected_text(layout, sel),
                _ => String::new(),
            });
        if self.find.find.is_open() && !matches!(action, Some(Action::Close)) {
            // Find searches the whole document, so it is laid out in full.
            self.session.finish_layout(ui.ctx());
            self.refresh_find();
            action = self.find.find.panel(ui, p).or(action);
        }
        match action {
            Some(Action::Step(direction)) => self.step_find(ui.ctx(), direction),
            Some(Action::Close) => {
                // Back to the document; Escape leaves the document's selection alone.
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                super::return_to_document(ui.ctx());
                self.find.find.close();
            }
            _ => {}
        }
    }

    /// Gather the drawn text again when the layout changed, then the matches.
    fn refresh_find(&mut self) {
        let Some(layout) = &self.session.layout else {
            return;
        };
        self.find.refresh(layout);
    }

    /// Move to the next or previous match, from the current one or else from the
    /// current block; its block becomes current and it comes into view.
    fn step_find(&mut self, ctx: &Context, direction: Direction) {
        let Some(layout) = &self.session.layout else {
            return;
        };
        let (block, rect) = self.find.step(layout, self.session.current, direction);
        self.session.current = block.or(self.session.current);
        if let Some(rect) = rect {
            self.show_rect(ctx, rect);
        }
    }
}

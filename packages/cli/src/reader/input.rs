use super::{
    Decision, Mode, Notice, Palette, Reader, Search, Theme, ThemeMode,
    action::Action,
    buffer::Input,
    document::DraftAnchor,
    edit::{breaks_line, saves},
    layout::{Page, Point},
    text::{clean, wrap_input},
};
use anyhow::{Context, Result};
use crossterm::event::{KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers};
use readback_core::{Markup, Projection, TaskMarker};
use std::{
    io,
    ops::Range,
    time::{Duration, Instant},
};
use unicode_width::UnicodeWidthStr;

pub(super) const PROMPT: &str = "› ";

/// The key that last saved the file, and how long to ignore it. Otherwise holding
/// Accept would decide every suggestion. Most terminals send each repeat as another
/// press, so only the timing tells them apart. Another key or a click ends the wait.
#[derive(Default)]
pub(super) struct HeldKey(Option<(Key, KeyModifiers, Instant)>);

impl HeldKey {
    /// Systems wait up to about 660 ms before a held key repeats.
    const FIRST: Duration = Duration::from_millis(750);
    /// After that, repeats arrive many times a second.
    const NEXT: Duration = Duration::from_millis(250);

    pub(super) fn saved(&mut self, key: KeyEvent, now: Instant) {
        self.0 = Some((key.code, key.modifiers, now + Self::FIRST));
    }

    pub(super) fn repeats(&mut self, key: KeyEvent, now: Instant) -> bool {
        self.0 = self
            .0
            .filter(|(code, modifiers, until)| {
                (*code, *modifiers) == (key.code, key.modifiers) && now < *until
            })
            .map(|(code, modifiers, until)| (code, modifiers, until.max(now + Self::NEXT)));
        self.0.is_some()
    }
}

/// How far a key moves through a panel. Every panel reads the same keys this way.
#[derive(Clone, Copy)]
enum Scroll {
    By(isize),
    Start,
    End,
}

impl Scroll {
    /// `page` is how many rows a page key moves.
    fn from_key(k: Key, page: usize) -> Option<Self> {
        let page = page as isize;
        Some(match k {
            Key::Char('j') | Key::Down => Self::By(1),
            Key::Char('k') | Key::Up => Self::By(-1),
            Key::Char(' ') | Key::PageDown => Self::By(page),
            Key::Char('b') | Key::PageUp => Self::By(-page),
            Key::Char('g') | Key::Home => Self::Start,
            Key::Char('G') | Key::End => Self::End,
            _ => return None,
        })
    }

    /// The same move for a list or panel that stops at its ends.
    fn delta(self) -> isize {
        match self {
            Self::By(delta) => delta,
            Self::Start => isize::MIN,
            Self::End => isize::MAX,
        }
    }
}

impl Search {
    pub(super) fn update(&mut self, page: &Page) {
        self.matches.clear();
        if self.query.is_empty() {
            return;
        }
        let Ok(re) = regex::RegexBuilder::new(&regex::escape(&self.query))
            .case_insensitive(true)
            .build()
        else {
            return;
        };
        for (block, b) in page.blocks.iter().enumerate() {
            self.matches.extend(re.find_iter(&b.text).map(|m| {
                (
                    Point {
                        block,
                        byte: m.start(),
                    },
                    m.end(),
                )
            }));
        }
    }
}

impl Reader {
    fn find(&mut self, forward: bool, inclusive: bool) {
        let hits = &self.search.matches;
        if hits.is_empty() {
            return;
        }
        let point = self.place.point;
        let i = if forward {
            hits.partition_point(|(p, _)| *p < point || (!inclusive && *p == point)) % hits.len()
        } else {
            hits.partition_point(|(p, _)| *p < point)
                .checked_sub(1)
                .unwrap_or(hits.len() - 1)
        };
        self.jump(hits[i].0);
    }

    fn search(&mut self) {
        self.search.query.clone_from(&self.input.text);
        self.search.update(&self.page);
        if let Some(origin) = self.back {
            self.place = origin;
        }
        self.find(true, true);
    }

    pub(super) fn paste(&mut self, s: &str) {
        let lines = |s: &str| clean(&s.replace("\r\n", "\n").replace('\r', "\n"));
        if self.height == 0 {
            return;
        }
        if self.mode == Mode::Edit && !self.input.manual_pending {
            self.notice = Notice::None;
            self.insert_prose(&lines(s));
        } else if matches!(self.mode, Mode::Compose { .. }) {
            self.input.insert(&lines(s));
        } else if self.mode == Mode::Find {
            self.input.insert(&lines(s).replace('\n', " "));
            self.search();
        }
    }

    fn note(&mut self, forward: bool) {
        let notes = &self.page.notes;
        if notes.is_empty() {
            self.notice = Notice::Info("No notes · c comment");
            return;
        }
        let block = self.place.point.block;
        let current = match self.mode {
            Mode::Note(i) => Some(i..i + 1),
            _ => self.reviewed.clone(),
        };
        let index = if let Some(span) = current {
            if forward {
                span.end % notes.len()
            } else {
                (span.start + notes.len() - 1) % notes.len()
            }
        } else if let Some(changed) = self.first_change {
            changed
        } else if forward {
            notes.iter().position(|&b| b >= block).unwrap_or(0)
        } else {
            notes
                .iter()
                .rposition(|&b| b <= block)
                .unwrap_or(notes.len() - 1)
        };
        self.show_note(index);
    }

    pub(super) fn show_note(&mut self, index: usize) {
        if self.first_change == Some(index) {
            self.first_change = None;
        }
        self.back.get_or_insert(self.place);
        self.mode = Mode::Note(index);
        self.scroll = 0;
        self.max_scroll = 0;
        self.focus_note(index);
    }

    fn focus_note(&mut self, index: usize) {
        let point = self.highlights(index).first().map_or(
            Point {
                block: self.page.notes[index],
                byte: 0,
            },
            |(p, _)| *p,
        );
        self.jump(point);
    }

    fn toggle_projection(&mut self) {
        self.side = match self.side {
            Projection::Original => Projection::Proposed,
            Projection::Proposed => Projection::Original,
        };
        self.layout(self.page.width);
        if let Mode::Note(i) = self.mode {
            self.focus_note(i);
        }
    }

    fn toggle_theme(&mut self) {
        let (theme, label) = match self.palette.theme {
            Theme::Dark => (Theme::Light, "Light theme"),
            Theme::Light => (Theme::Dark, "Dark theme"),
        };
        self.palette = Palette::new(theme);
        if self.theme_mode == ThemeMode::Remember {
            self.theme_change = Some(theme);
            self.notice = Notice::Info(label);
        } else {
            self.theme_mode = ThemeMode::Temporary;
            self.notice = Notice::Info(match theme {
                Theme::Light => "Light this session",
                Theme::Dark => "Dark this session",
            });
        }
    }

    fn toggle_quiet(&mut self) {
        self.quiet = !self.quiet;
        self.place.marked = self.focus;
    }

    pub(super) fn toggle_task(&mut self, block: usize) -> Result<()> {
        let Some(task) = self.page.blocks[block].task else {
            return Ok(());
        };
        if let TaskMarker::Suggestion(i) = task {
            self.show_note(i);
            return Ok(());
        }
        if self.side == Projection::Proposed {
            self.notice = Notice::ShowOriginal;
            return Ok(());
        }
        let TaskMarker::Editable { checked, .. } = task else {
            self.notice = Notice::Warning("Cannot change this marker");
            return Ok(());
        };
        self.save_task(task)?;
        // Preserve a wrapped reading position. In line focus, moving the
        // mark to a different tapped box would scroll the entire page.
        if !self.focus && (!self.place.marked || self.place.point.block != block) {
            self.jump(Point { block, byte: 0 });
        }
        self.notice = Notice::TaskSaved(!checked);
        Ok(())
    }

    pub(super) fn compose(&mut self, reply: Option<usize>, question: bool) {
        if !self.actions_available() {
            return;
        }
        self.back.get_or_insert(self.place);
        self.scroll = 0;
        self.place.marked = true;
        if let Some(draft) = &self.draft {
            match &draft.anchor {
                DraftAnchor::Passage(Some(source))
                    if reply.is_none() && self.same_passage(source) =>
                {
                    self.start_composing(None, question);
                    return;
                }
                DraftAnchor::Reply(Some(thread))
                    if let Some(i) = self.matching_reply(&draft.passage, thread)
                        && reply.is_none_or(|target| target == i) =>
                {
                    self.show_note(i);
                    self.start_composing(Some(i), question);
                    return;
                }
                _ => {}
            }
            // A partial highlight can prevent attaching to the entire block.
            // Let the reviewer choose a specific discussion instead.
            match reply.map_or_else(|| self.block_reply(), |i| Ok(Some(i))) {
                Ok(reply) => self.mode = Mode::Reattach { reply, question },
                Err(_) if self.page.threads.contains_key(&self.place.point.block) => {
                    self.open_actions(None);
                }
                Err(_) => {
                    self.close();
                    self.notice = Notice::Warning("Draft kept · choose another passage");
                }
            }
        } else if let Some(i) = reply {
            self.start_composing(Some(i), question);
        } else {
            // Resolve the same target that saving would use before taking
            // a draft. A partial highlight can only be answered as a reply.
            let threads = self
                .page
                .threads
                .get(&self.place.point.block)
                .map(Vec::as_slice);
            match (self.block_reply(), threads) {
                (Ok(None), _) => self.start_composing(None, question),
                (Ok(Some(i)), _) | (Err(_), Some(&[i])) => {
                    self.show_note(i);
                    self.start_composing(Some(i), question);
                }
                (Err(_), Some([first, ..])) => {
                    self.show_note(*first);
                    self.notice = Notice::Info("← → choose note  c reply");
                }
                (Err(_), _) => {
                    self.close();
                    self.notice = Notice::Warning("No passage to comment on");
                }
            }
        }
    }

    fn start_composing(&mut self, reply: Option<usize>, question: bool) {
        let draft = self.draft.take();
        self.mode = Mode::Compose {
            reply,
            question: question || draft.as_ref().is_some_and(|d| d.question),
        };
        self.input = draft.map(|d| d.input).unwrap_or_default();
        self.scroll = 0;
    }

    pub(super) fn cycle_comments(&mut self) {
        if self.revision.doc().items.is_empty() {
            self.notice = Notice::Info("No comments · c comment");
            return;
        }
        if self.mode.discussion() {
            self.stay_here();
            self.place.marked = self.focus;
        }
        self.pages.released = None;
        self.quiet = false;
        self.comments.cycle_visibility();
        self.place.inset = 0;
    }

    fn toggle_focus(&mut self) {
        self.focus = !self.focus;
        self.place.marked = self.focus;
        self.pages.reset();
        if !self.focus {
            self.pages.released = Some(self.place);
        }
    }

    pub(super) fn cancel(&mut self) {
        if self.file_scroll.take().is_some() {
            return;
        }
        match self.mode {
            Mode::Help
                if !self.changed()
                    && let Some((mode, scroll)) = self.behind_help.take() =>
            {
                if let Mode::Note(i) = mode {
                    self.show_note(i);
                } else {
                    self.mode = mode;
                    self.scroll = scroll;
                }
            }
            Mode::Read if self.changed() => self.close(),
            Mode::Read if self.focus => self.toggle_focus(),
            Mode::Read => {
                self.search = Search::default();
                self.place.marked = false;
            }
            Mode::Find => {
                self.search = Search::default();
                self.close();
            }
            Mode::Compose { reply, question } if self.changed() => {
                self.keep_draft(reply, question);
                self.close();
            }
            Mode::Compose { reply, .. } => {
                if !self.input.text.is_empty() {
                    self.canceled = Some((self.mode, std::mem::take(&mut self.input)));
                }
                if let Some(i) = reply {
                    self.show_note(i);
                } else {
                    self.close();
                }
            }
            Mode::Reattach { reply: Some(i), .. }
            | Mode::Actions { note: Some(i), .. }
            | Mode::Markdown(i)
            | Mode::Resolve(i)
                if !self.changed() =>
            {
                self.input = Input::default();
                self.show_note(i);
            }
            _ => self.close(),
        }
    }

    /// Use the same ordered choices for rendering and dispatch. In particular,
    /// a reply must target the open thread, even with several on one block.
    pub(super) fn actions(&self, note: Option<usize>) -> Vec<Action> {
        if !self.actions_available() {
            return Vec::new();
        }
        if let Some(i) = note {
            let mut actions = vec![Action::Reply(i), Action::Question(Some(i))];
            if matches!(
                self.revision.doc().items[i].markup,
                Markup::Suggestion { .. }
            ) {
                actions.push(Action::Decide(Decision::Accept));
                actions.push(Action::Decide(Decision::Reject));
                actions.push(Action::Markdown(i));
            } else {
                actions.push(Action::Decide(Decision::Resolve));
            }
            return actions;
        }
        let mut actions = Vec::new();
        if self.side == Projection::Original
            && let Some(TaskMarker::Editable { checked, .. }) =
                self.page.blocks[self.place.point.block].task
        {
            actions.push(Action::ToggleTask { checked });
        }
        if let Some(threads) = self.page.threads.get(&self.place.point.block) {
            let i = threads[0];
            actions.push(Action::Discussion(i));
            // When several threads share a block, let the reader choose the
            // intended one with the arrows before offering a direct reply.
            if threads.len() == 1 {
                actions.extend([Action::Reply(i), Action::Question(Some(i))]);
            }
            if self.page.blocks[self.place.point.block].expandable() {
                actions.push(Action::Expand);
            }
        } else {
            if self.page.blocks[self.place.point.block].expandable() {
                actions.push(Action::Expand);
            }
            if self.can_edit() {
                actions.push(Action::Edit);
            }
            if self.block_target().is_ok() {
                actions.extend([Action::Comment, Action::Question(None)]);
            }
            if !self.page.notes.is_empty() {
                actions.push(Action::NextNote);
            }
        }
        if !self.page.blocks[self.place.point.block].links.is_empty() {
            actions.push(Action::Links);
        }
        if self.page.has_suggestions() {
            actions.push(Action::Compare);
        }
        if !self.page.notes.is_empty() {
            actions.push(Action::Comments);
        }
        actions.extend([Action::Theme, Action::Quiet]);
        actions
    }

    pub(super) fn open_actions(&mut self, note: Option<usize>) {
        if !self.actions_available() {
            return;
        }
        self.back.get_or_insert(self.place);
        self.place.marked = true;
        self.mode = Mode::Actions { note, selected: 0 };
        self.scroll = 0;
    }

    /// A button or menu can target a different thread. Only focus it for
    /// confirmation or a failed save. A successful save opens the next note.
    pub(super) fn decide_from_control(&mut self, i: usize, decision: Decision) -> Result<()> {
        if decision == Decision::Resolve {
            self.show_note(i);
        }
        self.choose_decision(i, decision)
            .inspect_err(|_| self.show_note(i))
    }

    fn choose_decision(&mut self, i: usize, decision: Decision) -> Result<()> {
        if decision == Decision::Resolve {
            self.mode = Mode::Resolve(i);
            self.pointer.decision_row = None;
            self.scroll = 0;
            return Ok(());
        }

        self.decide(i, decision)?;
        // Follow the same order as pressing '.' after the save, including
        // questions and comments. The last note returns to the reading place.
        if !self.page.notes.is_empty() {
            self.note(true);
        }
        self.notice = Notice::SuggestionSaved;
        Ok(())
    }

    /// The action `k` runs in a menu or an open discussion, if it is available there.
    fn action_for(&self, note: Option<usize>, k: Key) -> Option<Action> {
        self.actions(note).into_iter().find(|action| action.is(k))
    }

    fn choose_action(&mut self, action: Action) -> Result<()> {
        if let (Mode::Actions { note: Some(i), .. }, Action::Decide(decision)) = (self.mode, action)
        {
            return self.decide_from_control(i, decision);
        }
        // Drop the temporary menu viewport before opening the real action.
        self.cancel();
        self.act(action)
    }

    /// With no passage marked, a key on the page looks for something on screen to act on.
    fn act_on_page(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Expand => self.expand_visible(),
            Action::Links => self.open_links(),
            Action::Compare if !self.page.has_suggestions() => {}
            _ => self.act(action)?,
        }
        Ok(())
    }

    fn expand_visible(&mut self) {
        let selected = self.place.point.block;
        let block = if self.place.marked {
            Some(selected)
        } else {
            self.visible_rows()
                .map(|row| row.block)
                .min_by_key(|&id| (!self.page.blocks[id].expandable(), id.abs_diff(selected)))
        };
        if let Some(block) = block {
            self.inspect(block);
        } else {
            self.notice = Notice::Info("No passage on this screen");
        }
    }

    fn act(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Expand => self.inspect(self.place.point.block),
            Action::Links => self.show_links(self.place.point.block),
            Action::ToggleTask { .. } => self.toggle_task(self.place.point.block)?,
            Action::Edit => self.begin_edit()?,
            Action::Comment => self.compose(None, false),
            Action::Question(reply) => {
                if let Some(i) = reply {
                    self.show_note(i);
                }
                self.compose(reply, true);
            }
            Action::Discussion(i) => self.show_note(i),
            Action::Reply(i) => {
                self.show_note(i);
                self.compose(Some(i), false);
            }
            Action::Decide(decision) => {
                if let Mode::Note(i) = self.mode {
                    self.choose_decision(i, decision)?;
                }
            }
            Action::Markdown(i) => {
                self.mode = Mode::Markdown(i);
                self.scroll = 0;
            }
            Action::NextNote => self.note(true),
            Action::Compare => self.toggle_projection(),
            Action::Comments => self.cycle_comments(),
            Action::Theme => self.toggle_theme(),
            Action::Quiet => self.toggle_quiet(),
        }
        Ok(())
    }

    fn show_links(&mut self, block: usize) {
        self.back.get_or_insert(self.place);
        self.jump(Point { block, byte: 0 });
        self.mode = Mode::Links(block);
        self.scroll = 0;
    }

    /// Use the marked passage, or the first link on screen when none is marked.
    fn open_links(&mut self) {
        let has_links = |block: &usize| !self.page.blocks[*block].links.is_empty();
        let marked = self.place.marked;
        let block = if marked {
            Some(self.place.point.block).filter(has_links)
        } else {
            self.visible_rows().map(|row| row.block).find(has_links)
        };
        match block {
            Some(block) => self.show_links(block),
            None if marked => self.notice = Notice::Info("No links in this passage"),
            None => self.notice = Notice::Info("No links on this screen"),
        }
    }

    pub(super) fn copy_file_path(&mut self, output: impl io::Write) -> Result<()> {
        // Return to the same passage or discussion, where notices (including
        // clipboard errors) are visible. The displayed path may be escaped.
        self.file_scroll = None;
        let path = self
            .revision
            .snapshot()
            .path
            .to_str()
            .context("Can't copy a non-UTF-8 path")?;
        self.clipboard.copy(output, path)?;
        self.notice = Notice::Info("Copy requested");
        Ok(())
    }

    fn copy_links(&mut self, block: usize) -> Result<()> {
        let addresses: Vec<_> = self.page.blocks[block]
            .links
            .iter()
            .map(|link| link.address.as_str())
            .filter(|address| !address.is_empty())
            .collect();
        let text = addresses.join("\n");
        self.clipboard.copy(io::stdout(), &text)?;
        self.close();
        self.notice = Notice::Info("Copy requested");
        Ok(())
    }

    fn copy_feedback(&mut self) -> Result<()> {
        let message = self.feedback_for_copy()?;
        self.clipboard.copy(io::stdout(), &message)?;
        self.close();
        self.notice = Notice::Info("Copy requested · paste in agent chat");
        Ok(())
    }

    pub(super) fn inspect(&mut self, block: usize) {
        self.mode = Mode::Inspect {
            block,
            source: false,
        };
        self.scroll = 0;
        self.expanded = None;
    }

    /// Wrapped rows of the comment or search box, and the caret's row.
    pub(super) fn prompt_rows(&self) -> (Vec<Range<usize>>, usize) {
        let width = self.page.width - PROMPT.width();
        wrap_input(&self.input.text, self.input.cursor, width)
    }

    /// Keep one row in common between pages, unless that would halve the step
    /// in a tiny panel.
    pub(super) fn panel_page(&self) -> usize {
        match self.panel_rows {
            rows @ 0..4 => rows.max(1),
            rows => rows - 1,
        }
    }

    /// A panel's own keys come first, then the keys that every panel shares.
    pub(super) fn panel_key(&mut self, k: Key) -> Result<()> {
        if !self.own_key(k)? {
            self.shared_key(k);
        }
        Ok(())
    }

    /// Close, open Help or scroll. These work the same in every panel.
    fn shared_key(&mut self, k: Key) {
        match k {
            // Like Esc, go back one level. A menu returns to its discussion.
            Key::Char('q') => return self.cancel(),
            Key::Char(c) if self.mode.opener() == Some(c) => return self.cancel(),
            Key::Char('?') => return self.open_help(),
            _ => {}
        }
        let discussion = self.mode.discussion() && self.comments.showing();
        let page = if discussion {
            self.height.saturating_sub(2).max(1)
        } else {
            self.panel_page()
        };
        let Some(scroll) = Scroll::from_key(k, page) else {
            return;
        };
        match self.mode {
            _ if discussion => match scroll {
                Scroll::By(delta) => self.scroll_discussion(delta),
                Scroll::Start | Scroll::End => {
                    self.discussion_edge(matches!(scroll, Scroll::End));
                }
            },
            Mode::Contents => {
                let last = self.page.headings.len() - 1;
                self.outline.selected = self
                    .outline
                    .selected
                    .saturating_add_signed(scroll.delta())
                    .min(last);
            }
            Mode::Actions { note, selected } => {
                let last = self.actions(note).len().saturating_sub(1);
                self.mode = Mode::Actions {
                    note,
                    selected: selected.saturating_add_signed(scroll.delta()).min(last),
                };
            }
            _ => self.scroll_panel(scroll.delta()),
        }
    }

    /// Help covers whatever is open, and closing it returns there.
    fn open_help(&mut self) {
        self.behind_help = (self.mode != Mode::Read).then_some((self.mode, self.scroll));
        self.back.get_or_insert(self.place);
        self.mode = Mode::Help;
        self.scroll = 0;
    }

    /// Keys that mean something only in the open panel. Returns whether it used this one.
    fn own_key(&mut self, k: Key) -> Result<bool> {
        match self.mode {
            Mode::Footnote(_) if k == Key::Enter => self.close(),
            Mode::Inspect { block, source } if k == Key::Enter => {
                self.mode = Mode::Inspect {
                    block,
                    source: !source,
                };
                self.expanded = None;
                self.scroll = 0;
            }
            Mode::Inspect {
                block,
                source: false,
            } if k == Key::Char('g')
                && matches!(
                    self.page.blocks[block].display,
                    super::block::Display::Image(_)
                ) =>
            {
                self.graphics.toggle();
            }
            Mode::Inspect { block, .. } if matches!(k, Key::Right | Key::Left) => {
                let mut figures = self
                    .page
                    .blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.expandable());
                let target = if k == Key::Right {
                    figures.find(|(i, _)| *i > block)
                } else {
                    figures.rfind(|(i, _)| *i < block)
                };
                if let Some((target, _)) = target {
                    self.inspect(target)
                }
            }
            Mode::Actions { note, selected } => {
                if let Some(action) = self.action_for(note, k) {
                    self.choose_action(action)?;
                } else if k == Key::Enter {
                    if let Some(&action) = self.actions(note).get(selected) {
                        self.choose_action(action)?;
                    }
                } else {
                    return Ok(false);
                }
            }
            Mode::Contents if k == Key::Enter => {
                self.go_to_heading(self.page.headings[self.outline.selected]);
            }
            Mode::Resolve(i) if k == Key::Enter && self.actions_available() => {
                self.decide(i, Decision::Resolve)?
            }
            Mode::Reattach { reply, question } if k == Key::Enter && self.actions_available() => {
                self.start_composing(reply, question);
            }
            Mode::Feedback { .. } if k == Key::Char('y') => self.copy_feedback()?,
            Mode::Links(block) if k == Key::Char('y') => self.copy_links(block)?,
            Mode::Note(_) if Action::Compare.is(k) && self.page.has_suggestions() => {
                self.toggle_projection()
            }
            Mode::Note(i) if k == Key::Enter => self.open_actions(Some(i)),
            Mode::Note(_) if k == Key::Char('u') && self.actions_available() => self.undo()?,
            Mode::Note(i) if let Some(action) = self.action_for(Some(i), k) => self.act(action)?,
            Mode::Note(_) if matches!(k, Key::Char('.' | ',') | Key::Left | Key::Right) => {
                self.note(matches!(k, Key::Char('.') | Key::Right))
            }
            // Single steps wrap around the headings.
            Mode::Contents if matches!(k, Key::Char('j' | 'k') | Key::Down | Key::Up) => {
                let down = matches!(k, Key::Char('j') | Key::Down);
                let count = self.page.headings.len();
                self.outline.selected =
                    (self.outline.selected + if down { 1 } else { count - 1 }) % count;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A comment that leaving now would lose.
    pub(super) fn unsaved(&self) -> bool {
        self.draft.is_some()
            || (matches!(self.mode, Mode::Compose { .. }) && !self.input.text.trim().is_empty())
    }

    /// A kept draft exists only in memory. Return to the page, where c resumes
    /// it, and let the next quit key confirm.
    fn quit(&mut self, warned: bool) -> bool {
        if warned || self.draft.is_none() {
            return true;
        }
        self.file_scroll = None;
        if self.mode != Mode::Read {
            self.close();
        }
        self.notice = Notice::UnsavedDraft;
        false
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Result<bool> {
        if self.held_key.repeats(key, Instant::now()) {
            return Ok(false);
        }
        let version = self.revision.snapshot().version.clone();
        let quit = self.press(key)?;
        if self.revision.snapshot().version != version {
            self.held_key.saved(key, Instant::now());
        }
        Ok(quit)
    }

    fn press(&mut self, key: KeyEvent) -> Result<bool> {
        // Some clients encode Shift+T as uppercase only. A held key must
        // neither toggle repeatedly nor dismiss the Undo offer.
        let toggle = key.code == Key::Char('T')
            || (key.code == Key::Char('t') && key.modifiers.contains(KeyModifiers::SHIFT));
        if toggle
            && (self.mode.discussion()
                || (matches!(self.mode, Mode::Read | Mode::Actions { .. })
                    && key.kind != KeyEventKind::Press))
        {
            return Ok(false);
        }
        // A held key must not decide the next suggestion after advancing.
        if key.kind != KeyEventKind::Press
            && matches!(
                (self.mode, key.code),
                (Mode::Resolve(_) | Mode::Actions { .. }, Key::Enter)
                    | (
                        Mode::Note(_) | Mode::Actions { note: Some(_), .. },
                        Key::Char('a' | 'x')
                    )
            )
        {
            return Ok(false);
        }
        if self.mode == Mode::Edit {
            self.edit_key(key)?;
            return Ok(false);
        }
        let warned = matches!(std::mem::take(&mut self.notice), Notice::UnsavedDraft);
        let k = if toggle { Key::Char('T') } else { key.code };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // A pane too small to show the warning can't ask about a draft either.
        if self.height == 0 {
            let quit =
                (ctrl && k == Key::Char('c')) || (k == Key::Char('q') && self.mode == Mode::Read);
            return Ok(quit && !self.unsaved());
        }
        if ctrl && k == Key::Char('c') {
            // A text box closes first, as it does with Esc.
            if matches!(self.mode, Mode::Compose { .. } | Mode::Find) {
                self.cancel();
                return Ok(false);
            }
            return Ok(self.quit(warned));
        }
        // Restore before dispatching 'u' to the on-disk undo. Any other
        // reading command dismisses the offer before it can move the target.
        if let Some((mode, input)) = self.canceled.take()
            && k == Key::Char('u')
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            self.input = input;
            self.mode = mode;
            if mode == Mode::Edit {
                self.align_edit();
            } else {
                self.back.get_or_insert(self.place);
                self.place.marked = true;
                self.scroll = 0;
            }
            return Ok(false);
        }
        if k == Key::Esc {
            self.cancel();
            return Ok(false);
        }
        if let Mode::Compose { reply, question } = self.mode {
            if ctrl && k == Key::Char('y') {
                self.copy_draft()?;
            } else if breaks_line(key) {
                self.input.insert("\n");
            } else if saves(key) {
                self.comment(reply, question)?;
            } else if matches!(k, Key::Up | Key::Down) {
                let (lines, row) = self.prompt_rows();
                self.vertical(&lines, row, k == Key::Down);
            } else {
                self.type_key(key);
            }
            return Ok(false);
        }
        if self.mode == Mode::Find {
            if k == Key::Enter {
                self.stay_here();
            } else {
                self.type_key(key);
                self.search();
            }
            return Ok(false);
        }
        if ctrl || key.modifiers.contains(KeyModifiers::ALT) {
            return Ok(false);
        }
        if self.file_scroll.is_some() {
            match k {
                Key::Char('i' | 'q') | Key::Backspace => self.cancel(),
                Key::Char('y') => self.copy_file_path(io::stdout())?,
                Key::Char('?') => {
                    self.file_scroll = None;
                    self.open_help();
                }
                _ => {
                    if let Some(scroll) = Scroll::from_key(k, 5) {
                        self.scroll_file(scroll.delta());
                    }
                }
            }
            return Ok(false);
        }
        if (self.mode == Mode::Read || self.mode.discussion()) && k == Key::Char('i') {
            self.file_scroll = Some(0);
            return Ok(false);
        }
        // These change the view around a discussion without leaving it.
        if self.mode.discussion()
            && let Some(action @ (Action::Comments | Action::Theme)) = Action::on_page(k)
        {
            self.act(action)?;
            return Ok(false);
        }
        if self.mode.discussion() && k == Key::Backspace && self.return_place.is_some() {
            self.close();
        }
        if self.mode.discussion() && matches!(k, Key::Char('o' | 'z')) {
            self.stay_here();
        }
        if self.mode != Mode::Read {
            self.panel_key(k)?;
            return Ok(false);
        }
        match k {
            Key::Char('q') => return Ok(self.quit(warned)),
            _ if toggle => {
                let visible = self.comments.top(&self.place)..self.pages.end;
                if self.place.marked
                    && visible.contains(&self.comments.position(self.page.row(self.place.point)))
                {
                    self.toggle_task(self.place.point.block)?;
                }
            }
            Key::Char('O') if key.kind == KeyEventKind::Press => {
                self.outline.pinned = !self.outline.pinned;
                self.notice = Notice::Info(if self.outline.pinned {
                    "Outline pinned in wide panes"
                } else {
                    "Outline hidden"
                });
            }
            Key::Char('[' | ']') => self.move_section(k == Key::Char(']')),
            Key::Char(n @ '1'..='9') => self.go_to_section(n as usize - '1' as usize),
            Key::Backspace => self.return_to_passage(),
            _ if let Some(action) = Action::on_page(k) => self.act_on_page(action)?,
            Key::Char('j') | Key::Right => self.step_block(true),
            Key::Char('k') | Key::Left => self.step_block(false),
            Key::Up | Key::Down if self.focus => self.step_line(k == Key::Down),
            Key::Up => self.scroll_rows(-1),
            Key::Down => self.scroll_rows(1),
            Key::PageDown | Key::Char(' ') => self.turn_page(true),
            Key::PageUp | Key::Char('b') => self.turn_page(false),
            Key::Home | Key::Char('g') => self.jump(Point::default()),
            Key::End | Key::Char('G') => self.end_of_page(),
            Key::Char('f') => self.toggle_focus(),
            Key::Char('?') => self.open_help(),
            Key::Char('o') if !self.page.headings.is_empty() => {
                self.outline.selected = self
                    .page
                    .headings
                    .partition_point(|&i| i <= self.place.point.block)
                    .saturating_sub(1);
                self.back = Some(self.place);
                self.mode = Mode::Contents;
            }
            Key::Char('o') => self.notice = Notice::Info("No headings"),
            Key::Char('/') => {
                self.back = Some(self.place);
                self.input = Input::default();
                self.search = Search::default();
                self.mode = Mode::Find;
            }
            Key::Char('d') => {
                self.pages.plain_counts = !self.pages.plain_counts;
                self.notice = Notice::Info(if !self.pages.plain_counts {
                    "Count bars on"
                } else {
                    "Count bars off"
                });
            }
            Key::Char('n') if self.search.query.is_empty() => {
                if let Some(note) = self.first_footnote() {
                    self.toggle_footnote(note);
                }
            }
            Key::Char('n' | 'N') => self.find(k == Key::Char('n'), false),
            Key::Char(',') => self.note(false),
            Key::Enter => self.open_actions(None),
            Key::Char('s') => {
                self.back = Some(self.place);
                self.mode = Mode::Feedback {
                    follow_response: true,
                };
            }
            Key::Char('R') => self.reload()?,
            Key::Char('u') => self.undo()?,
            _ => {}
        }
        Ok(false)
    }
}

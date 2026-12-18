//! Find and replace over a text: the panel, the query and its matches. Edit finds in the
//! source; Review finds in the drawn text, without replace.
use crate::{
    Direction,
    change::Change,
    icons::Icon,
    shortcuts::{FIND, FIND_NEXT, FIND_PREVIOUS, REPLACE, label},
    theme::{CONTROL, CONTROL_SM, FIELD_WIDTH, Palette, Tone, margin, space, stroke, text, weight},
    ui::{self, Button},
    words::is_whole,
};
use egui::{
    Context, Id, Key, Modifiers, Response, TextEdit, Ui,
    text::{CCursor, CCursorRange},
    vec2,
};
use regex::{Regex, RegexBuilder};
use std::ops::Range;

/// What the panel asks of the editor.
pub(crate) enum Action {
    Step(Direction),
    Replace,
    ReplaceAll,
    Close,
}

/// How the query matches.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Options {
    regex: bool,
    case: bool,
    word: bool,
}

/// Find, by default without replace.
#[derive(Default)]
pub(crate) struct Find {
    id: crate::widget_id::WidgetId,
    /// Whether the panel has the replace row and Cmd+Option+F opens it there.
    replace: bool,
    open: bool,
    query: String,
    replacement: String,
    options: Options,
    /// The field to focus on the next frame.
    focus: Option<Id>,
    /// Whether a field of the panel had the keyboard focus on the last frame.
    had_focus: bool,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    /// The query and options the pattern was built from, and the text revision searched.
    searched: Option<(String, Options)>,
    pattern: Option<Regex>,
    revision: Option<u64>,
    error: Option<regex::Error>,
}

/// At most this many matches are kept, so a query that matches everywhere stays cheap.
const MAX_MATCHES: usize = 100_000;

/// The matches in a stretch of whole lines that starts at `offset` in the text.
fn find_all<'a>(
    pattern: &'a Regex,
    text: &'a str,
    offset: usize,
    word: bool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    pattern
        .find_iter(text)
        .filter(move |m| !m.is_empty() && (!word || is_whole(text, m.range())))
        .map(move |m| m.start() + offset..m.end() + offset)
}

impl Find {
    fn fields_focused(&self, ctx: &Context) -> bool {
        ctx.memory(|m| {
            m.focused()
                .is_some_and(|f| f == self.id.0.with("query") || f == self.id.0.with("replacement"))
        })
    }

    /// Find and replace.
    pub(crate) fn with_replace() -> Self {
        Self {
            replace: true,
            ..Self::default()
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Take find's keys before anything else sees them. Cmd+F opens the panel, seeded
    /// with a single-line selection, or closes it from one of its fields; with replace,
    /// Cmd+Option+F opens it at the replace field. While it is open, Cmd+G and
    /// Shift+Cmd+G step.
    pub(crate) fn shortcuts(
        &mut self,
        ctx: &Context,
        seed: impl FnOnce() -> String,
    ) -> Option<Action> {
        // The longer chords first, since the shorter ones also match them.
        let (replace, find, previous, next) = ctx.input_mut(|i| {
            (
                self.replace && i.consume_shortcut(&REPLACE),
                i.consume_shortcut(&FIND),
                i.consume_shortcut(&FIND_PREVIOUS),
                i.consume_shortcut(&FIND_NEXT),
            )
        });
        if find && self.open && self.fields_focused(ctx) {
            return Some(Action::Close);
        }
        if find || replace {
            self.open = true;
            self.focus = Some(if replace {
                self.id.0.with("replacement")
            } else {
                self.id.0.with("query")
            });
            let seed = seed();
            if !seed.is_empty() && !seed.contains('\n') {
                self.query = seed;
            }
        }
        let direction = if previous {
            Direction::Back
        } else {
            Direction::Forward
        };
        (self.open && (next || previous)).then_some(Action::Step(direction))
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.current = None;
    }

    /// Bring the matches up to date with the query and the text.
    pub(crate) fn refresh(&mut self, text: &str, revision: u64) {
        let searched = (self.query.clone(), self.options);
        let same_query = self.searched.as_ref() == Some(&searched);
        if same_query && self.revision == Some(revision) {
            return;
        }
        if !same_query {
            self.error = None;
            self.pattern = None;
            if !self.query.is_empty() {
                let pattern = if self.options.regex {
                    self.query.clone()
                } else {
                    regex::escape(&self.query)
                };
                match RegexBuilder::new(&pattern)
                    .case_insensitive(!self.options.case)
                    .multi_line(true)
                    .build()
                {
                    Ok(re) => self.pattern = Some(re),
                    Err(e) => self.error = Some(e),
                }
            }
            self.searched = Some(searched);
            self.current = None;
        }
        self.revision = Some(revision);
        self.matches = self
            .pattern
            .as_ref()
            .map(|re| {
                find_all(re, text, 0, self.options.word)
                    .take(MAX_MATCHES)
                    .collect()
            })
            .unwrap_or_default();
        if self.current.is_some_and(|c| c >= self.matches.len()) {
            self.current = None;
        }
    }

    /// Search the whole text again, whatever was searched before.
    pub(crate) fn search(&mut self, text: &str, revision: u64) {
        self.revision = None;
        self.refresh(text, revision);
    }

    /// Patch single-line literal matches after an edit. A regex can cross lines
    /// or depend on document boundaries, so it needs the same text as Replace all.
    pub(crate) fn edited(&mut self, text: &str, change: &Change, revision: u64) {
        if !self.open || self.revision.map(|r| r + 1) != Some(revision) {
            return;
        }
        self.current = None;
        if self.options.regex || self.query.contains('\n') || self.matches.len() == MAX_MATCHES {
            self.refresh(text, revision);
            return;
        }
        self.revision = Some(revision);
        let Some(pattern) = &self.pattern else {
            return;
        };
        let (inserted, removed) = (change.inserted.len(), change.removed.len());
        let start = text[..change.at].rfind('\n').map_or(0, |i| i + 1);
        let inserted_end = change.at + inserted;
        let end = text[inserted_end..]
            .find('\n')
            .map_or(text.len(), |i| inserted_end + i);
        // Where the touched lines ended before the edit; the matches after it move by the
        // difference. `end` is past the insertion, and those matches past the removal.
        let old_end = end + removed - inserted;
        let keep_before = self.matches.partition_point(|m| m.end <= start);
        let keep_after = self.matches.partition_point(|m| m.start < old_end);
        let fresh: Vec<_> =
            find_all(pattern, &text[start..end], start, self.options.word).collect();
        let shifted = keep_before + fresh.len();
        self.matches.splice(keep_before..keep_after, fresh);
        if inserted != removed {
            for m in &mut self.matches[shifted..] {
                *m = m.start + inserted - removed..m.end + inserted - removed;
            }
        }
        self.matches.truncate(MAX_MATCHES);
    }

    /// The matches over `span` of the text, as char ranges within it, and whether each is
    /// the current one; none while the panel is closed.
    pub(crate) fn in_span<'a>(
        &'a self,
        text: &'a str,
        span: Range<usize>,
    ) -> impl Iterator<Item = (usize, usize, bool)> + 'a {
        let (start, end) = (span.start, span.end);
        let ch = move |b: usize| text[start..b.clamp(start, end)].chars().count();
        let first = self.matches.partition_point(|m| m.end <= start);
        let matches = if self.open {
            &self.matches[first..]
        } else {
            &[]
        };
        matches
            .iter()
            .take_while(move |m| m.start < end)
            .enumerate()
            .map(move |(i, m)| (ch(m.start), ch(m.end), self.current == Some(first + i)))
    }

    /// Move to the next or previous match from a caret; returns its range.
    pub(crate) fn step(&mut self, caret: usize, direction: Direction) -> Option<Range<usize>> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        let next = match self.current {
            Some(c) if direction == Direction::Forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => {
                let i = self.matches.partition_point(|m| m.start < caret);
                if direction == Direction::Forward {
                    i % n
                } else {
                    (i + n - 1) % n
                }
            }
        };
        self.current = Some(next);
        Some(self.matches[next].clone())
    }

    /// The change that replaces the current match.
    pub(crate) fn replace_current(&self, text: &str) -> Option<Change> {
        let range = self.matches.get(self.current?)?.clone();
        let found = &text[range.clone()];
        let inserted = match &self.pattern {
            Some(re) if self.options.regex => {
                let caps = re.captures_at(text, range.start)?;
                if caps.get(0)?.range() != range {
                    return None;
                }
                let mut expanded = String::new();
                caps.expand(&self.replacement, &mut expanded);
                expanded
            }
            _ => self.replacement.clone(),
        };
        Some(Change {
            at: range.start,
            removed: found.to_owned(),
            inserted,
        })
    }

    /// The change that replaces every match.
    pub(crate) fn replace_all(&self, text: &str) -> Option<Change> {
        let re = self.pattern.as_ref()?;
        let mut replaced = String::with_capacity(text.len());
        let mut last = 0;
        for caps in re.captures_iter(text) {
            let Some(found) = caps.get(0) else {
                continue;
            };
            if found.is_empty() || (self.options.word && !is_whole(text, found.range())) {
                continue;
            }
            replaced.push_str(&text[last..found.start()]);
            if self.options.regex {
                caps.expand(&self.replacement, &mut replaced);
            } else {
                replaced.push_str(&self.replacement);
            }
            last = found.end();
        }
        replaced.push_str(&text[last..]);
        Change::diff(text, &replaced)
    }

    /// How many matches there are and which is current, once there is a valid query.
    fn count(&self) -> Option<String> {
        if self.query.is_empty() || self.error.is_some() {
            return None;
        }
        Some(match (self.matches.len(), self.current) {
            (0, _) => "No matches".to_owned(),
            (n, Some(c)) => format!("{} of {n}", c + 1),
            (1, None) => "1 match".to_owned(),
            (n, None) => format!("{n} matches"),
        })
    }

    /// Reserve space for both ways a result can read, before and after stepping.
    fn count_width(ui: &Ui, n: usize) -> f32 {
        [
            format!("{n} matches"),
            format!("{n} of {n}"),
            "No matches".to_owned(),
        ]
        .iter()
        .map(|s| {
            ui::Text::of(s, text::SM, weight::MEDIUM, egui::Color32::PLACEHOLDER)
                .galley(ui)
                .size()
                .x
        })
        .fold(0.0, f32::max)
    }

    /// Reserve the widest count even when the query is empty or invalid so the
    /// fields stay still. Four full-size buttons follow the navigation well.
    fn field_width(&self, ui: &Ui, p: &Palette) -> f32 {
        let label = if self.replace { "Replace" } else { "Find" };
        let label = ui::Text::body(label, p.text_secondary).galley(ui).size().x;
        let well = Self::count_width(ui, MAX_MATCHES)
            + 2.0 * CONTROL_SM
            + space::S3
            + space::S2
            + stroke::HAIRLINE
            + 5.0 * space::S1;
        let controls = well + 4.0 * (CONTROL + space::S2);
        (ui.available_width() - label - 2.0 * space::S3 - controls).clamp(CONTROL, FIELD_WIDTH)
    }

    fn controls(&mut self, ui: &mut Ui, p: &Palette) -> Option<Action> {
        let mut action = None;
        ui::well(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.set_height(CONTROL);
                if let Some(count) = self.count() {
                    ui.add_space(space::S3);
                    let size = vec2(Self::count_width(ui, self.matches.len()), CONTROL);
                    ui.allocate_ui_with_layout(
                        size,
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui::Text::of(&count, text::SM, weight::MEDIUM, p.text)
                                .role(egui::Role::Status)
                                .show(ui);
                        },
                    );
                    ui.add_space(space::S2);
                    ui::rule(ui, space::S6, p.border_muted);
                }
                for (icon, name, key, direction) in [
                    (
                        Icon::ChevronUp,
                        "Previous match",
                        FIND_PREVIOUS,
                        Direction::Back,
                    ),
                    (
                        Icon::ChevronDown,
                        "Next match",
                        FIND_NEXT,
                        Direction::Forward,
                    ),
                ] {
                    let button = Button::icon_only(icon, name)
                        .small()
                        .enabled(!self.matches.is_empty());
                    if ui::key_tooltip(ui.add(button), name, &label(&key)).clicked() {
                        action = Some(Action::Step(direction));
                    }
                }
            });
        });
        for (option, icon, name) in [
            (&mut self.options.case, Icon::CaseSensitive, "Match case"),
            (&mut self.options.word, Icon::WholeWord, "Whole word"),
            (&mut self.options.regex, Icon::Regex, "Regular expression"),
        ] {
            let button = Button::icon_only(icon, name).pressed(*option);
            if ui::tooltip(ui.add(button), name).clicked() {
                *option = !*option;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ui.add(Button::icon_only(Icon::X, "Close find"));
            if ui::key_tooltip(close, "Close find", "Esc").clicked() {
                action = Some(Action::Close);
            }
        });
        action
    }

    /// The panel, a strip across the workspace under the header that continues its
    /// chrome, with the replace row when it replaces.
    pub(crate) fn panel(&mut self, ui: &mut Ui, p: &Palette) -> Option<Action> {
        let mut action = None;
        // egui drops focus on Escape before any widget runs, so ask the last frame.
        if self.had_focus && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(Action::Close);
        }
        let id = if self.replace {
            "find-replace-panel"
        } else {
            "find-panel"
        };
        egui::Panel::top(id)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_subtle)
                    .inner_margin(margin(space::S5, space::S3)),
            )
            .resizable(false)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
                let width = self.field_width(ui, p);
                egui::Grid::new(self.id.0.with("grid"))
                    .num_columns(3)
                    .spacing(vec2(space::S3, space::S2))
                    .show(ui, |ui| {
                        let find = field(
                            ui,
                            width,
                            "Find",
                            TextEdit::singleline(&mut self.query).id(self.id.0.with("query")),
                            self.error.is_some(),
                        );
                        if entered(ui, &find, &self.query, &mut self.focus) {
                            let direction = if ui.input(|i| i.modifiers.shift) {
                                Direction::Back
                            } else {
                                Direction::Forward
                            };
                            action = Some(Action::Step(direction));
                        }
                        if let Some(chosen) = ui.horizontal(|ui| self.controls(ui, p)).inner {
                            action = Some(chosen);
                        }
                        ui.end_row();
                        if !self.replace {
                            return;
                        }
                        let replace = field(
                            ui,
                            width,
                            "Replace",
                            TextEdit::singleline(&mut self.replacement)
                                .id(self.id.0.with("replacement")),
                            false,
                        );
                        if entered(ui, &replace, &self.replacement, &mut self.focus) {
                            action = Some(Action::Replace);
                        }
                        ui.horizontal(|ui| {
                            let enabled = !self.matches.is_empty();
                            if ui.add(Button::new("Replace").enabled(enabled)).clicked() {
                                action = Some(Action::Replace);
                            }
                            if ui
                                .add(Button::new("Replace all").enabled(enabled))
                                .clicked()
                            {
                                action = Some(Action::ReplaceAll);
                            }
                        });
                        ui.end_row();
                    });
                if let Some(error) = &self.error {
                    pattern_error(ui, p, error);
                }
            });
        self.had_focus = self.fields_focused(ui.ctx());
        action
    }
}

/// Show the cause without requiring a pointer. The full regex diagnostic,
/// including its caret, remains available on hover and to assistive technology.
fn pattern_error(ui: &mut Ui, p: &Palette, error: &regex::Error) {
    let detail = error.to_string();
    let reason = detail
        .lines()
        .last()
        .and_then(|s| s.strip_prefix("error: "));
    let message = match reason {
        Some(reason) => {
            format!("Invalid pattern ({reason}). Fix it or turn off Regular expression.")
        }
        None => "Try a shorter search or simplify the expression.".to_owned(),
    };
    let alert = ui::Text::body(&message, p.tone(Tone::Danger).ink)
        .role(egui::Role::Alert)
        .wrap(ui.available_width())
        .show(ui);
    ui.ctx()
        .accesskit_node_builder(alert.id, |node| node.set_description(&detail));
    alert.on_hover_ui(|ui| ui::paragraph(ui, &detail, p.text));
}

/// A labelled single-line field of the panel.
fn field(ui: &mut Ui, width: f32, name: &str, edit: TextEdit<'_>, invalid: bool) -> Response {
    let p = Palette::current(ui.ctx());
    let label = ui::Text::of(name, text::MD, weight::REGULAR, p.text_secondary).show(ui);
    ui::text_field(ui, edit, width, invalid).labelled_by(label.id)
}

/// Take focus with the text selected when `focus` asks for this field; whether Enter
/// was pressed in it, which keeps focus for the next press.
fn entered(ui: &Ui, field: &Response, text: &str, focus: &mut Option<Id>) -> bool {
    if *focus == Some(field.id) {
        *focus = None;
        field.request_focus();
        select_all(ui, field.id, text);
    }
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if entered {
        field.request_focus();
    }
    entered
}

/// Select a field's whole text, so typing replaces the last query.
fn select_all(ui: &Ui, id: Id, text: &str) {
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::tests::{change, edits, text, text_of};
    use proptest::prelude::*;

    #[test]
    fn editing_a_line_keeps_multiline_matches_and_document_anchors_accurate() {
        // A line-only search misses the first match and invents the second,
        // which leaves the replacement buttons out of sync with the document.
        for (query, matches) in [(r"one\stwo", 1), (r"\Atwo", 0)] {
            let mut find = Find {
                open: true,
                query: query.to_owned(),
                options: Options {
                    regex: true,
                    ..Default::default()
                },
                ..Find::with_replace()
            };
            let (before, after) = ("one\ntw", "one\ntwo");
            find.refresh(before, 0);
            find.edited(after, &Change::diff(before, after).unwrap(), 1);
            assert_eq!(find.matches.len(), matches, "{query}");
            assert_eq!(find.replace_all(after).is_some(), matches > 0);
        }
    }

    #[test]
    fn replace_current_preserves_regex_context() {
        for (query, replacement, text, expected) in [
            (r"\Bin", "out", "twin", "twout"),
            (r"\B(i)(n)", "$2$1", "twin", "twni"),
            (r"^in|\Bin", "out", "twin", "twout"),
        ] {
            let mut find = Find::with_replace();
            find.query = query.to_owned();
            find.replacement = replacement.to_owned();
            find.options.regex = true;
            find.refresh(text, 0);
            assert_eq!(find.matches.len(), 1);
            find.current = Some(0);
            let change = find.replace_current(text).expect("current match");
            let mut result = text.to_owned();
            result.replace_range(
                change.at..change.at + change.removed.len(),
                &change.inserted,
            );
            assert_eq!(result, expected, "{query}");
        }
    }

    /// A query's pieces: no line break, cases that fold, chars of several bytes.
    const QUERY: &[&str] = &["a", "A", "b", " ", "é", "É", "😀", "\r"];

    proptest! {
        // Each case builds a pattern per edit.
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Patching the matches after an edit finds what a search of the whole text finds,
        /// for a query that cannot match across lines.
        #[test]
        fn patched_matches_are_those_a_full_search_finds(
            start in text(24),
            query in text_of(QUERY, 2).prop_filter("a query", |q| !q.is_empty()),
            (case, word) in any::<(bool, bool)>(),
            edits in edits(8),
        ) {
            let searched = |text: &str, revision| {
                let mut find = Find {
                    open: true,
                    query: query.clone(),
                    options: Options { regex: false, case, word },
                    ..Find::default()
                };
                find.refresh(text, revision);
                find
            };
            let mut find = searched(&start, 0);
            let mut now = start;
            for (revision, edit) in (1..).zip(&edits) {
                let edit = change(&now, edit);
                now = edit.apply(&now).unwrap();
                find.edited(&now, &edit, revision);
                prop_assert_eq!(&find.matches, &searched(&now, revision).matches);
            }
        }
    }
}

//! Feedback on what the reviewer points at: comments and quick labels on a selection or
//! the current block, the floating selection menu and the context menu.
mod menu;
mod place;

use super::{
    DocumentSession, Effect, Review, action::Action, coordinates::Coordinates, draft::Target,
    selection,
};
use crate::bindings::{COMMENT, CONTEXT_MENU, LABEL};
use crate::icons::Icon;
use egui::{Id, Pos2, Rect, Ui};
use readback_core::{CommentOn, CommentTarget, Markup, ReviewSourceEdit, SourceRange};
use selection::Selection;

/// A quick label: its name and the instruction saved with it, in number-key order.
pub(super) struct QuickLabel {
    pub text: &'static str,
    pub instruction: &'static str,
    pub icon: Icon,
}

pub(super) const QUICK_LABELS: [QuickLabel; 4] = [
    QuickLabel {
        text: "Needs evidence",
        instruction: "Add a source or a measurement that supports this claim.",
        icon: Icon::BookOpenCheck,
    },
    QuickLabel {
        text: "Too abstract",
        instruction: "Add a concrete example or specific detail.",
        icon: Icon::Blocks,
    },
    QuickLabel {
        text: "Explain why",
        instruction: "Explain the reasoning behind this choice.",
        icon: Icon::CircleQuestionMark,
    },
    QuickLabel {
        text: "Shorten",
        instruction: "Make this text more concise without losing its meaning.",
        icon: Icon::Scissors,
    },
];

const NO_TARGET: &str = "Select a passage to comment or label.";

/// What c or l acts on: a passage, or the thread it replies to, and where it is drawn
/// (document space) for the label menu.
#[derive(Clone, Copy, Debug)]
pub(super) struct Aim {
    to: Target,
    anchor: Rect,
}

/// What the last frame found about the selection the menu shows for.
#[derive(Clone, Copy)]
struct Checked {
    selection: Selection,
    /// The selection has more than whitespace.
    text: bool,
    /// The suggestion holding the selection: its item.
    suggestion: Option<usize>,
}

/// The feedback popup that is open; only one ever is.
#[derive(Clone, Copy, Debug)]
enum Popup {
    /// The selection menu beside the selection.
    Selection,
    /// The selection menu's quick labels, opened with l, L or Cmd+Option+L for what they
    /// aim at, until one is chosen or they close.
    Labels(Aim),
    /// The context menu, at a screen position.
    Context(Pos2, Option<super::task::Target>),
}

/// The selection menu's, context menu's and feedback keys' own state.
#[derive(Default)]
pub(super) struct FeedbackState {
    popup: Option<Popup>,
    /// The selection whose menu Escape dismissed.
    dismissed: Option<Selection>,
    checked: Option<Checked>,
    /// Where the popup was drawn on the last frame, in screen space: the menu and its
    /// return tab, or the context menu.
    drawn: Vec<Rect>,
    /// The width of the menu's labels and Comment row, which Accept and Reject share.
    row_width: f32,
    /// The popup's actions on the last frame, in focus order.
    actions: Vec<Id>,
    /// Give the popup's first action focus when it is next drawn.
    focus_first: bool,
}

impl FeedbackState {
    pub(super) fn is_open(&self) -> bool {
        self.popup.is_some()
    }

    /// Forget popups and dismissals when the source they point into changes.
    pub(super) fn reset(&mut self) {
        self.popup = None;
        self.dismissed = None;
        self.checked = None;
    }

    /// Close the open popup, as Escape does; whether one was open. The selection stays,
    /// without its menu unless the context menu closed.
    pub(super) fn close(&mut self, selection: Option<Selection>) -> bool {
        let Some(popup) = self.popup.take() else {
            return false;
        };
        if !matches!(popup, Popup::Context(..)) {
            self.dismissed = selection;
        }
        true
    }

    /// The quick labels' aim, while they are open.
    fn labels(&self) -> Option<Aim> {
        match self.popup {
            Some(Popup::Labels(aim)) => Some(aim),
            _ => None,
        }
    }
}

impl Review {
    /// c, l, Cmd+Option+L and the context-menu keys, when nothing has focus.
    pub(super) fn feedback_keys(&mut self, ui: &Ui) -> Option<Action> {
        // While labels are open, their number keys and Escape are the only feedback keys.
        if self.feedback.labels().is_some() {
            return None;
        }
        let (comment, label, context) = ui.input_mut(|i| {
            (
                i.consume_shortcut(&COMMENT),
                // The chord first: the bare key would match it too.
                LABEL.iter().rev().any(|s| i.consume_shortcut(s)),
                CONTEXT_MENU.iter().any(|s| i.consume_shortcut(s)),
            )
        });
        if label {
            return Some(Action::Labels);
        } else if comment {
            return Some(Action::Comment);
        } else if context {
            self.feedback_surface().open_context_from_keyboard();
        }
        None
    }

    /// Where new feedback on the selection or the current block goes, as core places
    /// it. None, with a notice, when there is nothing to aim at or core refuses.
    fn aim_target(&mut self, effects: &mut Vec<Effect>) -> Option<Aim> {
        let Some((on, anchor)) = self.aim() else {
            effects.push(Effect::Notice(NO_TARGET.into()));
            return None;
        };
        let to = match self.session.parsed.comment_target(&self.session.source, on) {
            Ok(CommentTarget::Passage(range)) => Target::Passage(range),
            Ok(CommentTarget::Reply(item)) => Target::Reply(item),
            Err(e) => {
                effects.push(Effect::Notice(e.to_string()));
                return None;
            }
        };
        Some(Aim { to, anchor })
    }

    /// A draft on what the open labels aim at, or else the selection or current block.
    pub(super) fn comment(&mut self, effects: &mut Vec<Effect>) {
        if let Some(aim) = self.feedback.labels().or_else(|| self.aim_target(effects)) {
            self.open_draft(aim.to, String::new());
        }
    }

    /// The quick labels for the selection or the current block, brought into view.
    pub(super) fn open_labels(&mut self, ctx: &egui::Context, effects: &mut Vec<Effect>) {
        if let Some(aim) = self.aim_target(effects) {
            self.jump(ctx, self.centered_y(aim.anchor));
            self.feedback.popup = Some(Popup::Labels(aim));
            self.feedback.focus_first = true;
        }
    }

    /// Save a quick label where the open labels aim, or else on the selection or the
    /// current block. Returns the edit that saved it.
    pub(super) fn choose_label(
        &mut self,
        ctx: &egui::Context,
        n: usize,
        effects: &mut Vec<Effect>,
        save: Option<&mut super::FeedbackSave<'_>>,
    ) -> Option<ReviewSourceEdit> {
        let label = &QUICK_LABELS[n];
        let content = format!("{}: {}", label.text, label.instruction);
        let aim = self
            .feedback
            .labels()
            .or_else(|| self.aim_target(effects))?;
        // If the file write fails, leave the label in an editable composer.
        self.open_draft(aim.to, content);
        self.save_draft(
            ctx,
            effects,
            save,
            "Label saved to file. Use Send feedback to share.",
        )
    }

    /// What new feedback is on, and where that is drawn (document space): the selection
    /// when there is one, otherwise the current block. None when a selection is only
    /// whitespace or maps to no source.
    fn aim(&self) -> Option<(CommentOn, Rect)> {
        let layout = self.session.layout()?;
        match self.session.text_selection.selection() {
            Some(sel) => {
                if selection::selected_text(layout, sel).trim().is_empty() {
                    return None;
                }
                let range = self.session.map_selection(sel)?;
                Some((CommentOn::Selection(range), selection::bounds(layout, sel)))
            }
            None => self
                .session
                .current
                .map(|b| (CommentOn::Block(b), layout.blocks[b])),
        }
    }

    /// The passage feedback is being written for: the label menu's or the open draft's.
    pub(super) fn composer_range(&self) -> Option<SourceRange> {
        let to = match self.feedback.labels() {
            Some(aim) => aim.to,
            None => self.session.draft.as_ref()?.target,
        };
        match to {
            Target::Passage(range) => Some(range),
            _ => None,
        }
    }
}

/// The popups over the document, with what they read and change.
pub(super) struct Feedback<'a> {
    pub session: &'a mut DocumentSession,
    pub feedback: &'a mut FeedbackState,
    pub origin: Coordinates,
    pub viewport: Rect,
    /// Keyboard focus at the end of the last frame.
    pub focus_last_frame: Option<Id>,
}
impl Feedback<'_> {
    /// What the menu shows for the selection, cached while it stays the same.
    fn check(&mut self, sel: Selection) -> Checked {
        if let Some(c) = self.feedback.checked
            && c.selection == sel
        {
            return c;
        }
        let text = self
            .session
            .layout()
            .is_some_and(|layout| !selection::selected_text(layout, sel).trim().is_empty());
        let suggestion = self
            .session
            .map_selection(sel)
            .and_then(|range| self.session.parsed.item_holding(range))
            .filter(|&i| {
                matches!(
                    self.session.parsed.items[i].markup,
                    Markup::Suggestion { .. }
                )
            });
        let checked = Checked {
            selection: sel,
            text,
            suggestion,
        };
        self.feedback.checked = Some(checked);
        checked
    }
}

//! What the reader can do from a key or a menu, and the one key each action has.
use super::Decision;
use crossterm::event::KeyCode as Key;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Edit,
    ToggleTask { checked: bool },
    Expand,
    Links,
    Comment,
    Question(Option<usize>),
    Discussion(usize),
    Reply(usize),
    Decide(Decision),
    Markdown(usize),
    NextNote,
    Compare,
    Comments,
    Theme,
    Quiet,
}

impl Action {
    /// What the letter keys do on the page. Checking a task is separate, because it needs a
    /// fresh press.
    const PAGE: [Self; 10] = [
        Self::Edit,
        Self::Expand,
        Self::Links,
        Self::Comment,
        Self::Question(None),
        Self::NextNote,
        Self::Compare,
        Self::Comments,
        Self::Theme,
        Self::Quiet,
    ];

    /// The action's one key. The page, menus, open discussions, footers and Help all use it.
    pub(super) const fn key(self) -> Option<char> {
        Some(match self {
            Self::Edit => 'e',
            Self::ToggleTask { .. } => 'T',
            Self::Expand | Self::Markdown(_) => 'v',
            Self::Links => 'l',
            Self::Comment | Self::Reply(_) => 'c',
            Self::Question(_) => 'Q',
            Self::Decide(Decision::Accept) => 'a',
            Self::Decide(Decision::Reject) => 'x',
            Self::Decide(Decision::Resolve) => 'r',
            Self::NextNote => '.',
            Self::Compare => 'p',
            Self::Comments => 'm',
            Self::Theme => 't',
            Self::Quiet => 'z',
            // Enter opens a discussion from its passage's menu.
            Self::Discussion(_) => return None,
        })
    }

    pub(super) fn on_page(k: Key) -> Option<Self> {
        Self::PAGE.into_iter().find(|action| action.is(k))
    }

    pub(super) fn is(self, k: Key) -> bool {
        self.key().map(Key::Char) == Some(k)
    }
}

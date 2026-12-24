//! Choose once, before any operation that could create a reader.
use crate::config::{Additional, Split};
use crate::terminal::Backend;

pub(crate) enum Shown {
    Reused(String),
    Pane(String),
    Tab(String),
}

const AGENT_COLUMNS: u32 = 80;
const READER_COLUMNS: u32 = 70;
const MIN_ROWS: u32 = 20;

#[derive(Clone, Copy, serde::Deserialize)]
pub(crate) struct Size {
    pub columns: u32,
    pub rows: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Layout<'a, T> {
    Pane { anchor: T, side: &'a str, ratio: u8 },
    Tab,
}

impl<'a, T: Copy> Layout<'a, T> {
    /// Measure the actual split target. A detached agent's own TTY may
    /// belong to a different window, or it may have no TTY at all.
    pub(crate) fn choose(
        backend: Backend,
        prefs: &'a Split,
        agent: T,
        reader: Option<T>,
        measure: impl FnOnce(T) -> Option<Size>,
    ) -> Self {
        let (anchor, side, ratio, keep) = match reader {
            Some(_) if prefs.additional == Additional::Tab => return Self::Tab,
            Some(id) => (id, "below", 50, READER_COLUMNS),
            None => {
                let ratio = if backend == Backend::Zellij {
                    50
                } else {
                    prefs.ratio
                };
                (agent, prefs.split.as_str(), ratio, AGENT_COLUMNS)
            }
        };
        let Some(Size { columns, rows }) = measure(anchor) else {
            return Self::Tab;
        };
        // Allow one cell for the divider and round both shares down.
        let fits = |total: u32, old: u32, new: u32| {
            let space = total.saturating_sub(1);
            let percent = u32::from(ratio);
            space.saturating_mul(100 - percent) / 100 >= old
                && space.saturating_mul(percent) / 100 >= new
        };
        let enough = match side {
            "left" | "right" => rows >= MIN_ROWS && fits(columns, keep, READER_COLUMNS),
            _ => columns >= keep && fits(rows, MIN_ROWS, MIN_ROWS),
        };
        if enough {
            Self::Pane {
                anchor,
                side,
                ratio,
            }
        } else {
            Self::Tab
        }
    }

    pub(crate) fn origin(&self, window: &str) -> Option<String> {
        matches!(self, Self::Tab).then(|| window.to_owned())
    }

    pub(crate) fn created(&self, id: String) -> Shown {
        match self {
            Self::Pane { .. } => Shown::Pane(id),
            Self::Tab => Shown::Tab(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_split_needs_room_for_both_panes_at_its_actual_ratio() {
        let split = |backend, side: &str, ratio, columns, rows| {
            let prefs = Split {
                split: side.to_owned(),
                ratio,
                ..Split::default()
            };
            matches!(
                Layout::choose(backend, &prefs, 0, None, |_| Some(Size { columns, rows })),
                Layout::Pane { anchor: 0, .. }
            )
        };
        for side in ["left", "right"] {
            assert!(split(Backend::Rex, side, 50, 176, 58));
            assert!(split(Backend::Tmux, side, 50, 161, 20));
            assert!(!split(Backend::Tmux, side, 50, 160, 20));
            assert!(!split(Backend::Rex, side, 50, 176, 19));
            assert!(split(Backend::Cmux, side, 35, 201, 40));
            assert!(!split(Backend::Cmux, side, 35, 200, 40));
            assert!(!split(Backend::Herdr, side, 65, 201, 40));
            assert!(split(Backend::Zellij, side, 90, 176, 58));
        }
        for side in ["above", "below"] {
            assert!(split(Backend::Rex, side, 50, 80, 41));
            assert!(!split(Backend::Rex, side, 50, 79, 50));
            assert!(!split(Backend::Rex, side, 50, 80, 40));
        }
        assert_eq!(
            Layout::choose(Backend::Rex, &Split::default(), 0, None, |_| None),
            Layout::Tab
        );
    }

    #[test]
    fn additional_documents_never_take_space_from_the_agent() {
        let mut prefs = Split {
            ratio: 30,
            ..Split::default()
        };
        assert_eq!(
            Layout::choose(Backend::Rex, &prefs, 1, Some(2), |_| panic!(
                "unneeded size check"
            )),
            Layout::Tab
        );
        prefs.additional = Additional::Stack;
        let stack = |columns, rows| {
            Layout::choose(Backend::Rex, &prefs, 1, Some(2), |anchor| {
                assert_eq!(anchor, 2);
                Some(Size { columns, rows })
            })
        };
        assert_eq!(
            stack(70, 41),
            Layout::Pane {
                anchor: 2,
                side: "below",
                ratio: 50
            }
        );
        assert_eq!(stack(69, 58), Layout::Tab);
        assert_eq!(stack(88, 40), Layout::Tab);
    }
}

//! Where the selection menu goes: beside the passage, clear of the line before it, and
//! inside the reading viewport.
use crate::theme::{SELECTION_MENU_GAP, space};
use egui::{Pos2, Rect, Vec2, pos2};

/// Where a passage lies when none of it is in the reading viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Offscreen {
    Above,
    Below,
}

impl Offscreen {
    pub(super) fn word(self) -> &'static str {
        match self {
            Offscreen::Above => "above",
            Offscreen::Below => "below",
        }
    }
}

/// The menu's top-left for a passage's bounds, in screen space. `view` is the reading
/// viewport, `title` runs from the document top through any opening heading, and
/// `clearance` is the passage's line height, kept clear above it. None when a
/// passage spans the viewport and no side has room: the menu never covers it.
pub(super) fn place(
    bounds: Rect,
    menu: Vec2,
    view: Rect,
    title: std::ops::Range<f32>,
    clearance: f32,
) -> Option<(Pos2, Option<Offscreen>)> {
    if bounds.width() <= 0.0 && bounds.height() <= 0.0 {
        return None;
    }
    let pad = space::S5;
    let gap = SELECTION_MENU_GAP;
    let top_boundary = view.min.y + pad;
    let bottom_boundary = view.max.y - menu.y - pad;
    let mut left = (bounds.min.x + (bounds.width() - menu.x) / 2.0)
        .min(view.max.x - menu.x - pad)
        .max(view.min.x + pad);
    let above = bounds.min.y - clearance - menu.y - gap;
    let margin_space = title.start.min(bounds.top()) - view.top() - menu.y;
    let below = bounds.max.y + gap;
    let top = if above < title.end && margin_space >= 2.0 * space::S2 {
        // Use the empty top margin if the menu would cover the start of the
        // document or any line of a wrapped title.
        view.top() + margin_space / 2.0
    } else if above >= top_boundary {
        above.min(bottom_boundary)
    } else if below <= bottom_boundary {
        below.max(top_boundary)
    } else {
        // A viewport-spanning passage has no safe vertical slot: use a side only when
        // the whole menu fits there.
        if bounds.max.x + gap + menu.x <= view.max.x - pad {
            left = bounds.max.x + gap;
        } else if bounds.min.x - gap - menu.x >= view.min.x + pad {
            left = bounds.min.x - gap - menu.x;
        } else {
            return None;
        }
        bounds.min.y.min(bottom_boundary).max(top_boundary)
    };
    let offscreen = if bounds.max.y <= view.min.y {
        Some(Offscreen::Above)
    } else if bounds.min.y >= view.max.y {
        Some(Offscreen::Below)
    } else {
        None
    };
    Some((pos2(left, top), offscreen))
}

/// A popup's top-left at `at`, moved inside `screen` with the edge padding.
pub(super) fn clamp(at: Pos2, size: Vec2, screen: Rect) -> Pos2 {
    let pad = space::S5;
    pos2(
        at.x.min(screen.max.x - size.x - pad)
            .max(screen.min.x + pad),
        at.y.min(screen.max.y - size.y - pad)
            .max(screen.min.y + pad),
    )
}

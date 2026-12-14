//! Document typography: face, size and preferred line length. Review and Edit both
//! use these preferences. Edit uses the face's monospace, and chrome keeps its own.
use crate::shortcuts::{TEXT_BIGGER, TEXT_DEFAULT, TEXT_SMALLER};
use crate::theme::{
    FontKind, LEADING, MEASURE, MEASURE_NARROW, MEASURE_WIDE, PROSE_SIZE, PROSE_SIZE_MAX,
    PROSE_SIZE_MIN, PROSE_SIZE_STEP,
};
use egui::Context;
use readback_backend::state::{ReadingWidth, TextFace};

/// Reading typography at one text size and face: the sizes theme.rs sets for the
/// default one, scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prose {
    pub size: f32,
    pub face: TextFace,
    pub width: ReadingWidth,
}

impl Default for Prose {
    fn default() -> Self {
        Self {
            size: PROSE_SIZE,
            face: TextFace::default(),
            width: ReadingWidth::default(),
        }
    }
}

impl Prose {
    /// The reviewer's text in this window.
    pub fn current(ctx: &Context) -> Self {
        let preferences = crate::preferences::get(ctx);
        let prose = Self {
            face: preferences.text_face,
            width: preferences.reading_width,
            ..Self::default()
        };
        preferences
            .text_size
            .map_or(prose, |size| prose.sized(size))
    }

    /// The family Review sets the document's prose in.
    pub fn text_font(self) -> FontKind {
        match self.face {
            TextFace::Sans => FontKind::Sans,
            TextFace::Serif => FontKind::Serif,
            TextFace::Hyperlegible => FontKind::Hyperlegible,
        }
    }

    /// The family of the document's code in Review, and of its source in Edit.
    pub fn mono_font(self) -> FontKind {
        match self.face {
            TextFace::Sans | TextFace::Serif => FontKind::Mono,
            TextFace::Hyperlegible => FontKind::HyperlegibleMono,
        }
    }

    /// A length set for the default size, at this size.
    pub fn scale(self, length: f32) -> f32 {
        length * self.size / PROSE_SIZE
    }

    pub fn line_height(self) -> f32 {
        self.size * LEADING
    }

    /// The document column's width.
    pub fn measure(self) -> f32 {
        self.scale(match self.width {
            ReadingWidth::Narrow => MEASURE_NARROW,
            ReadingWidth::Standard => MEASURE,
            ReadingWidth::Wide => MEASURE_WIDE,
        })
    }

    fn sized(self, size: f32) -> Self {
        Self {
            size: size.clamp(PROSE_SIZE_MIN, PROSE_SIZE_MAX),
            ..self
        }
    }
}

/// Make the text a step bigger (positive) or smaller (negative), or return it to the
/// default size (zero).
pub(crate) fn step_size(ctx: &Context, steps: i32) {
    let current = Prose::current(ctx);
    let next = if steps == 0 {
        current.sized(PROSE_SIZE)
    } else {
        current.sized(current.size + steps as f32 * PROSE_SIZE_STEP)
    };
    crate::preferences::update(ctx, |p| {
        p.text_size = (next.size != PROSE_SIZE).then_some(next.size);
    });
}

/// Cmd/Ctrl+= or +, Cmd/Ctrl+- and Cmd/Ctrl+0: a step bigger, a step smaller, the
/// default size.
pub(crate) fn keys(ctx: &Context) {
    let (bigger, smaller, reset) = ctx.input_mut(|i| {
        (
            TEXT_BIGGER
                .iter()
                .map(|s| i.count_and_consume_key(s.modifiers, s.logical_key))
                .sum::<usize>(),
            i.count_and_consume_key(TEXT_SMALLER.modifiers, TEXT_SMALLER.logical_key),
            i.consume_shortcut(&TEXT_DEFAULT),
        )
    });
    if reset {
        step_size(ctx, 0);
    } else if bigger != smaller {
        step_size(ctx, bigger as i32 - smaller as i32);
    }
}

/// The document column in the central panel, shared across modes.
pub(crate) struct Column {
    pub x: f32,
    pub width: f32,
}

pub(crate) fn column(ui: &egui::Ui, prose: Prose, has_rail: bool) -> Column {
    use crate::theme::{MIN_SIDE_BY_SIDE, RAIL_GAP, RAIL_WIDTH, WORKSPACE_PADDING, space};
    let window = ui.ctx().content_rect();
    let panel = ui.max_rect();
    // Spend the outer margins first, then wrap the prose. In a split window
    // give the page the full view and leave the rail just beyond its right edge.
    let available = panel.width() - 2.0 * space::S7;
    let beside = available - RAIL_GAP - RAIL_WIDTH;
    let side_by_side = has_rail && beside >= MIN_SIDE_BY_SIDE;
    let limit = if side_by_side { beside } else { available };
    let width = prose.measure().min(limit.max(1.0));
    let centered = window.center().x - width / 2.0 - panel.min.x;
    let x = if side_by_side {
        let spare = panel.width() - width - RAIL_GAP - RAIL_WIDTH;
        centered
            .min(spare - WORKSPACE_PADDING)
            .max((spare / 2.0).min(WORKSPACE_PADDING))
    } else {
        // Center on the window when possible, so the first card can take the
        // right margin without moving the prose in a wide window.
        centered.max(space::S7)
    };
    Column { x, width }
}

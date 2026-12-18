//! The app's tokens as egui colors, sizes and fonts. Every color, font size, gap and
//! duration in the chrome comes from here.
use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FontId,
    epaint::text::{FontTweak, VariationCoords},
};
use std::sync::{Arc, LazyLock};

/// Interface text sizes in points.
pub mod text {
    pub const XS: f32 = 11.0;
    pub const SM: f32 = 12.0;
    pub const MD: f32 = 13.0;
    pub const LG: f32 = 14.0;
    pub const XL: f32 = 18.0;
    pub const WORDMARK: f32 = 36.0;
}

/// Font weights for the interface and document.
pub mod weight {
    pub const REGULAR: u16 = 400;
    pub const MEDIUM: u16 = 500;
    pub const SEMIBOLD: u16 = 600;
    pub const BOLD: u16 = 700;
}

/// Spacing in points.
pub mod space {
    pub const S1: f32 = 2.0;
    pub const S2: f32 = 4.0;
    pub const S3: f32 = 6.0;
    pub const S4: f32 = 8.0;
    pub const S5: f32 = 12.0;
    pub const S6: f32 = 16.0;
    pub const S7: f32 = 24.0;
    pub const S8: f32 = 32.0;
}

/// Padding `x` across and `y` down, from the spacing ladder.
pub fn margin(x: f32, y: f32) -> egui::Margin {
    egui::Margin::symmetric(x as i8, y as i8)
}

/// The room inside a frame `length` across with `padding` inside its hairline border.
pub fn inside(length: f32, padding: f32) -> f32 {
    length - 2.0 * (padding + stroke::HAIRLINE)
}

/// Stroke widths: the hairline of every border, edge and rule in the chrome; a strike
/// through text and a misspelling's underline; the mark of a focus ring, a caret or a
/// tick.
pub mod stroke {
    pub const HAIRLINE: f32 = 1.0;
    pub const STRIKE: f32 = 1.5;
    pub const MARK: f32 = 2.0;
}

/// Corner radii in points. Inline highlights still follow the text exactly.
pub mod radius {
    pub const MARK: u8 = 2;
    pub const SMALL: u8 = 3;
    pub const CONTROL: u8 = 4;
    pub const PANEL: u8 = 6;
    pub const NOTE: u8 = 8;
}

/// Control heights and layout widths.
pub const CONTROL: f32 = 28.0;
pub const CONTROL_SM: f32 = 24.0;
pub const STATUS_BAR: f32 = 24.0;
/// Below this width Review's eight hints share two rows.
pub const KEY_HINTS_ONE_ROW: f32 = 680.0;
/// Room for the selection menu's icons and key caps alongside its labels.
pub const LABEL_ICONS_WIDTH: f32 = 680.0;
pub const SIDEBAR_WIDTH: f32 = 264.0;
/// The narrowest window that docks the sidebar.
pub const SIDEBAR_DOCK_WIDTH: f32 = 1440.0;
/// The widest the header shows the file name, and how far it shortens in a narrow window.
pub const HEADER_NAME_WIDTH: f32 = 280.0;
pub const HEADER_NAME_NARROW: f32 = 96.0;
/// The review rail beside the document, and the gap before it.
pub const RAIL_WIDTH: f32 = 320.0;
pub const RAIL_GAP: f32 = 48.0;
/// From a note's top edge to the center of its first line.
pub const NOTE_HEAD: f32 = stroke::HAIRLINE + space::S5 + CONTROL_SM / 2.0;
/// A text field in a panel, such as find's query.
pub const FIELD_WIDTH: f32 = 200.0;
/// Space either side of the document column.
pub const WORKSPACE_PADDING: f32 = 48.0;
/// Edit's line-number margin, and the narrowest it wraps its lines.
pub const GUTTER: f32 = 64.0;
pub const EDIT_MIN_WRAP: f32 = 160.0;
/// The sliver a selected line break shows at the end of its line.
pub const NEWLINE_SELECTION: f32 = 4.0;
pub const ICON: f32 = 14.0;
/// The selection menu's distance from its passage, and its return tab's width.
pub const SELECTION_MENU_GAP: f32 = 14.0;
pub const RETURN_TAB_WIDTH: f32 = 44.0;
/// A context menu's width.
pub const MENU_WIDTH: f32 = 200.0;
/// A comment author's avatar in the rail, and its icon.
pub const AVATAR: f32 = 22.0;
pub const AVATAR_ICON: f32 = ICON;
/// Animation durations in seconds.
pub const MOTION_FAST: f32 = 0.12;
pub const MOTION_MOVE: f32 = 0.2;
pub const DISABLED_OPACITY: f32 = 0.5;
/// A glide to a navigation target, and the bump at an end of the stops (reduced: a
/// thicker bracket for a moment instead).
pub const MOTION_GLIDE: f32 = 0.3;
pub const MOTION_NUDGE: f32 = 0.18;
pub const MOTION_NUDGE_REDUCED: f32 = 0.24;
/// The current-block bracket: its width, its stroke (thicker as the reduced-motion
/// boundary cue) and its distance left of the document column.
pub const BRACKET: f32 = 6.0;
pub const BRACKET_STROKE: f32 = stroke::MARK;
pub const BRACKET_STROKE_CUE: f32 = 3.0;
pub const BRACKET_OFFSET: f32 = BRACKET + space::S5;
/// The opacity reading focus leaves on blocks around the current one.
pub const READING_FOCUS_DIM: f32 = 0.35;
/// The body of the speech bubble beside a waiting count.
pub const WAITING_BUBBLE: egui::Vec2 = egui::vec2(10.0, 8.0);
/// The outline of a key cap on a solid primary button.
pub const KEYCAP_EDGE_OPACITY: f32 = 0.55;
/// A tag's or a key cap's height.
pub const TAG_HEIGHT: f32 = 18.0;
/// The line across the top of the document column while a suggestion preview shows.
pub const PREVIEW_RULE: f32 = 3.0;
/// Shortcut help's column of key caps.
pub const HELP_KEYS_WIDTH: f32 = 168.0;
/// Leave room for action descriptions alongside the shortcuts.
pub const HELP_WIDTH: f32 = 660.0;
/// How far beyond the view the rail still draws its cards, so one gliding in is drawn
/// before it shows.
pub const RAIL_OVERDRAW: f32 = 400.0;
/// How far a held button's face moves, right and down.
pub const PRESS: egui::Vec2 = egui::vec2(1.0, 1.0);
/// A new window's size, and the smallest a window can be.
pub const WINDOW: egui::Vec2 = egui::vec2(1280.0, 860.0);
pub const WINDOW_MIN: egui::Vec2 = egui::vec2(480.0, 360.0);
/// The empty window's app icon and the width of each starting action.
pub const APP_ICON: f32 = 96.0;
pub const START_ACTION: f32 = 140.0;

/// How long copy feedback such as "Copied!" stays, in seconds.
pub const COPIED_HOLD: f64 = 3.0;
/// Time to read the result of an explicit save or review action.
pub const SAVE_CONFIRMATION_HOLD: f64 = 3.5;

/// Interface line height as a multiple of the text size.
pub mod leading {
    pub const NORMAL: f32 = 1.4;
}

/// Overlay widths: a dialog, a popover, the Send feedback popover, and the narrowest
/// select list.
pub const DIALOG_WIDTH: f32 = 448.0;
/// The tallest a dialog grows, as a share of the window, before it scrolls.
pub const DIALOG_HEIGHT: f32 = 0.8;
pub const POPOVER_WIDTH: f32 = 320.0;
pub const SEND_FEEDBACK_WIDTH: f32 = 672.0;
pub const SELECT_MIN_WIDTH: f32 = 128.0;
/// The tallest the Send feedback popover's preview grows before it scrolls.
pub const SEND_FEEDBACK_PREVIEW_HEIGHT: f32 = 288.0;
/// The key hints toggle's track and thumb.
pub const SWITCH_TRACK: egui::Vec2 = egui::vec2(28.0, 16.0);
pub const SWITCH_THUMB: f32 = 12.0;
/// The dimming behind a dialog.
#[expect(
    clippy::disallowed_methods,
    reason = "theme.rs is where colors are defined"
)]
pub const SCRIM: Color32 = Color32::from_black_alpha(102);

/// Keep a scroll thumb visible while a panel has content beyond its bounds.
pub fn panel_scroll() -> egui::style::ScrollStyle {
    let mut scroll = egui::style::ScrollStyle::thin();
    scroll.foreground_color = true;
    scroll.fade.strength = 0.0;
    scroll
}

/// Only floating menus, popovers and tooltips cast a shadow.
#[expect(
    clippy::disallowed_methods,
    reason = "theme.rs is where colors are defined"
)]
const POPOVER_SHADOW: egui::Shadow = egui::Shadow {
    offset: [0, 5],
    blur: 18,
    spread: 0,
    color: Color32::from_black_alpha(43),
};

/// Reading typography shared by Review and the source editor.
pub const PROSE_SIZE: f32 = 18.0;
pub const LEADING: f32 = 1.55;
pub const MEASURE_NARROW: f32 = 512.0;
pub const MEASURE: f32 = 640.0;
pub const MEASURE_WIDE: f32 = 800.0;
/// Below this width keep a readable page and scroll sideways to its rail.
pub const MIN_SIDE_BY_SIDE: f32 = 384.0;
pub const LINE_HEIGHT: f32 = PROSE_SIZE * LEADING;
/// The reviewer's document text size: the step Cmd/Ctrl+= and Cmd/Ctrl+- take, and its
/// bounds. Review and Edit scale their measure and spacing with it; chrome does not.
pub const PROSE_SIZE_STEP: f32 = 2.0;
pub const PROSE_SIZE_MIN: f32 = 12.0;
pub const PROSE_SIZE_MAX: f32 = 28.0;
/// Inline code's fill reaches this far past its text, and keeps this much more from the
/// words around it, at the default text size.
pub const CODE_PAD: f32 = 3.0;
pub const CODE_GAP: f32 = 2.0;
/// The gap between a substitution's deleted and inserted text, at the default text size.
pub const SUBSTITUTION_GAP: f32 = 4.0;

/// Review's reading layout. Lengths are at the default text size, which Review scales
/// to the reviewer's, unless they say otherwise.
pub mod reading {
    /// A heading level's type and margins.
    pub struct Heading {
        pub size: f32,
        /// Line height, as a multiple of the size.
        pub leading: f32,
        pub above: f32,
        pub below: f32,
    }

    /// Headings of levels 1, 2 and 3, then every deeper level.
    pub const HEADINGS: [Heading; 4] = [
        Heading {
            size: 36.0,
            leading: 1.1,
            above: 0.0,
            below: 20.0,
        },
        Heading {
            size: 24.0,
            leading: 1.2,
            above: 40.0,
            below: 8.0,
        },
        Heading {
            size: 20.0,
            leading: 1.2,
            above: 32.0,
            below: 8.0,
        },
        Heading {
            size: super::PROSE_SIZE,
            leading: 1.2,
            above: 24.0,
            below: 8.0,
        },
    ];
    /// The first heading level's letter spacing, as a share of its size.
    pub const TITLE_TRACKING: f32 = -0.015;
    /// Space after a block, and between paragraphs or before a list inside a list item.
    pub const BLOCK_GAP: f32 = 16.0;
    pub const ITEM_GAP: f32 = 8.0;
    /// Space around a task item.
    pub const TASK_GAP: f32 = 6.0;
    /// A task's box, and how far its text starts past the box's left edge.
    pub const CHECKBOX: f32 = 16.0;
    pub const CHECKBOX_INDENT: f32 = 26.0;
    /// List geometry as shares of the text size: the indent of an item's text, and its
    /// bullet's radius and offset left of the text.
    pub const LIST_INDENT: f32 = 1.35;
    pub const BULLET_RADIUS: f32 = 0.15;
    pub const BULLET_OFFSET: f32 = 0.9;
    /// A blockquote's room above and below its text, its indent, and its rule's width
    /// (not scaled).
    pub const QUOTE_PAD: f32 = 6.0;
    pub const QUOTE_INDENT: f32 = 18.0;
    pub const QUOTE_RULE: f32 = 2.0;
    /// A callout's (a GitHub alert's) room above and below its text, its text's inset
    /// from either side, and the gap between its title's icon and the title. Its edge
    /// is a quote's rule.
    pub const CALLOUT_PAD: f32 = 12.0;
    pub const CALLOUT_INSET: f32 = 16.0;
    pub const CALLOUT_ICON_GAP: f32 = 8.0;
    /// A thematic break's margins, and its thickness (not scaled).
    pub const BREAK_MARGIN: f32 = 24.0;
    pub const BREAK_RULE: f32 = 2.0;
    /// Code and raw HTML blocks: their text, and the box's side inset and top and bottom
    /// padding.
    pub const CODE_SIZE: f32 = 15.0;
    pub const CODE_LINE_HEIGHT: f32 = 22.5;
    pub const CODE_INSET: f32 = 16.0;
    pub const CODE_BOX_PAD: f32 = 12.0;
    /// A Mermaid diagram's text.
    pub const DIAGRAM_SIZE: f32 = CODE_SIZE;
    /// Half the gap between table columns, a cell's top and bottom padding, and the rules
    /// under the header and between rows (not scaled).
    pub const CELL_INSET: f32 = 8.0;
    pub const CELL_PAD: f32 = 6.0;
    pub const HEADER_RULE: f32 = 2.0;
    pub const ROW_RULE: f32 = 1.0;
    /// A footnote reference's size, as a share of the text's.
    pub const FOOTNOTE_SCALE: f32 = 0.75;
    /// An image placeholder's side inset and top and bottom padding.
    pub const PLACEHOLDER_INSET: f32 = 12.0;
    pub const PLACEHOLDER_PAD: f32 = 8.0;
    /// Room below the document, past its padding, so its end can scroll up the view.
    pub const END_ROOM: f32 = 200.0;
    /// A drag this close to the view's top or bottom scrolls it this far each frame
    /// (not scaled).
    pub const AUTOSCROLL_EDGE: f32 = 24.0;
    pub const AUTOSCROLL_STEP: f32 = 12.0;
    /// Strokes (not scaled): a link's underline and a suggestion's underline or strike,
    /// and how far above the text's bottom an active comment's underline sits.
    pub const UNDERLINE: f32 = 2.0;
    pub const MARK_UNDERLINE_RISE: f32 = 3.0;
    /// A checked task's tick (not scaled): its ends' inset from the box's sides, how far
    /// its bend sits above the bottom and its far end below the top, and how far the bend
    /// sits left of the centre.
    pub const TICK_INSET: f32 = 3.0;
    pub const TICK_LIFT: f32 = 4.0;
    pub const TICK_BEND: f32 = 1.0;
}

/// Interface and document colors for one scheme.
#[derive(Clone, Debug)]
pub struct Palette {
    tones: [ToneColors; 7],
    pub surface: Color32,
    pub surface_subtle: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_muted: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    /// Shortcut text also sits on hovered controls, a lighter fill in dark mode.
    pub control_hint: Color32,
    pub accent: Color32,
    pub accent_foreground: Color32,
    pub focus: Color32,
    pub comment_highlight: Color32,
    pub comment_highlight_strong: Color32,
    pub text_selection: Color32,
    /// A find match other than the current one, which takes `text_selection`.
    pub find_match: Color32,
    pub well: Color32,
    pub raised: Color32,
    pub raised_edge: Color32,
    pub control_hover: Color32,
    pub popover: Color32,
    pub popover_edge: Color32,
    pub addition_fill: Color32,
    pub deletion_fill: Color32,
    pub addition_fill_active: Color32,
    pub deletion_fill_active: Color32,
    pub accent_hover: Color32,
    /// A navigation row's selected fill.
    pub selected: Color32,
    pub well_hover: Color32,
    pub selection_text: Color32,
    /// A diagram's categorical colors, as for a chart's series, in order.
    pub series: [Color32; 8],
    /// The inks for text on a series fill: dark for a light fill, light for a dark one.
    pub fg_on_light: Color32,
    pub fg_on_dark: Color32,
}

/// What a toned surface means: its color, and the ink that reads on its tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Comment,
    Success,
    Warning,
    Danger,
    /// The agent's side of a thread.
    Agent,
    /// Information worth knowing, as a note callout.
    Info,
    /// What a reader must not miss, as an important callout.
    Important,
}

impl Tone {
    /// Every tone, in declaration order, so `tone as usize` indexes it.
    pub const ALL: [Self; 7] = [
        Self::Comment,
        Self::Success,
        Self::Warning,
        Self::Danger,
        Self::Agent,
        Self::Info,
        Self::Important,
    ];
}

/// A tone's colors, with a stronger tint for an interactive surface under the pointer.
#[derive(Clone, Copy, Debug)]
pub struct ToneColors {
    pub tone: Color32,
    pub tint: Color32,
    pub hover: Color32,
    pub edge: Color32,
    pub ink: Color32,
}

#[expect(
    clippy::disallowed_methods,
    reason = "theme.rs is where colors are defined"
)]
const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
/// color-mix(in srgb, a p, b) for opaque colors.
#[expect(
    clippy::disallowed_methods,
    reason = "theme.rs is where colors are defined"
)]
fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) * p + f32::from(y) * (1.0 - p)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

static LIGHT: LazyLock<Palette> = LazyLock::new(|| Palette::new(egui::Theme::Light));
static DARK: LazyLock<Palette> = LazyLock::new(|| Palette::new(egui::Theme::Dark));

impl Palette {
    fn new(theme: egui::Theme) -> Self {
        let pick = |light: u32, dark: u32| match theme {
            egui::Theme::Light => hex(light),
            egui::Theme::Dark => hex(dark),
        };
        let surface = pick(0xfbfaf6, 0x171714);
        let text = pick(0x1b1b18, 0xf1eee4);
        let accent = pick(0x185a96, 0x76afe0);
        let success = pick(0x17724f, 0x65bd95);
        let danger = pick(0xad2f2f, 0xdc7777);
        let comment_accent = pick(0xa55c20, 0xdfa367);
        let well = pick(0xe3e0d6, 0x141411);
        let tones = Tone::ALL.map(|tone| {
            let (color, ink) = match tone {
                Tone::Comment => (comment_accent, mix(comment_accent, 0.75, text)),
                Tone::Success => (success, pick(0x14563e, 0xa7dec5)),
                Tone::Warning => (pick(0x9a5700, 0xd89a45), pick(0x704000, 0xefc989)),
                Tone::Danger => (danger, pick(0x812525, 0xefb4b4)),
                Tone::Agent | Tone::Info => (pick(0x0e6a80, 0x5cbfd6), pick(0x0b4d5d, 0xb0e3ef)),
                Tone::Important => (pick(0x6e40a8, 0xb69ae6), pick(0x52307e, 0xd8c8f3)),
            };
            ToneColors {
                tone: color,
                tint: mix(color, 0.12, surface),
                hover: mix(color, 0.26, surface),
                edge: mix(color, 0.40, surface),
                ink,
            }
        });
        Self {
            tones,
            surface,
            surface_subtle: pick(0xf0eee7, 0x262520),
            surface_hover: pick(0xe7e4da, 0x34322b),
            border: pick(0x77756d, 0x8f8b81),
            border_muted: pick(0xcbc7bc, 0x484740),
            border_strong: pick(0x1b1b18, 0xf1eee4),
            text,
            text_secondary: pick(0x4d4c46, 0xcbc7bb),
            text_muted: pick(0x65635b, 0xa09c91),
            control_hint: pick(0x65635b, 0xaaa69c),
            accent,
            accent_foreground: pick(0xffffff, 0x171714),
            focus: pick(0x185a96, 0x8fc5ef),
            comment_highlight: pick(0xf6dfc5, 0x4a3424),
            comment_highlight_strong: pick(0xefc59b, 0x63432a),
            text_selection: pick(0x9ac9f5, 0x285e96),
            find_match: mix(accent, 0.22, surface),
            well,
            raised: pick(0xfbfaf6, 0x34322b),
            raised_edge: pick(0xa8a499, 0x6a675e),
            control_hover: pick(0xe7e4da, 0x3e3c33),
            popover: pick(0xfbfaf6, 0x292823),
            popover_edge: pick(0xc3bfb4, 0x666359),
            addition_fill: mix(success, 0.10, surface),
            deletion_fill: mix(danger, 0.08, surface),
            addition_fill_active: mix(success, 0.28, surface),
            deletion_fill_active: mix(danger, 0.28, surface),
            accent_hover: pick(0x104879, 0x9ac5e8),
            selected: mix(accent, 0.14, surface),
            well_hover: mix(text, 0.07, well),
            selection_text: pick(0x102a43, 0xffffff),
            series: [
                pick(0x3a6ea5, 0x6fa3d8),
                pick(0xc4672a, 0xe09455),
                pick(0x3d8558, 0x6cb88a),
                pick(0xbf4545, 0xe07a7a),
                pick(0x2f8696, 0x5fb8c5),
                pick(0xa37f12, 0xd9bd55),
                pick(0x8560b5, 0xad92dc),
                pick(0x8a6248, 0xb89576),
            ],
            fg_on_light: pick(0x1b1b18, 0x171714),
            fg_on_dark: pick(0xfbfaf6, 0xf1eee4),
        }
    }

    /// The palette for the context's current theme.
    pub fn current(ctx: &egui::Context) -> &'static Self {
        Self::of(ctx.theme())
    }

    /// The palette for a theme.
    pub fn of(theme: egui::Theme) -> &'static Self {
        match theme {
            egui::Theme::Light => &LIGHT,
            egui::Theme::Dark => &DARK,
        }
    }

    pub fn tone(&self, tone: Tone) -> ToneColors {
        self.tones[tone as usize]
    }

    /// The value of one of Pele's public CSS variables (`--pele-*`) in a diagram: its
    /// colors, its square corners and its weights. The fonts are left unset, so a
    /// diagram takes the families it was rendered with.
    pub fn diagram_var(&self, name: &str) -> Option<String> {
        let color = match name {
            "--pele-bg" => self.surface,
            "--pele-fg" => self.text,
            "--pele-muted" => self.text_muted,
            "--pele-line" => self.text_secondary,
            "--pele-surface" => self.surface_subtle,
            "--pele-surface-alt" => self.surface_hover,
            "--pele-border" => self.border,
            "--pele-accent" => self.accent,
            "--pele-critical" | "--pele-error" => self.tone(Tone::Danger).tone,
            "--pele-fg-on-light" => self.fg_on_light,
            "--pele-fg-on-dark" => self.fg_on_dark,
            "--pele-radius" => return Some("0".to_owned()),
            "--pele-title-weight" | "--pele-heading-weight" => {
                return Some(weight::SEMIBOLD.to_string());
            }
            "--pele-bold-weight" => return Some(weight::BOLD.to_string()),
            _ => {
                let n: usize = name.strip_prefix("--pele-series-")?.parse().ok()?;
                *self.series.get(n.checked_sub(1)?)?
            }
        };
        Some(format!(
            "#{:02x}{:02x}{:02x}",
            color.r(),
            color.g(),
            color.b()
        ))
    }
}

/// Font families. Source Sans 3, Source Serif 4 and Atkinson Hyperlegible Next and Mono
/// are variable: weights (and the serif's optical size) are coordinates on one face.
const SANS_ITALIC: &str = "sans-italic";
const HYPERLEGIBLE: &str = "hyperlegible";
const HYPERLEGIBLE_ITALIC: &str = "hyperlegible-italic";
const HYPERLEGIBLE_MONO: &str = "hyperlegible-mono";
const HYPERLEGIBLE_MONO_ITALIC: &str = "hyperlegible-mono-italic";
const SERIF: &str = "serif";
const SERIF_ITALIC: &str = "serif-italic";
const MONO_ITALIC: &str = "mono-italic";
const MONO_SEMIBOLD: &str = "mono-semibold";
const MONO_SEMIBOLD_ITALIC: &str = "mono-semibold-italic";
const MONO_BOLD: &str = "mono-bold";
const MONO_BOLD_ITALIC: &str = "mono-bold-italic";

macro_rules! font {
    ($file:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/", $file))
    };
}

/// The app's faces, unhinted, with egui's defaults as fallbacks.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback_sans = fonts.families[&FontFamily::Proportional].clone();
    let fallback_mono = fonts.families[&FontFamily::Monospace].clone();
    let faces: [(&str, &'static [u8], Option<f32>); 14] = [
        (
            "SourceSans3",
            font!("SourceSans3VF-Upright.ttf"),
            Some(400.0),
        ),
        (
            "SourceSans3-Italic",
            font!("SourceSans3VF-Italic.ttf"),
            Some(400.0),
        ),
        (
            "SourceSerif4",
            font!("SourceSerif4VF-Roman.ttf"),
            Some(400.0),
        ),
        (
            "SourceSerif4-Italic",
            font!("SourceSerif4VF-Italic.ttf"),
            Some(400.0),
        ),
        (
            "CMU-Regular",
            font!("CompanionMonoUnison-Regular.ttf"),
            None,
        ),
        ("CMU-Italic", font!("CompanionMonoUnison-Italic.ttf"), None),
        (
            "CMU-SemiBold",
            font!("CompanionMonoUnison-SemiBold.ttf"),
            None,
        ),
        (
            "CMU-SemiBoldItalic",
            font!("CompanionMonoUnison-SemiBoldItalic.ttf"),
            None,
        ),
        ("CMU-Bold", font!("CompanionMonoUnison-Bold.ttf"), None),
        (
            "AtkinsonNext",
            font!("AtkinsonHyperlegibleNextVF-Upright.ttf"),
            Some(400.0),
        ),
        (
            "AtkinsonNext-Italic",
            font!("AtkinsonHyperlegibleNextVF-Italic.ttf"),
            Some(400.0),
        ),
        (
            "AtkinsonMono",
            font!("AtkinsonHyperlegibleMonoVF-Upright.ttf"),
            Some(400.0),
        ),
        (
            "AtkinsonMono-Italic",
            font!("AtkinsonHyperlegibleMonoVF-Italic.ttf"),
            Some(400.0),
        ),
        (
            "CMU-BoldItalic",
            font!("CompanionMonoUnison-BoldItalic.ttf"),
            None,
        ),
    ];
    for (name, bytes, weight) in faces {
        let tweak = FontTweak {
            hinting: Some(false),
            coords: weight.map_or_else(VariationCoords::default, |w| {
                VariationCoords::new([(b"wght", w)])
            }),
            ..FontTweak::default()
        };
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(FontData::from_static(bytes).tweak(tweak)),
        );
    }
    let with = |first: &str, rest: &[String]| {
        std::iter::once(first.to_owned())
            .chain(rest.iter().cloned())
            .collect::<Vec<_>>()
    };
    fonts.families.insert(
        FontFamily::Proportional,
        with("SourceSans3", &fallback_sans),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, with("CMU-Regular", &fallback_mono));
    for (family, face, rest) in [
        (SANS_ITALIC, "SourceSans3-Italic", &fallback_sans),
        (SERIF, "SourceSerif4", &fallback_sans),
        (SERIF_ITALIC, "SourceSerif4-Italic", &fallback_sans),
        (MONO_ITALIC, "CMU-Italic", &fallback_mono),
        (MONO_SEMIBOLD, "CMU-SemiBold", &fallback_mono),
        (MONO_SEMIBOLD_ITALIC, "CMU-SemiBoldItalic", &fallback_mono),
        (MONO_BOLD, "CMU-Bold", &fallback_mono),
        (MONO_BOLD_ITALIC, "CMU-BoldItalic", &fallback_mono),
        (HYPERLEGIBLE, "AtkinsonNext", &fallback_sans),
        (HYPERLEGIBLE_ITALIC, "AtkinsonNext-Italic", &fallback_sans),
        (HYPERLEGIBLE_MONO, "AtkinsonMono", &fallback_mono),
        (
            HYPERLEGIBLE_MONO_ITALIC,
            "AtkinsonMono-Italic",
            &fallback_mono,
        ),
    ] {
        fonts
            .families
            .insert(FontFamily::Name(family.into()), with(face, rest));
    }
    fonts
}

/// Which of the app's font families to select.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Sans,
    Serif,
    Mono,
    Hyperlegible,
    HyperlegibleMono,
}

/// A face and its variation coordinates for one family, size, weight and slope.
pub fn face(family: FontKind, size: f32, weight: u16, italic: bool) -> (FontId, VariationCoords) {
    match family {
        FontKind::Mono => {
            let family = match (weight, italic) {
                (..=500, false) => FontFamily::Monospace,
                (..=500, true) => FontFamily::Name(MONO_ITALIC.into()),
                (501..=650, false) => FontFamily::Name(MONO_SEMIBOLD.into()),
                (501..=650, true) => FontFamily::Name(MONO_SEMIBOLD_ITALIC.into()),
                (_, false) => FontFamily::Name(MONO_BOLD.into()),
                (_, true) => FontFamily::Name(MONO_BOLD_ITALIC.into()),
            };
            (FontId::new(size, family), VariationCoords::default())
        }
        FontKind::Sans => {
            let family = if italic {
                FontFamily::Name(SANS_ITALIC.into())
            } else {
                FontFamily::Proportional
            };
            (
                FontId::new(size, family),
                VariationCoords::new([(b"wght", f32::from(weight))]),
            )
        }
        FontKind::Serif => {
            let family = if italic { SERIF_ITALIC } else { SERIF };
            (
                FontId::new(size, FontFamily::Name(family.into())),
                VariationCoords::new([
                    (b"wght", f32::from(weight)),
                    (b"opsz", size.clamp(8.0, 60.0)),
                ]),
            )
        }
        FontKind::Hyperlegible | FontKind::HyperlegibleMono => {
            let family = match (family, italic) {
                (FontKind::HyperlegibleMono, false) => HYPERLEGIBLE_MONO,
                (FontKind::HyperlegibleMono, true) => HYPERLEGIBLE_MONO_ITALIC,
                (_, false) => HYPERLEGIBLE,
                (_, true) => HYPERLEGIBLE_ITALIC,
            };
            (
                FontId::new(size, FontFamily::Name(family.into())),
                VariationCoords::new([(b"wght", f32::from(weight))]),
            )
        }
    }
}

/// The app's fonts and both color schemes, following the system's appearance.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
    egui_extras::install_image_loaders(ctx);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.set_visuals_of(theme, visuals(theme));
    }
    ctx.all_styles_mut(|style| {
        use egui::TextStyle;
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(text::XS)),
            (TextStyle::Body, FontId::proportional(text::MD)),
            (TextStyle::Button, FontId::proportional(text::MD)),
            (TextStyle::Heading, FontId::proportional(text::XL)),
            (TextStyle::Monospace, FontId::monospace(text::SM)),
        ]
        .into();
        style.spacing.interact_size.y = CONTROL;
        style.spacing.button_padding = egui::vec2(space::S4, space::S2);
        style.spacing.item_spacing = egui::vec2(space::S4, space::S2);
    });
    ctx.set_theme(egui::ThemePreference::System);
}

/// Keep egui's fields and popups in step with the app's own controls.
fn visuals(theme: egui::Theme) -> egui::Visuals {
    let p = Palette::of(theme);
    let mut visuals = theme.default_visuals();
    visuals.panel_fill = p.surface;
    visuals.window_fill = p.popover;
    visuals.extreme_bg_color = p.surface;
    visuals.faint_bg_color = p.surface_subtle;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.text_selection;
    visuals.selection.stroke = egui::Stroke::new(stroke::HAIRLINE, p.selection_text);
    visuals.window_stroke = egui::Stroke::new(stroke::HAIRLINE, p.popover_edge);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = POPOVER_SHADOW;
    visuals.window_corner_radius = radius::PANEL.into();
    visuals.menu_corner_radius = radius::PANEL.into();
    visuals.text_cursor.stroke = egui::Stroke::new(stroke::MARK, p.text);
    for (w, fill, edge) in [
        (
            &mut visuals.widgets.noninteractive,
            p.surface,
            p.border_muted,
        ),
        // A text field's resting edge, the only thing that marks it out.
        (&mut visuals.widgets.inactive, p.raised, p.border),
        (&mut visuals.widgets.hovered, p.control_hover, p.border),
        (
            &mut visuals.widgets.active,
            p.surface_hover,
            p.border_strong,
        ),
        (&mut visuals.widgets.open, p.well, p.border),
    ] {
        w.corner_radius = radius::CONTROL.into();
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::new(stroke::HAIRLINE, edge);
        w.expansion = 0.0;
    }
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2's relative luminance of an opaque sRGB color.
    fn luminance(c: Color32) -> f64 {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Each ink drawn on each listed fill, named.
    macro_rules! on {
        ($p:ident: $($ink:ident on $($fill:ident)|+;)+) => {
            vec![$($(
                (concat!(stringify!($ink), " on ", stringify!($fill)).to_owned(), $p.$ink, $p.$fill),
            )+)+]
        };
    }

    /// Text (4.5:1): the chrome's inks on the fills each takes, the
    /// accent and selected rows, a primary button, and the document's text on its marks.
    fn text(p: &Palette) -> Vec<(String, Color32, Color32)> {
        let mut pairs = on!(p:
            text on surface | surface_subtle | surface_hover | raised | well | well_hover;
            text on popover | control_hover;
            text on text_selection | find_match | comment_highlight | comment_highlight_strong;
            text on addition_fill | deletion_fill | addition_fill_active | deletion_fill_active;
            text_secondary on surface | surface_subtle | surface_hover | raised | well | well_hover;
            text_secondary on popover | control_hover;
            text_muted on surface | surface_subtle | surface_hover | raised | well | popover;
            control_hint on surface_subtle | popover | control_hover;
            accent on surface | surface_subtle | surface_hover | selected | popover | control_hover;
            accent_foreground on accent | accent_hover;
            selection_text on text_selection;
        );
        let waiting = p.tone(Tone::Comment).ink;
        pairs.push(("waiting count in header".into(), waiting, p.well));
        pairs.push((
            "waiting count on current document".into(),
            waiting,
            p.selected,
        ));
        for tone in Tone::ALL {
            let t = p.tone(tone);
            for (fill, c) in [
                ("its tint", t.tint),
                ("its hover tint", t.hover),
                ("popover", p.popover),
                ("control_hover", p.control_hover),
                ("surface", p.surface),
                ("raised", p.raised),
                ("surface_hover", p.surface_hover),
            ] {
                pairs.push((format!("{tone:?} ink on {fill}"), t.ink, c));
            }
        }
        pairs
    }

    /// Controls (3:1): focus, field and selection edges, status marks and diagram
    /// series. A secondary button's label identifies it, so its quiet resting
    /// edge, like a divider, can be softer.
    fn controls(p: &Palette) -> Vec<(String, Color32, Color32)> {
        let mut pairs = on!(p:
            focus on surface | surface_subtle | surface_hover | raised | well;
            focus on popover | control_hover;
            border on surface | surface_subtle | raised | well | popover | control_hover;
        );
        pairs.push((
            "waiting bubble on current document".into(),
            p.tone(Tone::Comment).tone,
            p.selected,
        ));
        for (i, color) in p.series.iter().enumerate() {
            pairs.push((format!("series {} on surface", i + 1), *color, p.surface));
        }
        for tone in Tone::ALL {
            let t = p.tone(tone);
            for (fill, c) in [
                ("surface", p.surface),
                ("surface_subtle", p.surface_subtle),
                ("popover", p.popover),
                ("well", p.well),
                ("raised", p.raised),
            ] {
                pairs.push((format!("{tone:?} on {fill}"), t.tone, c));
            }
        }
        pairs
    }

    #[test]
    fn text_and_controls_meet_wcag_contrast_in_both_schemes() {
        let mut low = Vec::new();
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let p = Palette::of(theme);
            for (pairs, least) in [(text(p), 4.5), (controls(p), 3.0)] {
                for (name, ink, fill) in pairs {
                    let ratio = contrast(ink, fill);
                    if ratio < least {
                        low.push(format!(
                            "{theme:?}: {name} is {ratio:.2}:1, under {least}:1"
                        ));
                    }
                }
            }
        }
        assert!(low.is_empty(), "{low:#?}");
    }
}

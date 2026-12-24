//! Built-in and terminal-derived palettes. Layout knows only the roles used to paint text.
use super::block::{Format, Ink};
use ratatui_core::{
    buffer::Buffer,
    style::{Color, Modifier, Style},
};

mod system;
pub(super) use system::TerminalColors;

/// Percent of the ink left around the passage in focus or behind a panel.
/// It has to recede and still be readable at a glance.
const CONTEXT_INK: u16 = 42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ThemeMode {
    Remember,
    Follow,
    Temporary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Theme {
    Light,
    Dark,
}

impl Theme {
    /// COLORFGBG ends with the background index, including in its three-field
    /// form. Use a passive hint so startup never consumes a user's keystrokes.
    pub(super) fn detect(hint: Option<&str>) -> Self {
        let index = hint.and_then(|s| s.rsplit_once(';')?.1.parse::<u8>().ok());
        match index {
            Some(7 | 15 | 231 | 245..=255) => Self::Light,
            _ => Self::Dark,
        }
    }
}

/// How much color the terminal can show. The reader always composes in RGB,
/// then converts the finished cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Depth {
    True,
    Indexed,
    None,
}

impl Depth {
    /// Terminals without 24-bit color can misread its codes as other
    /// attributes. Use 256 colors unless the environment promises more.
    pub(super) fn detect(var: impl Fn(&str) -> Option<String>) -> Self {
        let is = |name, known: &[&str]| var(name).is_some_and(|v| known.contains(&v.as_str()));
        if var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            Self::None
        } else if is("COLORTERM", &["truecolor", "24bit"])
            || is(
                "TERM_PROGRAM",
                &["iTerm.app", "WezTerm", "ghostty", "vscode", "rex", "cmux"],
            )
            // Unlike COLORTERM, TERM survives SSH.
            || is(
                "TERM",
                &["xterm-kitty", "xterm-ghostty", "alacritty", "wezterm", "foot"],
            )
            || var("TERM").is_some_and(|v| v.ends_with("-direct"))
            || var("WT_SESSION").is_some()
        {
            Self::True
        } else {
            Self::Indexed
        }
    }

    pub(super) fn apply(self, palette: &Palette, buf: &mut Buffer) {
        if self == Self::True {
            return;
        }
        for cell in &mut buf.content {
            if self == Self::Indexed {
                cell.fg = indexed(cell.fg);
                cell.bg = indexed(cell.bg);
                continue;
            }
            if cell.bg == palette.selection {
                cell.modifier.insert(Modifier::REVERSED);
            }
            // With NO_COLOR, crossterm writes an empty color code, which also
            // turns off bold and underline. Unset colors write nothing.
            cell.fg = Color::Reset;
            cell.bg = Color::Reset;
        }
    }
}

/// The nearest of the 240 fixed xterm colors. The first 16 depend on the
/// user's terminal theme, so contrast on them can't be known.
fn indexed(color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    Color::Indexed(nearest([r, g, b]).0)
}

/// Return the displayed RGB too, so contrast checks use the same rounding as paint.
fn nearest(rgb: [u8; 3]) -> (u8, [u8; 3]) {
    let distance = |other: [u8; 3]| -> u32 {
        rgb.iter()
            .zip(other)
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .sum()
    };
    // Cube levels are 0, 95, 135, 175, 215 and 255.
    let step = rgb.map(|v| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (v - 35) / 40,
    });
    let cube = step.map(|i| if i == 0 { 0 } else { 55 + 40 * i });
    // The gray ramp runs from 8 to 238 in steps of 10.
    let mean = rgb.iter().map(|&v| u16::from(v)).sum::<u16>() / 3;
    let shade = (mean.saturating_sub(3) / 10).min(23) as u8;
    let gray = [8 + 10 * shade; 3];
    if distance(gray) < distance(cube) {
        (232 + shade, gray)
    } else {
        (16 + 36 * step[0] + 6 * step[1] + step[2], cube)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Palette {
    pub theme: Theme,
    pub surface: Color,
    pub text: Color,
    pub secondary: Color,
    pub muted: Color,
    pub hairline: Color,
    pub inset: Color,
    pub violet: Color,
    pub rule: Color,
    pub progress_ahead: Color,
    pub code: Color,
    pub heading: Color,
    pub accent: Color,
    pub focus: Color,
    pub selected: Color,
    pub selection: Color,
    pub selection_text: Color,
    pub find_match: Color,
    pub comment: Color,
    pub comment_badge: Color,
    pub highlight: Color,
    pub reviewer: Color,
    pub agent: Color,
    pub success: Color,
    pub danger: Color,
    pub warning: Color,
    pub addition: Color,
    pub deletion: Color,
    pub addition_active: Color,
    pub deletion_active: Color,
}

impl Palette {
    pub(super) fn new(theme: Theme) -> Self {
        let pick = |light, dark| {
            Color::from_u32(match theme {
                Theme::Light => light,
                Theme::Dark => dark,
            })
        };
        Self {
            theme,
            surface: pick(0xfbfaf6, 0x171714),
            text: pick(0x1b1b18, 0xf1eee4),
            secondary: pick(0x4d4c46, 0xcbc7bb),
            muted: pick(0x65635b, 0xa09c91),
            hairline: pick(0xccc8bc, 0x494841),
            inset: pick(0xefede6, 0x25241f),
            violet: pick(0x713bb8, 0xb59ae1),
            rule: pick(0x77756d, 0x8f8b81),
            progress_ahead: pick(0x8c897f, 0x716f66),
            code: pick(0xe7e4da, 0x34322b),
            heading: pick(0x0e6a80, 0x5cbfd6),
            accent: pick(0x185a96, 0x76afe0),
            focus: pick(0x185a96, 0x8fc5ef),
            selected: pick(0xdbe4e9, 0x242c31),
            selection: pick(0x9ac9f5, 0x285e96),
            selection_text: pick(0x102a43, 0xffffff),
            find_match: pick(0xc9d7e1, 0x2c3841),
            comment: pick(0xa55c20, 0xdfa367),
            comment_badge: pick(0x834c1e, 0xdfa367),
            highlight: pick(0xf6dfc5, 0x4a3424),
            reviewer: pick(0x834c1e, 0xe4b686),
            agent: pick(0x0b4d5d, 0xb0e3ef),
            success: pick(0x17724f, 0x65bd95),
            danger: pick(0xad2f2f, 0xdc7777),
            warning: pick(0x9a5700, 0xd89a45),
            addition: pick(0xe4ece5, 0x1f2821),
            deletion: pick(0xf5eae6, 0x271f1c),
            // The desktop's fills for an active change: 28% over the paper.
            addition_active: pick(0xbbd4c7, 0x2d4538),
            deletion_active: pick(0xe5c1be, 0x4e3230),
        }
    }

    pub(super) fn tint(&self, ink: Ink) -> Color {
        let ink = match ink {
            Ink::Amber => Some(self.comment),
            _ => self.prose(Format::default().ink(ink)).fg,
        };
        let (Some(Color::Rgb(r, g, b)), Color::Rgb(x, y, z)) = (ink, self.surface) else {
            return self.inset;
        };
        let blend = |a: u8, b: u8| ((u16::from(a) * 9 + u16::from(b)) / 10) as u8;
        Color::Rgb(blend(x, r), blend(y, g), blend(z, b))
    }

    /// Blend the original ink (including syntax colors) toward the paper.
    pub(super) fn faded(&self, color: Color) -> Color {
        let (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) = (color, self.surface) else {
            return color;
        };
        let ink = CONTEXT_INK;
        let mix = |a: u8, b: u8| ((u16::from(a) * ink + u16::from(b) * (100 - ink)) / 100) as u8;
        Color::Rgb(mix(r, x), mix(g, y), mix(b, z))
    }

    /// The paper as a translucent RGBA pixel to fade a picture. Terminals can
    /// blend in linear light, which favors the brighter color. Aim between the
    /// two methods so a white picture never glares on dark paper, nor a dark
    /// one vanish on light paper.
    pub(super) fn veil(&self) -> Option<[u8; 4]> {
        let Color::Rgb(r, g, b) = self.surface else {
            return None;
        };
        let alpha = match self.theme {
            Theme::Light => 117,
            Theme::Dark => 184,
        };
        Some([r, g, b, alpha])
    }

    pub(super) fn menu_choice(&self) -> Style {
        Style::new().fg(self.accent).bg(self.selected).bold()
    }

    pub(super) fn prose(&self, format: Format) -> Style {
        let style = Style::new().add_modifier(format.modifiers);
        match format.ink {
            Ink::Text => style,
            Ink::Heading => style.fg(self.heading),
            Ink::Link => style.fg(self.accent),
            Ink::InlineCode => style.fg(self.secondary).bg(self.code),
            Ink::Code => style.fg(self.secondary),
            Ink::Rule => style.fg(self.rule),
            Ink::Hairline => style.fg(self.hairline),
            Ink::Accent => style.fg(self.accent),
            Ink::Violet => style.fg(self.violet),
            Ink::Green => style.fg(self.success),
            // Amber text can sit on a tint or a code background, where the
            // mark's own color is too light to read.
            Ink::Amber => style.fg(self.comment_badge),
            Ink::Red => style.fg(self.danger),
            Ink::Muted => style.fg(self.muted),
        }
    }

    pub(super) fn selection(&self) -> Style {
        Style::new()
            .fg(self.selection_text)
            .bg(self.selection)
            .bold()
    }
}

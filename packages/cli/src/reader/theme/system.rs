//! Resolve the terminal's colors into the same roles used by the built-in themes.
use super::{Color, Depth, Ink, Palette, Theme, nearest};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::reader) struct TerminalColors {
    pub background: Option<Color>,
    pub foreground: Option<Color>,
    pub ansi: [Option<Color>; 16],
}

const WHITE: Color = Color::Rgb(255, 255, 255);
const BLACK: Color = Color::Rgb(0, 0, 0);

fn mix(from: Color, to: Color, percent: u16) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) = (from, to) else {
        return from;
    };
    let blend = |a, b| ((u16::from(a) * (100 - percent) + u16::from(b) * percent) / 100) as u8;
    Color::Rgb(blend(r, x), blend(g, y), blend(b, z))
}

fn luminance(color: Color, depth: Depth) -> f64 {
    let Color::Rgb(r, g, b) = color else {
        return 0.0;
    };
    let rgb = if depth == Depth::Indexed {
        nearest([r, g, b]).1
    } else {
        [r, g, b]
    };
    let [r, g, b] = rgb.map(|channel| {
        let v = f64::from(channel) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// All text on the page must be on the same side of the entire range of
/// fills. Check the worst one, including the rounding the terminal will see.
struct Contrast {
    pole: Color,
    paper: f64,
    depth: Depth,
}

impl Contrast {
    fn new(background: Color, depth: Depth) -> Self {
        let paper = luminance(background, depth);
        let pole = if (paper + 0.05).powi(2) < 0.05 * 1.05 {
            WHITE
        } else {
            BLACK
        };
        Self { paper, pole, depth }
    }

    fn include(&mut self, color: Color) {
        let y = luminance(color, self.depth);
        self.paper = if self.pole == WHITE {
            self.paper.max(y)
        } else {
            self.paper.min(y)
        };
    }

    /// Keep a readable terminal color exactly. Move toward black or white
    /// only as far as necessary, preserving the hue.
    fn ink(&self, color: Color, minimum: f64) -> Option<Color> {
        (0..=100)
            .map(|i| mix(color, self.pole, i))
            .find(|&candidate| {
                let y = luminance(candidate, self.depth);
                if self.pole == WHITE {
                    y + 0.05 >= minimum * (self.paper + 0.05)
                } else {
                    self.paper + 0.05 >= minimum * (y + 0.05)
                }
            })
    }
}

impl TerminalColors {
    pub(in crate::reader) fn palette(&self, depth: Depth) -> Option<Palette> {
        let bg = self.background?;
        let contrast = Contrast::new(bg, depth);
        let theme = if contrast.pole == WHITE {
            Theme::Dark
        } else {
            Theme::Light
        };
        let base = Palette::new(theme);
        Some(self.adapt(base.clone(), bg, contrast).unwrap_or(base))
    }

    fn adapt(&self, mut p: Palette, bg: Color, mut contrast: Contrast) -> Option<Palette> {
        let slot = |i: usize, fallback| self.ansi[i].or(self.ansi[i ^ 8]).unwrap_or(fallback);
        let text = contrast.ink(self.foreground.unwrap_or(p.text), 4.5)?;
        let blue = contrast.ink(slot(4, p.accent), 4.5)?;
        let amber = contrast.ink(slot(3, p.comment), 4.5)?;
        let green = contrast.ink(slot(2, p.success), 4.5)?;
        let red = contrast.ink(slot(1, p.danger), 4.5)?;
        // A subtle fill can round back to the paper on a 256-color terminal.
        // Increase it just until it survives conversion.
        let fill = |ink, amount| {
            (amount..=100).map(|i| mix(bg, ink, i)).find(|&color| {
                contrast.depth != Depth::Indexed || super::indexed(color) != super::indexed(bg)
            })
        };
        p.surface = bg;
        p.inset = fill(text, 6)?;
        p.code = fill(text, 12)?;
        p.selected = fill(blue, 14)?;
        p.find_match = fill(blue, 25)?;
        p.highlight = fill(amber, 22)?;
        p.addition = fill(green, 9)?;
        p.deletion = fill(red, 9)?;
        p.addition_active = fill(green, 24)?;
        p.deletion_active = fill(red, 24)?;
        p.selection = fill(blue, 54)?;
        p.selection_text = Contrast::new(p.selection, contrast.depth).ink(text, 4.5)?;
        for paper in [
            p.inset,
            p.code,
            p.selected,
            p.find_match,
            p.highlight,
            p.addition,
            p.deletion,
            p.addition_active,
            p.deletion_active,
        ] {
            contrast.include(paper);
        }
        // Alert and footnote tints depend on the final inks. Rounding to 256
        // colors can make a tint brighter than a stronger fill. If that
        // happens, retry against the measured tint or use the built-in theme.
        for _ in 0..3 {
            let worst = contrast.paper;
            let ink = |c| contrast.ink(c, 4.5);
            p.text = ink(text)?;
            p.secondary = ink(mix(bg, p.text, 83))?;
            p.muted = ink(mix(bg, p.text, 63))?;
            p.hairline = mix(bg, p.text, 24);
            p.rule = contrast.ink(mix(bg, p.text, 55), 3.0)?;
            p.progress_ahead = p.rule;
            p.accent = ink(blue)?;
            p.focus = ink(slot(12, blue))?;
            p.heading = ink(slot(6, p.heading))?;
            p.violet = ink(slot(5, p.violet))?;
            p.comment = ink(amber)?;
            p.comment_badge = p.comment;
            p.warning = p.comment;
            p.reviewer = ink(slot(11, amber))?;
            p.agent = ink(slot(14, p.heading))?;
            p.success = ink(green)?;
            p.danger = ink(red)?;
            for role in [
                Ink::Accent,
                Ink::Amber,
                Ink::Heading,
                Ink::Violet,
                Ink::Green,
                Ink::Red,
            ] {
                contrast.include(p.tint(role));
            }
            if worst == contrast.paper {
                return Some(p);
            }
        }
        None
    }
}

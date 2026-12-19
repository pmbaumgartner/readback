//! Reading marks and the single line connecting a passage to its margin note.
use crate::theme::{
    BRACKET, BRACKET_OFFSET, BRACKET_STROKE, Palette, RAIL_GAP, radius, space, stroke,
};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

/// Join two horizontal arms with a vertical spine. The arms can face the
/// same way (a bracket) or opposite ways (a connector in the margin).
fn bends(start: Pos2, spine: f32, end: Pos2, radius: u8) -> Vec<Pos2> {
    if start.y == end.y {
        return vec![start, end];
    }
    let dy = end.y - start.y;
    let r = f32::from(radius)
        .min(dy.abs() / 2.0)
        .min((start.x - spine).abs())
        .min((end.x - spine).abs());
    let arc = |tip: Pos2, dir: f32, step: usize| {
        let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 6.0;
        pos2(
            spine + (tip.x - spine).signum() * r * (1.0 - angle.sin()),
            tip.y + dir * r * (1.0 - angle.cos()),
        )
    };
    let mut path = vec![start];
    path.extend((0..=6).map(|i| arc(start, dy.signum(), i)));
    path.extend((0..=6).rev().map(|i| arc(end, -dy.signum(), i)));
    path.push(end);
    path.dedup();
    path
}

pub(crate) enum Bracket {
    Open,
    Close,
}

impl Bracket {
    pub(crate) fn paint(&self, painter: &Painter, rect: Rect, weight: f32, ink: Color32) {
        let half = weight / 2.0;
        let inner = rect.shrink(half);
        if !inner.is_positive() {
            // Very short blocks, such as a horizontal rule.
            painter.rect_filled(rect, radius::MARK, ink);
            return;
        }
        let (spine, tip) = match self {
            Self::Open => (inner.left(), inner.right()),
            Self::Close => (inner.right(), inner.left()),
        };
        let start = pos2(tip, inner.top());
        let end = pos2(tip, inner.bottom());
        painter.line(
            bends(start, spine, end, radius::MARK),
            Stroke::new(weight, ink),
        );
        for at in [start, end] {
            painter.circle_filled(at, half, ink);
        }
    }
}

/// Only the dotted leader may extend into the blank end of a text line.
/// Any vertical travel stays inside the gutter, clear of both columns.
pub(crate) fn note_connector(painter: &Painter, line: Rect, note: Rect, p: &Palette) {
    let margin = note.left() - RAIL_GAP;
    // Meet a line at its center, but keep a whole block's note near its top.
    let y = line.center().y.min(line.top() + crate::theme::NOTE_HEAD);
    let head = note.top() + crate::theme::NOTE_HEAD;
    let target = if (head - y).abs() < space::S5 {
        y
    } else {
        head
    };
    let tip = pos2(note.left(), target);
    let clip = painter.clip_rect();
    if !clip.contains(tip) || !clip.contains(pos2(margin, y)) {
        return;
    }
    let right = (line.right() + BRACKET_OFFSET).min(margin + space::S4);
    let mark = Rect::from_min_size(
        pos2(right - BRACKET, line.top()),
        vec2(BRACKET, line.height()),
    );
    Bracket::Close.paint(painter, mark, BRACKET_STROKE, p.focus);

    let start = pos2(margin + space::S5, y);
    let first = pos2(right + space::S2, y);
    if first.x < start.x {
        painter.extend(Shape::dotted_line(
            &[first, start],
            p.focus.gamma_multiply(0.46),
            5.0,
            stroke::HAIRLINE,
        ));
    }
    let spine = margin + RAIL_GAP / 2.0;
    painter.line(
        bends(start, spine, tip, radius::NOTE),
        Stroke::new(1.25, p.focus.gamma_multiply(0.78)),
    );
    painter.circle_filled(tip, 4.5, p.surface);
    painter.circle_filled(tip, 3.0, p.focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_mirror_each_other_even_at_small_sizes() {
        for h in [3.0, 14.0, 26.0] {
            let left = bends(pos2(4.0, 0.0), 0.0, pos2(4.0, h), radius::MARK);
            let right = bends(pos2(-4.0, 0.0), 0.0, pos2(-4.0, h), radius::MARK);
            for (a, b) in left.iter().zip(right) {
                assert_eq!(*a, pos2(-b.x, b.y));
                assert!((0.0..=4.0).contains(&a.x) && (0.0..=h).contains(&a.y));
            }
        }
    }

    #[test]
    fn connectors_never_double_back_or_leave_the_margin() {
        for dy in [-150.0, -12.0, 0.0, 12.0, 150.0] {
            let path = bends(Pos2::ZERO, 12.0, pos2(36.0, dy), radius::NOTE);
            assert!(
                path.windows(2)
                    .all(|w| { w[0] != w[1] && w[0].x <= w[1].x && (w[1].y - w[0].y) * dy >= 0.0 })
            );
        }
    }
}

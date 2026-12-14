//! The window's frame, fitted back onto a screen when the displays have changed since it
//! was remembered.
use egui::{Rect, pos2, vec2};
use readback_backend::state::WindowFrame;

/// The frame as a rectangle: its outer position and inner size.
pub fn rect(frame: WindowFrame) -> Rect {
    Rect::from_min_size(pos2(frame.x, frame.y), vec2(frame.width, frame.height))
}

/// Fit a frame onto the work area holding most of it, or the first if none does.
pub fn fit(frame: WindowFrame, work_areas: &[Rect]) -> WindowFrame {
    let rect = rect(frame);
    let overlap = |a: &&Rect| {
        let i = a.intersect(rect);
        if i.is_positive() { i.area() } else { 0.0 }
    };
    let Some(area) = work_areas
        .iter()
        .filter(|a| overlap(a) > 0.0)
        .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
        .or(work_areas.first())
    else {
        return frame;
    };
    let (x, width) = fit_axis(frame.x, frame.width, area.min.x, area.width());
    let (y, height) = fit_axis(frame.y, frame.height, area.min.y, area.height());
    WindowFrame {
        x,
        y,
        width,
        height,
    }
}

fn fit_axis(position: f32, size: f32, start: f32, available: f32) -> (f32, f32) {
    let size = size.min(available);
    (position.clamp(start, start + available - size), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(x: f32, y: f32, width: f32, height: f32) -> WindowFrame {
        WindowFrame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn fitting_frames_stay_and_others_move_onto_the_screen_they_mostly_cover() {
        let left = Rect::from_min_size(pos2(-1920.0, 0.0), vec2(1920.0, 1080.0));
        let main = Rect::from_min_size(pos2(0.0, 25.0), vec2(1440.0, 875.0));
        let screens = [main, left];
        assert_eq!(
            fit(g(-1400.0, 100.0, 1000.0, 800.0), &screens),
            g(-1400.0, 100.0, 1000.0, 800.0)
        );
        assert_eq!(
            fit(g(100.0, 0.0, 1000.0, 800.0), &screens),
            g(100.0, 25.0, 1000.0, 800.0)
        );
        assert_eq!(
            fit(g(1000.0, 500.0, 3000.0, 2000.0), &screens),
            g(0.0, 25.0, 1440.0, 875.0),
            "an oversized frame shrinks to the screen"
        );
        let back = fit(g(5000.0, 5000.0, 800.0, 600.0), &screens);
        assert!(
            main.contains_rect(rect(back)) && (back.width, back.height) == (800.0, 600.0),
            "a frame on a disconnected display comes back to the main screen at its size"
        );
    }
}

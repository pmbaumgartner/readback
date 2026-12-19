//! The displays' work areas (without the menu bar and Dock), in the window system's
//! top-left logical coordinates.
use egui::Rect;

/// None when the window system cannot say; empty off the main thread, where AppKit cannot
/// be asked.
#[cfg(target_os = "macos")]
pub fn work_areas() -> Option<Vec<Rect>> {
    use egui::{pos2, vec2};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;

    let Some(mtm) = MainThreadMarker::new() else {
        return Some(vec![]);
    };
    let screens = NSScreen::screens(mtm);
    // AppKit measures from the bottom left of the first screen; flip to its top left.
    let Some(top) = screens.firstObject().map(|s| s.frame().size.height) else {
        return Some(vec![]);
    };
    let areas = screens
        .iter()
        .map(|screen| {
            let f = screen.visibleFrame();
            let y = top - f.origin.y - f.size.height;
            #[expect(clippy::cast_possible_truncation, reason = "screen points fit f32")]
            Rect::from_min_size(
                pos2(f.origin.x as f32, y as f32),
                vec2(f.size.width as f32, f.size.height as f32),
            )
        })
        .collect();
    Some(areas)
}

/// Unknown here: winit lists no monitors before the window exists, and on Wayland the
/// compositor places windows itself.
#[cfg(not(target_os = "macos"))]
pub fn work_areas() -> Option<Vec<Rect>> {
    None
}

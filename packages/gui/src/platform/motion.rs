//! The system's Reduce Motion setting.

/// Whether the reviewer asked the system to reduce motion.
#[cfg(target_os = "macos")]
pub fn reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Reduce Motion, kept in the context's data. The desktop integration sets it from
/// the system. It is off until then.
#[derive(Clone, Copy, Default)]
struct ReduceMotion(bool);

/// Whether the reviewer asked to reduce motion, as last read from the system.
pub fn is_reduced(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<ReduceMotion>(egui::Id::NULL))
        .unwrap_or_default()
        .0
}

pub fn set_reduced(ctx: &egui::Context, reduce: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, ReduceMotion(reduce)));
}

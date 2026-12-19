use egui::Id;
#[derive(Debug)]
pub(crate) struct WidgetId(pub Id);
impl Default for WidgetId {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(Id::unique((
            "widget-instance",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        )))
    }
}

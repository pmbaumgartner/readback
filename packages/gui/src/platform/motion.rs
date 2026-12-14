//! The system's Reduce Motion setting.

/// Whether the reviewer asked the system to reduce motion.
#[cfg(target_os = "macos")]
pub fn reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Whether the reviewer asked the desktop to reduce motion, as the XDG settings portal
/// last said. A background thread follows its changes; without a portal the answer
/// stays false.
#[cfg(not(target_os = "macos"))]
pub fn reduced() -> bool {
    portal::reduced()
}

#[cfg(not(target_os = "macos"))]
mod portal {
    use ashpd::desktop::settings::Settings;
    use futures_util::StreamExt;
    use std::sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    };

    /// The settings [`read`] consults, by namespace and key.
    const KEYS: [(&str, &str); 3] = [
        ("org.freedesktop.appearance", "reduced-motion"),
        ("org.gnome.desktop.interface", "enable-animations"),
        ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
    ];

    static REDUCED: AtomicBool = AtomicBool::new(false);
    static WATCH: Once = Once::new();

    pub(super) fn reduced() -> bool {
        WATCH.call_once(|| {
            let started = std::thread::Builder::new()
                .name("readback-motion".into())
                .spawn(watch);
            if let Err(e) = started {
                log::warn!("Cannot follow the desktop's Reduce Motion setting: {e}");
            }
        });
        REDUCED.load(Ordering::Relaxed)
    }

    fn watch() {
        pollster::block_on(async {
            let Ok(settings) = Settings::new().await else {
                log::info!("No settings portal; motion is not reduced.");
                return;
            };
            // Listen before the first read, so that no change falls between them.
            let changes = settings.receive_setting_changed().await;
            REDUCED.store(read(&settings).await, Ordering::Relaxed);
            let Ok(mut changes) = changes else {
                log::warn!("Cannot follow the desktop's Reduce Motion setting.");
                return;
            };
            while let Some(setting) = changes.next().await {
                if KEYS.contains(&(setting.namespace(), setting.key())) {
                    REDUCED.store(read(&settings).await, Ordering::Relaxed);
                }
            }
        });
    }

    /// The first answer among the portal's own key, GNOME's and KDE's.
    async fn read(settings: &Settings<'_>) -> bool {
        let [portal, gnome, kde] = KEYS;
        // 1 asks for reduced motion; newer portals only.
        if let Ok(value) = settings.read::<u32>(portal.0, portal.1).await {
            return value == 1;
        }
        if let Ok(enabled) = settings.read::<bool>(gnome.0, gnome.1).await {
            return !enabled;
        }
        settings
            .read::<f64>(kde.0, kde.1)
            .await
            .is_ok_and(|factor| factor <= 0.0)
    }
}

/// macOS Reduce Motion, kept in the context's data. The desktop integration sets it
/// from the system; it is off until then.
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

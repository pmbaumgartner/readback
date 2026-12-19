//! Follow the desktop's appearance and Reduce Motion through the XDG settings portal.
use super::motion;
use ashpd::desktop::settings::{ColorScheme, Settings};
use egui::{Context, RawInput, SystemTheme, Theme, ViewportCommand};
use futures_util::StreamExt;
use std::sync::mpsc::{self, Receiver, Sender};

const COLOR_SCHEME: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");
const MOTION_KEYS: [(&str, &str); 3] = [
    ("org.freedesktop.appearance", "reduced-motion"),
    ("org.gnome.desktop.interface", "enable-animations"),
    ("org.kde.kdeglobals.KDE", "AnimationDurationFactor"),
];

enum Change {
    Scheme(ColorScheme),
    ReduceMotion(bool),
}

pub(crate) struct Desktop {
    changes: Receiver<Change>,
    system_theme: Option<Theme>,
    window_theme: Option<Theme>,
}

impl Desktop {
    pub(crate) fn watch(ctx: &Context) -> Self {
        let (send, changes) = mpsc::channel();
        let repaint = ctx.clone();
        let started = std::thread::Builder::new()
            .name("readback-settings".into())
            .spawn(move || pollster::block_on(follow_settings(send, repaint)));
        if let Err(e) = started {
            log::warn!("Cannot follow desktop settings: {e}");
        }
        Self::new(ctx, changes)
    }

    fn new(ctx: &Context, changes: Receiver<Change>) -> Self {
        // Send the resolved theme in sync_window_theme, including in System mode.
        ctx.options_mut(|o| o.sync_window_theme = false);
        Self {
            changes,
            system_theme: None,
            window_theme: None,
        }
    }

    /// winit supplies no system theme on X11 or Wayland. Feed egui before it
    /// chooses the frame's style, leaving the reviewer's preference untouched.
    pub(crate) fn input(&mut self, ctx: &Context, input: &mut RawInput) {
        for change in self.changes.try_iter() {
            match change {
                Change::Scheme(scheme) => {
                    self.system_theme = Some(match scheme {
                        ColorScheme::PreferDark => Theme::Dark,
                        // GNOME reports NoPreference for its default, light desktop.
                        ColorScheme::PreferLight | ColorScheme::NoPreference => Theme::Light,
                    });
                }
                Change::ReduceMotion(reduce) => motion::set_reduced(ctx, reduce),
            }
        }
        input.system_theme = self.system_theme.or(input.system_theme);
    }

    /// egui normally sends SystemDefault for System, which winit cannot resolve
    /// here. Ask for the actual theme, including any choice in Appearance.
    pub(crate) fn sync_window_theme(&mut self, ctx: &Context) {
        let theme = ctx.theme();
        if self.window_theme == Some(theme) {
            return;
        }
        self.window_theme = Some(theme);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(match theme {
            Theme::Dark => SystemTheme::Dark,
            Theme::Light => SystemTheme::Light,
        }));
    }
}

async fn follow_settings(send: Sender<Change>, ctx: Context) {
    let changed = |change| {
        if send.send(change).is_ok() {
            ctx.request_repaint();
        }
    };
    let Ok(settings) = Settings::new().await else {
        log::info!("No settings portal.");
        return;
    };
    // Listen before the first read, so that no change falls between them.
    let changes = settings.receive_setting_changed().await;
    if let Ok(scheme) = settings.color_scheme().await {
        changed(Change::Scheme(scheme));
    }
    changed(Change::ReduceMotion(reduced(&settings).await));
    let Ok(mut changes) = changes else {
        log::warn!("Cannot follow desktop settings.");
        return;
    };
    while let Some(setting) = changes.next().await {
        let key = (setting.namespace(), setting.key());
        if key == COLOR_SCHEME {
            if let Ok(scheme) = settings.color_scheme().await {
                changed(Change::Scheme(scheme));
            }
        } else if MOTION_KEYS.contains(&key) {
            changed(Change::ReduceMotion(reduced(&settings).await));
        }
    }
}

/// The first answer among the portal's own key, GNOME's and KDE's.
async fn reduced(settings: &Settings<'_>) -> bool {
    let [portal, gnome, kde] = MOTION_KEYS;
    // 1 asks for reduced motion on newer portals.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences;
    use readback_backend::state::Appearance;

    #[test]
    fn system_follows_the_desktop_and_the_window_follows_the_chosen_theme() {
        let ctx = Context::default();
        preferences::set(&ctx, Default::default());
        let (send, changes) = mpsc::channel();
        let mut desktop = Desktop::new(&ctx, changes);
        let mut frame = |expected: Theme, command: Option<SystemTheme>| {
            let mut input = RawInput::default();
            desktop.input(&ctx, &mut input);
            let mut output = ctx.run_ui(input, |ui| desktop.sync_window_theme(ui.ctx()));
            output.textures_delta.clear();
            assert_eq!(ctx.theme(), expected);
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            let themes: Vec<_> = commands
                .iter()
                .filter_map(|cmd| match cmd {
                    ViewportCommand::SetTheme(theme) => Some(*theme),
                    _ => None,
                })
                .collect();
            assert_eq!(themes, command.as_slice());
        };
        let report = |scheme| send.send(Change::Scheme(scheme)).unwrap();
        report(ColorScheme::NoPreference);
        frame(Theme::Light, Some(SystemTheme::Light));
        report(ColorScheme::PreferDark);
        frame(Theme::Dark, Some(SystemTheme::Dark));
        frame(Theme::Dark, None);
        assert_eq!(preferences::get(&ctx).appearance, Appearance::System);

        preferences::update(&ctx, |p| p.appearance = Appearance::Light);
        frame(Theme::Light, Some(SystemTheme::Light));
        report(ColorScheme::PreferLight);
        frame(Theme::Light, None);
        report(ColorScheme::PreferDark);
        frame(Theme::Light, None);
        preferences::update(&ctx, |p| p.appearance = Appearance::System);
        frame(Theme::Dark, Some(SystemTheme::Dark));

        preferences::update(&ctx, |p| p.appearance = Appearance::Dark);
        report(ColorScheme::PreferLight);
        frame(Theme::Dark, None);
        preferences::update(&ctx, |p| p.appearance = Appearance::System);
        frame(Theme::Light, Some(SystemTheme::Light));
    }

    #[test]
    fn motion_updates_leave_the_native_theme_alone_without_a_portal_scheme() {
        let ctx = Context::default();
        let (send, changes) = mpsc::channel();
        let mut desktop = Desktop::new(&ctx, changes);
        let mut input = RawInput {
            system_theme: Some(Theme::Light),
            ..Default::default()
        };
        for reduced in [true, false] {
            send.send(Change::ReduceMotion(reduced)).unwrap();
            desktop.input(&ctx, &mut input);
            assert_eq!(motion::is_reduced(&ctx), reduced);
            assert_eq!(input.system_theme, Some(Theme::Light));
        }
    }
}

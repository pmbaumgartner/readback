//! The reviewer's preferences in this window: loaded once from app state, read and
//! changed through the context, and saved by the app when they change.
use egui::{Context, Id, ThemePreference};
use readback_backend::state::{Appearance, Preferences};

fn id() -> Id {
    Id::NULL.with("readback-preferences")
}

pub(crate) fn get(ctx: &Context) -> Preferences {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

/// Take these preferences, following their color scheme.
pub(crate) fn set(ctx: &Context, preferences: Preferences) {
    ctx.set_theme(match preferences.appearance {
        Appearance::System => ThemePreference::System,
        Appearance::Light => ThemePreference::Light,
        Appearance::Dark => ThemePreference::Dark,
    });
    ctx.data_mut(|d| d.insert_temp(id(), preferences));
}

pub(crate) fn update(ctx: &Context, change: impl FnOnce(&mut Preferences)) {
    let mut preferences = get(ctx);
    change(&mut preferences);
    set(ctx, preferences);
}

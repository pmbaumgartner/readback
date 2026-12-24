use readback_backend::{
    events::Registry,
    profile::{self, Package, Profile},
    socket,
    state::Store,
};
use readback_gui::{
    App,
    platform::{geometry, log_file, menu::Menu, screens},
    shell::Shell,
    theme::{WINDOW, WINDOW_MIN},
};
use std::{path::PathBuf, time::Duration};

/// The running app's profile: its package's identifier, or outside a package the
/// development profile for debug builds and production otherwise. Also whether it runs
/// from a package.
fn current_profile() -> anyhow::Result<(Profile, bool)> {
    let package = Package::current()?;
    let kind = match &package {
        Some(package) => package.kind,
        None if cfg!(debug_assertions) => profile::Kind::Development,
        None => profile::Kind::Production,
    };
    Ok((Profile::new(kind)?, package.is_some()))
}

/// The icon eframe gives the window and, on macOS, the Dock while the app runs. Without
/// one eframe uses its own logo. A macOS app keeps its bundle's icon (an empty icon
/// tells eframe to leave it); everywhere else the app sets its own.
fn icon(packaged: bool) -> egui::IconData {
    if cfg!(target_os = "macos") && packaged {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_else(|e| {
        log::warn!("The window icon is unreadable: {e}");
        egui::IconData::default()
    })
}

/// Documents named on the command line, made absolute.
fn launch_paths() -> Vec<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_default();
    std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .map(|arg| cwd.join(arg))
        .collect()
}

/// End the app before its window opens.
fn fail(e: &anyhow::Error) -> ! {
    eprintln!("Readback cannot start: {e:#}");
    std::process::exit(1);
}

fn main() -> eframe::Result {
    let (profile, packaged) = current_profile().unwrap_or_else(|e| fail(&e));
    log_file::install(&profile.log_dir);
    let open = launch_paths();
    // A second launch hands its documents to the running app and ends, failing when the
    // app could not open one of them.
    let socket = profile.socket();
    let wait = Duration::from_secs(2);
    if let Ok(status) = socket::status(&socket, wait) {
        if !status.compatible() {
            fail(&anyhow::anyhow!(
                "An incompatible version of Readback Desktop is running. Quit it and try again."
            ));
        }
        let mut rejected = false;
        for path in &open {
            if socket::open(&socket, path, wait).is_err() {
                log::error!("The running app could not open {}", path.display());
                eprintln!("Readback could not open {}", path.display());
                rejected = true;
            }
        }
        if rejected {
            std::process::exit(1);
        }
        return Ok(());
    }
    let registry = Registry::new().unwrap_or_else(|e| fail(&e));
    #[cfg(target_os = "macos")]
    readback_gui::platform::apple_events::listen(registry.clone());
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(profile.kind.name())
        .with_inner_size(WINDOW)
        .with_min_inner_size(WINDOW_MIN)
        // Wayland and X11 match the window to the desktop entry by this.
        .with_app_id(profile.kind.identifier().to_owned())
        .with_icon(std::sync::Arc::new(icon(packaged)));
    // Where the screens are unknown, only the size is restored.
    let saved = Store::new(&profile.data_dir)
        .read()
        .ok()
        .and_then(|s| s.window);
    match (saved, screens::work_areas()) {
        (Some(saved), Some(areas)) => {
            let fitted = geometry::rect(geometry::fit(saved, &areas));
            viewport = viewport
                .with_position(fitted.min)
                .with_inner_size(fitted.size());
        }
        (Some(saved), None) => viewport = viewport.with_inner_size(geometry::rect(saved).size()),
        (None, _) => {}
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let title = profile.kind.name();
    let data_dir = profile.data_dir;
    let server = socket::listen(&socket, registry.clone(), env!("CARGO_PKG_VERSION"))
        .unwrap_or_else(|e| {
            log::error!("Cannot own the app socket: {e:#}");
            fail(&e)
        });
    eframe::run_native(
        "Readback",
        options,
        Box::new(move |cc| {
            let app = App::new(&cc.egui_ctx, data_dir, registry.clone(), &open);
            let menu = Menu::install(&cc.egui_ctx, title);
            Ok(Box::new(Shell::new(app, menu, server)))
        }),
    )
}

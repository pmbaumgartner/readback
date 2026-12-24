use egui::Context;
use std::{path::PathBuf, sync::mpsc, thread};

/// Send the chosen Markdown paths, or an empty list on cancellation.
pub(crate) fn open(ctx: &Context, chosen: mpsc::Sender<Vec<PathBuf>>) {
    let ctx = ctx.clone();
    dispatch(move || {
        let paths = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown"])
            .pick_files()
            .unwrap_or_default();
        if chosen.send(paths).is_ok() {
            ctx.request_repaint();
        }
    });
}

/// Keep AppKit on the main thread. Wait for the XDG chooser on a worker
/// so the window can keep drawing.
fn dispatch(pick: impl FnOnce() + Send + 'static) {
    if cfg!(target_os = "macos") {
        pick();
    } else if let Err(e) = thread::Builder::new()
        .name("readback-open".into())
        .spawn(pick)
    {
        log::error!("The Open dialog could not start: {e}");
    }
}

#[test]
fn only_appkit_uses_the_calling_thread() {
    let caller = thread::current().id();
    let (send, receive) = mpsc::channel();
    dispatch(move || send.send(thread::current().id()).unwrap());
    assert_eq!(receive.recv().unwrap() == caller, cfg!(target_os = "macos"));
}

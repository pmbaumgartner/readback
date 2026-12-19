//! Quitting through AppKit. An eframe app that leaves by closing its window has eframe drop
//! the window while AppKit's run loop still runs, and a display cycle after that can reach
//! the view that is gone (on Touch Bar Macs, `-[_NSTouchBarFinderObservation invalidate]`
//! throws). `-[NSApplication terminate:]` ends the process before another cycle runs.
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

/// Send `terminate:` from the main queue once the current event is handled. Called from
/// inside winit's event handler, `terminate:` would make winit deliver its exit event while
/// it handles another. From the main queue winit is idle: its `applicationWillTerminate:`
/// runs eframe's exit (`on_exit`), and AppKit ends the process.
pub fn terminate_later() {
    DispatchQueue::main().exec_async(|| {
        // The main queue runs on the main thread.
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    });
}

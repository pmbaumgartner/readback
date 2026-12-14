//! Warnings and errors, appended to `readback.log` in the profile's log directory.
use parking_lot::Mutex;
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

struct FileLog(Mutex<File>);

impl log::Log for FileLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info && metadata.target().starts_with("readback")
    }
    fn log(&self, record: &log::Record<'_>) {
        // Inspection on port zero reports the OS-assigned address here. The agent
        // must attach to that window, never guess at a running app's port.
        #[cfg(feature = "inspection")]
        if record.target().starts_with("egui_inspection") || record.target() == "eframe" {
            eprintln!("{}", record.args());
            return;
        }
        if !self.enabled(record.metadata()) {
            return;
        }
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut file = self.0.lock();
        let _ = writeln!(
            file,
            "{seconds} {} {}: {}",
            record.level(),
            record.target(),
            record.args()
        );
    }
    fn flush(&self) {
        let _ = self.0.lock().flush();
    }
}

/// Send the app's log to the log directory; without one the log is dropped.
pub fn install(dir: &Path) {
    let file = std::fs::create_dir_all(dir).and_then(|()| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("readback.log"))
    });
    match file {
        Ok(file) => {
            if log::set_boxed_logger(Box::new(FileLog(Mutex::new(file)))).is_ok() {
                log::set_max_level(log::LevelFilter::Info);
            }
        }
        Err(e) => eprintln!("Readback cannot write its log: {e}"),
    }
}

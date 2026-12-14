//! Log of the companion app: %LOCALAPPDATA%\MixxxAccess\logs\app.log, or
//! logs\app.log next to the exe of a portable copy
//! (recreated on every start). Release builds have no console window, so
//! this is where errors and spoken text end up; lines are also printed to
//! stdout for development and tests.

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

static LOG: Mutex<Option<(File, Instant)>> = Mutex::new(None);

/// Also passed to the plugin (MIXXXACCESS_LOG_DIR) for its plugin.log.
pub fn log_dir() -> PathBuf {
    if let Some(dir) = crate::config::portable_dir() {
        return dir.join("logs");
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("MixxxAccess").join("logs")
}

pub fn init() {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(file) = File::create(dir.join("app.log")) {
        *LOG.lock().unwrap() = Some((file, Instant::now()));
    }
    line(format!("Mixxx Access {}", env!("CARGO_PKG_VERSION")));
    if let Some(dir) = crate::config::portable_dir() {
        line(format!("portable: settings and logs in {}", dir.display()));
    }
}

pub fn line(message: impl AsRef<str>) {
    let message = message.as_ref();
    println!("{message}");
    if let Some((file, started)) = LOG.lock().unwrap().as_mut() {
        let _ = writeln!(file, "[{:8.3}] {message}", started.elapsed().as_secs_f64());
    }
}

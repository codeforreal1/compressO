//! Native file + stderr logger for CompressO (`CompressO.log` in `app_log_dir()`).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::core::paths::app_log_dir;

struct FileLogger {
    file: Mutex<Option<std::fs::File>>,
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("[{}] [{}] {}\n", record.level(), record.target(), record.args());
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut f) = *guard {
                let _ = f.write_all(line.as_bytes());
            }
        }
        #[cfg(not(compresso_release))]
        {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut f) = *guard {
                let _ = f.flush();
            }
        }
    }
}

static LOGGER: OnceLock<FileLogger> = OnceLock::new();

pub fn log_file_path() -> Result<PathBuf, String> {
    app_log_dir()
        .map(|d| d.join("CompressO.log"))
        .ok_or_else(|| "Log directory unavailable".to_string())
}

pub fn init_logging() -> Option<PathBuf> {
    let dir = app_log_dir()?;
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("CompressO.log");
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok();
    let logger = LOGGER.get_or_init(|| FileLogger {
        file: Mutex::new(file),
    });
    let _ = log::set_logger(logger);
    log::set_max_level(LevelFilter::Info);
    log::info!(
        "CompressO started (os={}, arch={})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    Some(log_path)
}

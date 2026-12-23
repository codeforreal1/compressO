//! Native OS directory resolution, atomic file writes, and desktop shell actions.
//!
//! Identifiers match `AGENTS.md`:
//! - Debug builds use `com.compresso.dev` so development data never mixes with installed app data.
//! - Release builds use `com.compresso.app`.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(compresso_release)]
pub const APP_IDENTIFIER: &str = "com.compresso.app";
#[cfg(not(compresso_release))]
pub const APP_IDENTIFIER: &str = "com.compresso.dev";

/// User home directory (`$HOME` on Unix, `%USERPROFILE%` on Windows).
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// Application data directory (`settings.json`, `presets.json`, `history.json`, `ui_preferences.json`).
pub fn app_data_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("COMPRESSO_DATA_DIR") {
        return Some(PathBuf::from(override_dir));
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| {
            h.join("Library")
                .join("Application Support")
                .join(APP_IDENTIFIER)
        })
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|d| d.join(APP_IDENTIFIER))
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".local").join("share")))
            .map(|d| d.join(APP_IDENTIFIER))
    }
}

/// Application cache directory (temporary compressed outputs, thumbnails, waveforms).
pub fn app_cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Caches").join(APP_IDENTIFIER))
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join(APP_IDENTIFIER).join("cache"))
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".cache")))
            .map(|d| d.join(APP_IDENTIFIER))
    }
}

/// Application log directory (`CompressO_*.log`).
pub fn app_log_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Logs").join(APP_IDENTIFIER))
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join(APP_IDENTIFIER).join("logs"))
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        app_data_dir().map(|d| d.join("logs"))
    }
}

/// Write UTF-8 text atomically via a `.tmp` sibling and rename.
pub fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("write temp failed: {e}"))?;
    if let Err(rename_err) = std::fs::rename(&tmp, path) {
        std::fs::write(path, text)
            .map_err(|fallback_err| format!("rename failed ({rename_err}); fallback failed ({fallback_err})"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(())
}

/// Open a local folder or file in the OS default handler (Finder / Explorer / xdg-open).
pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(path).status();
    #[cfg(target_os = "windows")]
    let status = Command::new("explorer").arg(path).status();
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let status = Command::new("xdg-open").arg(path).status();

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("OS open exited with {s}")),
        Err(e) => Err(format!("Could not open path: {e}")),
    }
}

/// Reveal a file in Finder / Explorer / file manager.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg("-R").arg(path).status();
    #[cfg(target_os = "windows")]
    let status = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .status();
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let status = {
        let dir = path.parent().unwrap_or(path);
        Command::new("xdg-open").arg(dir).status()
    };

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("Reveal exited with {s}")),
        Err(e) => Err(format!("Could not reveal path: {e}")),
    }
}

/// Open macOS System Settings -> Privacy & Security -> Files & Folders.
pub fn open_files_access_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// Open an external `https://` URL in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(url).status();
    #[cfg(target_os = "windows")]
    let status = Command::new("cmd").args(["/C", "start", "", url]).status();
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let status = Command::new("xdg-open").arg(url).status();

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("Open URL exited with {s}")),
        Err(e) => Err(format!("Could not open URL: {e}")),
    }
}

/// Open (and create if missing) the CompressO logs folder.
pub fn open_logs_folder() -> Result<PathBuf, String> {
    let dir = app_log_dir().ok_or_else(|| "Log directory unavailable".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create log dir: {e}"))?;
    open_path(&dir)?;
    Ok(dir)
}

/// Delete all temporary files inside CompressO's cache directory.
/// Returns `(files_deleted, bytes_freed)`.
pub fn clear_cache_dir() -> Result<(usize, u64), String> {
    let app = crate::core::host::AppHandle::new();
    if let Some(reason) = crate::sys::fs_ops::cache_clear_block_reason(&app) {
        return Err(reason.to_string());
    }
    let dir = app_cache_dir().ok_or_else(|| "Cache directory unavailable".to_string())?;
    if !dir.exists() {
        return Ok((0, 0));
    }
    let mut files = 0usize;
    let mut bytes = 0u64;
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("Could not read cache dir: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                bytes = bytes.saturating_add(dir_size(&p));
                if std::fs::remove_dir_all(&p).is_ok() {
                    files += 1;
                }
            } else {
                bytes = bytes.saturating_add(meta.len());
                if std::fs::remove_file(&p).is_ok() {
                    files += 1;
                }
            }
        }
    }
    Ok((files, bytes))
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    total = total.saturating_add(dir_size(&p));
                } else {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

/// Format bytes into a human-readable string (e.g. `1.24 MB`, `3.79 GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Logical CPU count on this machine (minimum 1).
pub fn cpu_thread_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_profile() {
        #[cfg(compresso_release)]
        assert_eq!(APP_IDENTIFIER, "com.compresso.app");
        #[cfg(not(compresso_release))]
        assert_eq!(APP_IDENTIFIER, "com.compresso.dev");
    }
}

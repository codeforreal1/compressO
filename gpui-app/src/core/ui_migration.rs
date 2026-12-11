//! One-time, graceful migration of UI-only appearance preferences from Tauri's WebView
//! `localStorage` into native GPUI `ui_preferences.json`.
//!
//! Runs once on first GPUI launch when `ui_preferences.json` does not exist yet:
//! - **macOS (WKWebView)**: reads `~/Library/WebKit/<id>/WebsiteData/.../localstorage.sqlite3`
//!   (and legacy `WebsiteData/LocalStorage/*.localstorage`) in read-only mode.
//! - **Linux (WebKitGTK)**: reads `$XDG_DATA_HOME/<id>/.../*.sqlite3` / `*.localstorage`.
//! - **Windows (WebView2 / Chromium LevelDB)**: scans `%LOCALAPPDATA%\<id>\EBWebView\Default\Local Storage\leveldb\*.{ldb,log}`.
//!
//! Migrates the 5 UI-only keys (`theme`, `primaryColor`, `tintedWindow`, `tintOpacity`, `language`).
//! Domain settings (`settings.json`), presets (`presets.json`), and history (`history.json`) are
//! already shared directly in `app_data_dir` with identical schemas.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::paths::{home_dir, APP_IDENTIFIER};
use super::settings::UiPreferences;

const UI_KEYS: [&str; 5] = [
    "theme",
    "primaryColor",
    "tintedWindow",
    "tintOpacity",
    "language",
];

/// Attempts to read Tauri's WebView `localStorage` for the 5 UI-only preferences.
/// Returns `Some(UiPreferences)` if at least one key was found; never errors or panics.
pub fn read_tauri_ui_preferences() -> Option<UiPreferences> {
    let map = read_platform_local_storage();
    if map.is_empty() {
        return None;
    }
    let prefs = prefs_from_map(&map);
    log::info!(
        "[migration] Migrated {} UI preference(s) from Tauri WebView localStorage (theme={}, lang={}, tinted={})",
        map.len(),
        prefs.theme,
        prefs.language,
        prefs.tinted_window
    );
    Some(prefs)
}

fn prefs_from_map(map: &HashMap<String, String>) -> UiPreferences {
    let mut prefs = UiPreferences::default();

    if let Some(lang) = map.get("language") {
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            prefs.language = trimmed.to_string();
        }
    }

    if let Some(theme) = map.get("theme") {
        match theme.trim().to_ascii_lowercase().as_str() {
            "light" => prefs.theme = "light".to_string(),
            "dark" => prefs.theme = "dark".to_string(),
            "system" => prefs.theme = "system".to_string(),
            _ => {}
        }
    }

    if let Some(color) = map.get("primaryColor") {
        if let Some(rgb) = parse_primary_color(color) {
            prefs.primary_color = rgb;
        }
    }

    if let Some(tinted) = map.get("tintedWindow") {
        prefs.tinted_window = tinted.trim().eq_ignore_ascii_case("true");
    }

    if let Some(opacity) = map.get("tintOpacity") {
        let cleaned = opacity.trim().trim_matches(|c| c == '\'' || c == '"');
        if let Ok(val) = cleaned.parse::<f64>() {
            prefs.tint_opacity = val.clamp(30.0, 100.0);
        }
    }

    prefs
}

/// Parses Tauri's `primaryColor` value (`"255 132 0"`, `"rgb(255, 132, 0)"`, or `"#ff8400"`).
fn parse_primary_color(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
        return None;
    }
    let inner = s
        .strip_prefix("rgb(")
        .and_then(|v| v.strip_suffix(')'))
        .unwrap_or(s);
    let nums: Vec<u8> = inner
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|tok| !tok.is_empty())
        .filter_map(|tok| tok.parse::<u8>().ok())
        .collect();
    if nums.len() == 3 {
        Some((nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

/// Decodes WebKit `ItemTable.value` BLOB bytes (UTF-16LE on macOS/Linux WebKit, with UTF-8 fallback).
fn decode_webkit_value(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    // WebKit stores localStorage values as UTF-16LE (even byte length; ASCII chars have 0x00 high byte).
    if bytes.len() % 2 == 0 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let has_utf16_ascii = bytes.chunks_exact(2).any(|pair| pair[1] == 0 && pair[0] != 0);
        if has_utf16_ascii {
            if let Ok(s) = String::from_utf16(&units) {
                return Some(s);
            }
        }
    }
    std::str::from_utf8(bytes).ok().map(String::from)
}

fn hex_to_bytes(hex: &str) -> Option<Vec<u8>> {
    let hex = hex.trim();
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        let b = u8::from_str_radix(&hex[i..i + 2], 16).ok()?;
        out.push(b);
    }
    Some(out)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn query_sqlite_local_storage(db_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let sql = "SELECT key, hex(value) FROM ItemTable WHERE key IN ('theme','primaryColor','tintedWindow','tintOpacity','language');";
    let output = std::process::Command::new("sqlite3")
        .arg("-readonly")
        .arg(db_path)
        .arg(sql)
        .output();
    let Ok(out) = output else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let Some((key, hex_val)) = line.split_once('|') else {
            continue;
        };
        if !UI_KEYS.contains(&key) {
            continue;
        }
        if let Some(bytes) = hex_to_bytes(hex_val) {
            if let Some(decoded) = decode_webkit_value(&bytes) {
                map.insert(key.to_string(), decoded);
            }
        }
    }
    map
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn find_sqlite_dbs_recursive(root: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || !root.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_sqlite_dbs_recursive(&path, max_depth - 1, out);
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name == "localstorage.sqlite3" || name.ends_with(".localstorage") {
                out.push(path);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn read_platform_local_storage() -> HashMap<String, String> {
    let Some(home) = home_dir() else {
        return HashMap::new();
    };
    let webkit_root = home
        .join("Library")
        .join("WebKit")
        .join(APP_IDENTIFIER)
        .join("WebsiteData");
    let mut dbs = Vec::new();
    find_sqlite_dbs_recursive(&webkit_root, 5, &mut dbs);
    // Prefer newest modified DB so we pick the active Tauri origin first.
    dbs.sort_by_key(|p| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .map(std::cmp::Reverse)
    });
    for db in dbs {
        let map = query_sqlite_local_storage(&db);
        if !map.is_empty() {
            return map;
        }
    }
    HashMap::new()
}

#[cfg(target_os = "linux")]
fn read_platform_local_storage() -> HashMap<String, String> {
    let mut roots = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        roots.push(PathBuf::from(&xdg).join(APP_IDENTIFIER));
        roots.push(PathBuf::from(&xdg).join("webkitgtk"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".local").join("share").join(APP_IDENTIFIER));
        roots.push(home.join(".local").join("share").join("webkitgtk"));
        roots.push(home.join(".cache").join(APP_IDENTIFIER));
    }
    let mut dbs = Vec::new();
    for root in roots {
        find_sqlite_dbs_recursive(&root, 5, &mut dbs);
    }
    dbs.sort_by_key(|p| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .map(std::cmp::Reverse)
    });
    for db in dbs {
        let map = query_sqlite_local_storage(&db);
        if !map.is_empty() {
            return map;
        }
    }
    HashMap::new()
}

/// Scans Chromium/WebView2 LevelDB `.ldb` / `.log` raw bytes for CompressO's 5 UI keys.
/// Chromium encodes localStorage keys as `<origin>\x00\x01<key>` followed shortly by a length-prefixed
/// value starting with `\x01` (Latin-1/UTF-8) or `\x00` (UTF-16LE).
fn scan_chromium_leveldb_bytes(data: &[u8], out: &mut HashMap<String, String>) {
    let origin_markers: [&[u8]; 2] = [b"tauri.localhost\x00\x01", b"localhost:3001\x00\x01"];
    for marker in origin_markers {
        let mut pos = 0;
        while pos + marker.len() < data.len() {
            let Some(rel) = data[pos..]
                .windows(marker.len())
                .position(|w| w == marker)
            else {
                break;
            };
            let key_start = pos + rel + marker.len();
            pos = key_start;
            for key in UI_KEYS {
                let kb = key.as_bytes();
                if data[key_start..].starts_with(kb) {
                    let after_key = key_start + kb.len();
                    // In LevelDB `.log` / `.ldb` entries, the value starts after a small varint
                    // (1..12 bytes) with a 0x01 (UTF-8) or 0x00 (UTF-16LE) encoding tag.
                    if let Some(val) = extract_leveldb_value(&data[after_key..], key) {
                        out.insert(key.to_string(), val);
                    }
                    break;
                }
            }
        }
    }
}

fn extract_leveldb_value(tail: &[u8], key: &str) -> Option<String> {
    let search_limit = tail.len().min(16);
    for i in 0..search_limit {
        let tag = tail[i];
        if tag == 0x01 {
            // Length is usually stored in the byte right before the tag in LevelDB log/sst records
            let raw_slice = &tail[i + 1..tail.len().min(i + 1 + 64)];
            let end = raw_slice
                .iter()
                .position(|&b| b < 0x20 || b == 0x7f)
                .unwrap_or(raw_slice.len());
            if end > 0 {
                if let Ok(s) = std::str::from_utf8(&raw_slice[..end]) {
                    if is_plausible_value(key, s) {
                        return Some(s.to_string());
                    }
                }
            }
        }
    }
    None
}

fn is_plausible_value(key: &str, value: &str) -> bool {
    let v = value.trim();
    match key {
        "theme" => matches!(v, "light" | "dark" | "system"),
        "tintedWindow" => matches!(v, "true" | "false"),
        "tintOpacity" => v.parse::<f64>().is_ok_and(|n| (10.0..=100.0).contains(&n)),
        "primaryColor" => parse_primary_color(v).is_some(),
        "language" => (2..=8).contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        _ => false,
    }
}

#[cfg(target_os = "windows")]
fn read_platform_local_storage() -> HashMap<String, String> {
    let mut dirs = Vec::new();
    for env_key in ["LOCALAPPDATA", "APPDATA"] {
        if let Ok(base) = std::env::var(env_key) {
            dirs.push(
                PathBuf::from(base)
                    .join(APP_IDENTIFIER)
                    .join("EBWebView")
                    .join("Default")
                    .join("Local Storage")
                    .join("leveldb"),
            );
        }
    }
    let mut out = HashMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("ldb") | Some("log")
                )
            })
            .collect();
        // Process oldest → newest so newer log writes overwrite older SST values.
        files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        for file in files {
            if let Ok(bytes) = std::fs::read(&file) {
                scan_chromium_leveldb_bytes(&bytes, &mut out);
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn read_platform_local_storage() -> HashMap<String, String> {
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_webkit_utf16le_values() {
        let light_utf16: Vec<u8> = "light".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode_webkit_value(&light_utf16).as_deref(), Some("light"));

        let color_utf16: Vec<u8> = "255 132 0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(
            decode_webkit_value(&color_utf16).as_deref(),
            Some("255 132 0")
        );
    }

    #[test]
    fn parses_all_primary_color_formats() {
        assert_eq!(parse_primary_color("255 132 0"), Some((255, 132, 0)));
        assert_eq!(parse_primary_color("rgb(12, 34, 56)"), Some((12, 34, 56)));
        assert_eq!(parse_primary_color("#ff8400"), Some((255, 132, 0)));
        assert_eq!(parse_primary_color("invalid"), None);
    }

    #[test]
    fn scans_windows_webview2_leveldb_records() {
        let mut fake_ldb = Vec::new();
        fake_ldb.extend_from_slice(b"_http://tauri.localhost\x00\x01theme\x00\x06\x01light\x00");
        fake_ldb.extend_from_slice(b"_http://tauri.localhost\x00\x01tintedWindow\x00\x05\x01true\x00");
        fake_ldb.extend_from_slice(b"_http://tauri.localhost\x00\x01tintOpacity\x00\x03\x0160\x00");
        fake_ldb.extend_from_slice(b"_http://tauri.localhost\x00\x01primaryColor\x00\x0a\x0110 20 30\x00");
        fake_ldb.extend_from_slice(b"_http://tauri.localhost\x00\x01language\x00\x03\x01ja\x00");

        let mut map = HashMap::new();
        scan_chromium_leveldb_bytes(&fake_ldb, &mut map);
        let prefs = prefs_from_map(&map);
        assert_eq!(prefs.theme, "light");
        assert!(prefs.tinted_window);
        assert_eq!(prefs.tint_opacity, 60.0);
        assert_eq!(prefs.primary_color, (10, 20, 30));
        assert_eq!(prefs.language, "ja");
    }
}

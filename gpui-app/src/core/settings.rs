//! Native persisted domain settings (`app_data_dir/settings.json`) and UI
//! appearance preferences (`app_data_dir/ui_preferences.json`).
//!
//! Schema is 1:1 compatible with `src-tauri/src/core/settings.rs`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::paths::{app_data_dir, write_atomically};
use crate::ui::theme_switcher::ThemePreference;
use crate::ui::tokens::DEFAULT_PRIMARY_RGB;

const SETTINGS_FILE: &str = "settings.json";
const UI_PREFS_FILE: &str = "ui_preferences.json";
const SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_FILE_NAME_TEMPLATE: &str = "compressO-{name}";
const DEFAULT_PRESET_CHOICE: &str = "default";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SaveLocation {
    #[default]
    SameFolder,
    Ask,
    FixedFolder,
}

impl SaveLocation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SameFolder => "sameFolder",
            Self::Ask => "ask",
            Self::FixedFolder => "fixedFolder",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "ask" => Self::Ask,
            "fixedFolder" => Self::FixedFolder,
            _ => Self::SameFolder,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WatchedFolderPresetIds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredWatchedFolder {
    pub id: String,
    pub path: String,
    pub is_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_ids: Option<WatchedFolderPresetIds>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct DomainSettings {
    pub output_file_name_template: String,
    pub save_location: SaveLocation,
    pub save_folder: Option<String>,
    pub preserve_folder_structure: bool,
    pub save_larger_outputs: bool,
    pub replace_original_files: bool,
    pub copy_output_to_clipboard: bool,
    pub copy_batch_output_to_clipboard: bool,
    pub show_menu_bar_icon: bool,
    pub watch_clipboard: bool,
    pub play_completion_sound: bool,
    pub enable_audio_waveforms: bool,
    pub auto_compress: bool,
    pub drop_zone_video_preset_id: String,
    pub drop_zone_image_preset_id: String,
    pub drop_zone_audio_preset_id: String,
    pub drop_zone_document_preset_id: String,
    pub watched_folders: Vec<StoredWatchedFolder>,
    pub use_hardware_acceleration: bool,
    pub cpu_thread_limit: Option<usize>,
    pub retry_target_size_on_cpu: bool,
    pub enable_video_previews: bool,
    pub prevent_sleep_while_compressing: bool,
    pub keep_screen_on_while_compressing: bool,
    pub open_in_menu_bar_only: bool,
    pub open_at_login: bool,
}

impl Default for DomainSettings {
    fn default() -> Self {
        Self {
            output_file_name_template: String::from(DEFAULT_FILE_NAME_TEMPLATE),
            save_location: SaveLocation::SameFolder,
            save_folder: None,
            preserve_folder_structure: true,
            save_larger_outputs: true,
            replace_original_files: false,
            copy_output_to_clipboard: false,
            copy_batch_output_to_clipboard: true,
            show_menu_bar_icon: true,
            watch_clipboard: false,
            play_completion_sound: false,
            enable_audio_waveforms: true,
            auto_compress: false,
            drop_zone_video_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_image_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_audio_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_document_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            watched_folders: Vec::new(),
            use_hardware_acceleration: true,
            cpu_thread_limit: None,
            retry_target_size_on_cpu: true,
            enable_video_previews: true,
            prevent_sleep_while_compressing: true,
            keep_screen_on_while_compressing: false,
            open_in_menu_bar_only: false,
            open_at_login: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsEnvelope {
    schema_version: u32,
    settings: DomainSettings,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPreferences {
    pub language: String,
    pub theme: String,
    pub primary_color: (u8, u8, u8),
    pub tinted_window: bool,
    pub tint_opacity: f64,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: "dark".to_string(),
            primary_color: DEFAULT_PRIMARY_RGB,
            tinted_window: false,
            tint_opacity: 75.0,
        }
    }
}

impl UiPreferences {
    pub fn theme_preference(&self) -> ThemePreference {
        match self.theme.as_str() {
            "light" => ThemePreference::Light,
            "system" => ThemePreference::System,
            _ => ThemePreference::Dark,
        }
    }

    pub fn set_theme_preference(&mut self, pref: ThemePreference) {
        self.theme = match pref {
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
            ThemePreference::System => "system",
        }
        .to_string();
    }
}

fn settings_path() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join(SETTINGS_FILE))
}

fn ui_prefs_path() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join(UI_PREFS_FILE))
}

pub fn load_domain_settings() -> DomainSettings {
    let Some(path) = settings_path() else {
        return DomainSettings::default();
    };
    load_domain_settings_from_path(&path)
}

fn load_domain_settings_from_path(path: &std::path::Path) -> DomainSettings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return DomainSettings::default();
    };
    if let Ok(env) = serde_json::from_str::<SettingsEnvelope>(&text) {
        return env.settings;
    }
    serde_json::from_str::<DomainSettings>(&text).unwrap_or_default()
}

/// Host-aware settings getter matching `src-tauri/src/core/settings.rs`.
pub fn get(app_handle: &crate::core::host::AppHandle) -> DomainSettings {
    let Some(dir) = crate::core::host::app_data_dir(app_handle) else {
        return load_domain_settings();
    };
    load_domain_settings_from_path(&dir.join(SETTINGS_FILE))
}

pub fn save_domain_settings(settings: &DomainSettings) -> Result<(), String> {
    let path = settings_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
    let envelope = SettingsEnvelope {
        schema_version: SCHEMA_VERSION,
        settings: settings.clone(),
    };
    let text = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("serialize settings failed: {e}"))?;
    write_atomically(&path, &text)
}

pub fn load_ui_preferences() -> UiPreferences {
    let Some(path) = ui_prefs_path() else {
        return UiPreferences::default();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return UiPreferences::default();
    };
    serde_json::from_str::<UiPreferences>(&text).unwrap_or_default()
}

pub fn save_ui_preferences(prefs: &UiPreferences) -> Result<(), String> {
    let path = ui_prefs_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
    let text = serde_json::to_string_pretty(prefs)
        .map_err(|e| format!("serialize ui_preferences failed: {e}"))?;
    write_atomically(&path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_settings_roundtrip() {
        let mut s = DomainSettings::default();
        s.save_location = SaveLocation::FixedFolder;
        s.save_folder = Some("/tmp/out".into());
        s.cpu_thread_limit = Some(6);
        let json = serde_json::to_string(&s).unwrap();
        let back: DomainSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }
}

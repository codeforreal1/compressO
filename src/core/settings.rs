//! Native persisted domain settings (`app_data_dir/settings.json`) and UI
//! appearance preferences (`app_data_dir/ui_preferences.json`).
//!
//! Schema is compatible with existing profiles.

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
    // None identifies the old same-name, same-folder policy.
    pub trash_consent: Option<bool>,
    pub allow_large_images: bool,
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

impl DomainSettings {
    pub fn set_replace_original_files(&mut self, enabled: bool) {
        self.replace_original_files = enabled;
        self.trash_consent = Some(true);
    }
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
            trash_consent: None,
            allow_large_images: false,
            copy_output_to_clipboard: false,
            copy_batch_output_to_clipboard: true,
            show_menu_bar_icon: true,
            watch_clipboard: false,
            play_completion_sound: false,
            enable_audio_waveforms: true,
            auto_compress: true,
            drop_zone_video_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_image_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_audio_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            drop_zone_document_preset_id: String::from(DEFAULT_PRESET_CHOICE),
            watched_folders: Vec::new(),
            use_hardware_acceleration: false,
            cpu_thread_limit: None,
            retry_target_size_on_cpu: true,
            enable_video_previews: false,
            prevent_sleep_while_compressing: true,
            keep_screen_on_while_compressing: false,
            open_in_menu_bar_only: true,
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
    pub ui_scale: Option<u16>,
    pub tinted_window: bool,
    pub tint_opacity: f64,
    #[serde(default)]
    pub compare_output: bool,
    #[serde(default = "default_true")]
    pub show_edits: bool,
}

fn default_true() -> bool {
    true
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme: "dark".to_string(),
            primary_color: DEFAULT_PRIMARY_RGB,
            ui_scale: None,
            tinted_window: false,
            tint_opacity: 75.0,
            compare_output: false,
            show_edits: true,
        }
    }
}

impl UiPreferences {
    // Linux can fall back to plain transparency when blur is unavailable.
    // Ignore saved and migrated tint settings from the first frame onward.
    pub fn window_tint_enabled(&self) -> bool {
        !cfg!(target_os = "linux") && self.tinted_window
    }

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
    let mut settings = serde_json::from_str::<SettingsEnvelope>(&text)
        .map(|env| env.settings)
        .or_else(|_| serde_json::from_str::<DomainSettings>(&text))
        .unwrap_or_default();
    if settings.replace_original_files && settings.trash_consent != Some(true) {
        settings.replace_original_files = false;
        settings.trash_consent = Some(false);
    }
    settings
}

/// Host-aware settings getter for the persisted profile.
pub fn get(app_handle: &crate::core::host::AppHandle) -> DomainSettings {
    let Some(dir) = crate::core::host::app_data_dir(app_handle) else {
        return load_domain_settings();
    };
    load_domain_settings_from_path(&dir.join(SETTINGS_FILE))
}

const UI_ONLY_KEYS: [&str; 5] = [
    "theme",
    "primaryColor",
    "tintedWindow",
    "tintOpacity",
    "language",
];

pub const WRITABLE_SETTING_KEYS: &[&str] = &[
    "outputFileNameTemplate",
    "saveLocation",
    "saveFolder",
    "preserveFolderStructure",
    "saveLargerOutputs",
    "replaceOriginalFiles",
    "copyOutputToClipboard",
    "copyBatchOutputToClipboard",
    "showMenuBarIcon",
    "watchClipboard",
    "playCompletionSound",
    "enableAudioWaveforms",
    "autoCompress",
    "dropZoneVideoPresetId",
    "dropZoneImagePresetId",
    "dropZoneAudioPresetId",
    "dropZoneDocumentPresetId",
    "useHardwareAcceleration",
    "cpuThreadLimit",
    "retryTargetSizeOnCpu",
    "enableVideoPreviews",
    "preventSleepWhileCompressing",
    "keepScreenOnWhileCompressing",
    "openInMenuBarOnly",
];

// Desktop, Drop Zone and CLI/MCP requests share this process. Hold the lock
// through runtime synchronization so older updates cannot finish out of order.
static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn save_for_host(
    app_handle: &crate::core::host::AppHandle,
    settings: &DomainSettings,
) -> Result<(), String> {
    let dir = crate::core::host::app_data_dir(app_handle)
        .ok_or_else(|| "app_data_dir unavailable".to_string())?;
    let path = dir.join(SETTINGS_FILE);
    let envelope = SettingsEnvelope {
        schema_version: SCHEMA_VERSION,
        settings: settings.clone(),
    };
    let text = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("serialize settings failed: {e}"))?;
    write_atomically(&path, &text)?;
    sync_runtime(app_handle, settings);
    let _ = app_handle.emit(
        crate::core::domain::CustomEvents::CoreSettingsChanged.as_ref(),
        settings,
    );
    Ok(())
}

pub fn init_runtime(host: &crate::core::host::AppHandle) {
    let _guard = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    sync_runtime(host, &get(host));
}

fn sync_runtime(app_handle: &crate::core::host::AppHandle, settings: &DomainSettings) {
    crate::core::cpu_limit::set_thread_limit(settings.cpu_thread_limit.unwrap_or(0));
    crate::core::hardware_encoder::set_enabled(settings.use_hardware_acceleration);
    crate::sys::keep_awake::set_settings(
        settings.prevent_sleep_while_compressing,
        settings.keep_screen_on_while_compressing,
    );
    crate::core::drop_queue::sync_auto_compress_from_core(app_handle);
    crate::sys::watch_folders::sync_from_core(app_handle);
    crate::sys::clipboard_watch::sync(app_handle, settings);
    crate::sys::cli_settings::patch_from_domain_settings(app_handle, settings);
}

/// Mutates domain settings atomically inside Rust (e.g. watched folder edits from CLI/MCP).
pub fn update_with<F, R>(
    app_handle: &crate::core::host::AppHandle,
    f: F,
) -> Result<(DomainSettings, R), String>
where
    F: FnOnce(&mut DomainSettings) -> Result<R, String>,
{
    let _guard = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut draft = get(app_handle);
    let res = f(&mut draft)?;
    save_for_host(app_handle, &draft)?;
    Ok((draft, res))
}

fn require_bool(key: &str, value: &serde_json::Value) -> Result<bool, (&'static str, String)> {
    value.as_bool().ok_or_else(|| {
        (
            "invalidRequest",
            format!("Setting `{key}` must be a boolean (true or false)."),
        )
    })
}

fn require_string(key: &str, value: &serde_json::Value) -> Result<String, (&'static str, String)> {
    value
        .as_str()
        .map(String::from)
        .ok_or_else(|| ("invalidRequest", format!("Setting `{key}` must be a string.")))
}

fn resolve_drop_zone_preset(
    raw: &str,
    media_type: &str,
    presets_snapshot: &crate::core::presets::PresetsStoreData,
) -> Result<String, (&'static str, String)> {
    crate::core::presets::resolve_preset_choice(raw, media_type, presets_snapshot).ok_or_else(
        || {
            (
                "unknownPreset",
                format!(
                    "There is no {media_type} preset named or with id \"{raw}\". Use \"default\", \"standard\", or an existing {media_type} preset."
                ),
            )
        },
    )
}

/// Validates and applies a partial settings object (from CLI/MCP).
pub fn patch_from_json(
    app_handle: &crate::core::host::AppHandle,
    patch: &serde_json::Value,
) -> Result<DomainSettings, (&'static str, String)> {
    let Some(obj) = patch.as_object() else {
        return Err((
            "invalidRequest",
            String::from("Settings patch must be a JSON object."),
        ));
    };
    if obj.is_empty() {
        return Err((
            "invalidRequest",
            String::from("Provide at least one setting to update."),
        ));
    }
    let _guard = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut draft = get(app_handle);
    let presets_snapshot = crate::core::presets::get(app_handle);
    for (key, value) in obj {
        if UI_ONLY_KEYS.contains(&key.as_str()) {
            return Err((
                "invalidRequest",
                format!("`{key}` is a UI-only appearance preference and cannot be changed via headless settings."),
            ));
        }
        match key.as_str() {
            "watchedFolders" => {
                return Err((
                    "invalidRequest",
                    String::from("Manage `watchedFolders` using `compresso watch add|update|remove`."),
                ));
            }
            "outputFileNameTemplate" => draft.output_file_name_template = require_string(key, value)?,
            "saveLocation" => {
                let raw = require_string(key, value)?;
                draft.save_location = match raw.as_str() {
                    "sameFolder" => SaveLocation::SameFolder,
                    "ask" => SaveLocation::Ask,
                    "fixedFolder" => SaveLocation::FixedFolder,
                    _ => return Err(("invalidRequest", format!("Invalid `saveLocation` \"{raw}\"."))),
                };
            }
            "saveFolder" => {
                if value.is_null() {
                    draft.save_folder = None;
                } else {
                    let folder = require_string(key, value)?;
                    let trimmed = folder.trim();
                    draft.save_folder = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    };
                }
            }
            "preserveFolderStructure" => draft.preserve_folder_structure = require_bool(key, value)?,
            "saveLargerOutputs" => draft.save_larger_outputs = require_bool(key, value)?,
            "replaceOriginalFiles" => draft.set_replace_original_files(require_bool(key, value)?),
            "copyOutputToClipboard" => draft.copy_output_to_clipboard = require_bool(key, value)?,
            "copyBatchOutputToClipboard" => draft.copy_batch_output_to_clipboard = require_bool(key, value)?,
            "showMenuBarIcon" => draft.show_menu_bar_icon = require_bool(key, value)?,
            "watchClipboard" => draft.watch_clipboard = require_bool(key, value)?,
            "playCompletionSound" => draft.play_completion_sound = require_bool(key, value)?,
            "enableAudioWaveforms" => draft.enable_audio_waveforms = require_bool(key, value)?,
            "autoCompress" => draft.auto_compress = require_bool(key, value)?,
            "dropZoneVideoPresetId" => {
                let raw = require_string(key, value)?;
                draft.drop_zone_video_preset_id = resolve_drop_zone_preset(&raw, "video", &presets_snapshot)?;
            }
            "dropZoneImagePresetId" => {
                let raw = require_string(key, value)?;
                draft.drop_zone_image_preset_id = resolve_drop_zone_preset(&raw, "image", &presets_snapshot)?;
            }
            "dropZoneAudioPresetId" => {
                let raw = require_string(key, value)?;
                draft.drop_zone_audio_preset_id = resolve_drop_zone_preset(&raw, "audio", &presets_snapshot)?;
            }
            "dropZoneDocumentPresetId" => {
                let raw = require_string(key, value)?;
                draft.drop_zone_document_preset_id = resolve_drop_zone_preset(&raw, "document", &presets_snapshot)?;
            }
            "useHardwareAcceleration" => draft.use_hardware_acceleration = require_bool(key, value)?,
            "cpuThreadLimit" => {
                if value.is_null() {
                    draft.cpu_thread_limit = None;
                } else if let Some(n) = value.as_u64() {
                    draft.cpu_thread_limit = if n == 0 { None } else { Some(n as usize) };
                } else {
                    return Err(("invalidRequest", String::from("`cpuThreadLimit` must be null, 0, or a positive integer.")));
                }
            }
            "retryTargetSizeOnCpu" => draft.retry_target_size_on_cpu = require_bool(key, value)?,
            "enableVideoPreviews" => draft.enable_video_previews = require_bool(key, value)?,
            "preventSleepWhileCompressing" => draft.prevent_sleep_while_compressing = require_bool(key, value)?,
            "keepScreenOnWhileCompressing" => draft.keep_screen_on_while_compressing = require_bool(key, value)?,
            "openInMenuBarOnly" => draft.open_in_menu_bar_only = require_bool(key, value)?,
            _ => {
                return Err((
                    "invalidRequest",
                    format!("Unknown setting `{key}`. Supported keys: {}", WRITABLE_SETTING_KEYS.join(", ")),
                ));
            }
        }
    }
    if draft.save_location == SaveLocation::FixedFolder
        && draft.save_folder.as_deref().unwrap_or("").trim().is_empty()
    {
        return Err((
            "invalidRequest",
            String::from("Setting `saveLocation` to \"fixedFolder\" requires a non-empty `saveFolder`."),
        ));
    }
    save_for_host(app_handle, &draft).map_err(|err| ("invalidRequest", err))?;
    Ok(draft)
}

/// Filters `DomainSettings` to a single requested key for `settings get <key>`.
pub fn read_key(
    settings: &DomainSettings,
    key: &str,
) -> Result<serde_json::Value, (&'static str, String)> {
    let val = serde_json::to_value(settings).map_err(|err| ("invalidRequest", err.to_string()))?;
    let Some(obj) = val.as_object() else {
        return Err(("invalidRequest", String::from("Could not inspect settings.")));
    };
    if UI_ONLY_KEYS.contains(&key) {
        return Err((
            "invalidRequest",
            format!("`{key}` is a UI-only appearance preference stored in the interface."),
        ));
    }
    obj.get(key).cloned().ok_or_else(|| {
        (
            "invalidRequest",
            format!(
                "Unknown setting `{key}`. Supported keys: {}",
                obj.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
        )
    })
}

pub fn load_ui_preferences() -> UiPreferences {
    let Some(path) = ui_prefs_path() else {
        return UiPreferences::default();
    };
    if let Ok(text) = std::fs::read_to_string(&path) {
        return serde_json::from_str::<UiPreferences>(&text).unwrap_or_default();
    }
    UiPreferences::default()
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
    fn old_trash_opt_in_requires_new_consent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for text in [r#"{"replaceOriginalFiles":true}"#, r#"{"schemaVersion":1,"settings":{"replaceOriginalFiles":true}}"#] {
            std::fs::write(&path, text).unwrap();
            let mut settings = load_domain_settings_from_path(&path);
            assert!(!settings.replace_original_files);
            assert_eq!(settings.trash_consent, Some(false));
            settings.trash_consent = Some(true);
            settings.replace_original_files = true;
            std::fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
            assert!(load_domain_settings_from_path(&path).replace_original_files);
        }
    }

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

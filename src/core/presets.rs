//! Native persisted presets store (`app_data_dir/presets.json`, schema v2).
//!
//! Compatible with existing profiles.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::paths::{app_data_dir, write_atomically};

const FILE_NAME: &str = "presets.json";
const SCHEMA_VERSION: u32 = 2;
pub const STANDARD_PRESET_ID: &str = "standard";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DefaultPresetIds {
    #[serde(default = "standard_id")]
    pub video: String,
    #[serde(default = "standard_id")]
    pub image: String,
    #[serde(default = "standard_id")]
    pub audio: String,
    #[serde(default = "standard_id")]
    pub document: String,
}

fn standard_id() -> String {
    STANDARD_PRESET_ID.to_string()
}

impl Default for DefaultPresetIds {
    fn default() -> Self {
        Self {
            video: standard_id(),
            image: standard_id(),
            audio: standard_id(),
            document: standard_id(),
        }
    }
}

impl DefaultPresetIds {
    pub fn get(&self, media_type: &str) -> &str {
        match media_type {
            "image" => &self.image,
            "audio" => &self.audio,
            "document" => &self.document,
            _ => &self.video,
        }
    }

    pub fn set(&mut self, media_type: &str, id: String) {
        match media_type {
            "image" => self.image = id,
            "audio" => self.audio = id,
            "document" => self.document = id,
            _ => self.video = id,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreset {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub settings: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

impl StoredPreset {
    /// Human-readable one-line summary of key settings for the Presets page.
    pub fn summary(&self) -> String {
        use crate::i18n::{t_fmt, t_or};
        let mut parts: Vec<String> = Vec::new();
        let ext = self
            .settings
            .get("convertToExtension")
            .or_else(|| self.settings.get("extension"))
            .and_then(|v| v.as_str());
        if let Some(ext) = ext {
            if !ext.is_empty() && ext != "same" && ext != "sameAsInput" {
                parts.push(ext.to_ascii_uppercase());
            } else {
                parts.push(t_or("common.sameFormatAsInput", "Same format").to_string());
            }
        }
        let lossless = self
            .settings
            .get("isLossless")
            .or_else(|| self.settings.get("shouldDisableCompression"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let use_target = self
            .settings
            .get("shouldUseTargetSize")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let automatic_video = self.media_type == "video" && use_target;
        if lossless && !automatic_video {
            parts.push(t_or("common.lossless", "Lossless").to_string());
        } else if use_target {
            if let Some(mb) = self.settings.get("targetSizeInMB").and_then(|v| v.as_f64()) {
                parts.push(t_fmt("presets.summary.targetSize", "Target size {{size}} MB", &[("size", &format!("{mb:.1}"))]));
            } else if let Some(kb) = self.settings.get("targetSizeInKB").and_then(|v| v.as_f64()) {
                if kb >= 1000.0 {
                    parts.push(t_fmt("presets.summary.targetSize", "Target size {{size}} MB", &[("size", &format!("{:.2}", kb / 1000.0))]));
                } else {
                    parts.push(t_fmt("presets.summary.targetSizeImage", "Target size {{size}}", &[("size", &format!("{kb:.0} KB"))]));
                }
            }
        } else if let Some(q) = self.settings.get("quality").and_then(|v| v.as_u64()) {
            parts.push(t_fmt("presets.summary.quality", "Quality {{value}}%", &[("value", &q.to_string())]));
        }
        if self
            .settings
            .get("shouldEnableCustomVideoCodec")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            if let Some(codec) = self.settings.get("customVideoCodec").and_then(|v| v.as_str()) {
                if !codec.is_empty() && codec != "default" {
                    parts.push(codec.to_ascii_uppercase());
                }
            }
        }
        if !automatic_video {
            if let Some(res_num) = self.settings.get("resolution").and_then(|v| v.as_u64()) {
                if res_num > 0 {
                    parts.push(t_fmt("presets.summary.resolution", "{{size}} px longer side", &[("size", &res_num.to_string())]));
                }
            } else if let Some(res) = self.settings.get("resolution").and_then(|v| v.as_str()) {
                if !res.is_empty() && res != "same" && res != "original" {
                    parts.push(res.to_string());
                }
            }
            if self
                .settings
                .get("shouldEnableCustomFPS")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                if let Some(fps) = self.settings.get("customFPS").and_then(|v| v.as_u64()) {
                    parts.push(t_fmt("presets.summary.fps", "{{fps}} FPS", &[("fps", &fps.to_string())]));
                }
            }
        }
        if self
            .settings
            .get("shouldEnableCustomSpeed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            if let Some(spd) = self.settings.get("customSpeed").and_then(|v| v.as_f64()) {
                parts.push(t_fmt("presets.summary.speed", "{{speed}}x speed", &[("speed", &format!("{spd:.2}"))]));
            }
        }
        if self.settings.pointer("/audioConfig/denoiseVoice").and_then(Value::as_bool) == Some(true) {
            parts.push(t_or("presets.summary.voiceDenoised", "Voice denoised").to_string());
        }
        if self.settings.get("stripFileDates").and_then(Value::as_bool) == Some(true) {
            parts.push(crate::i18n::t("metadata.stripFileDates").to_string());
        }
        if let Some(strip) = self
            .settings
            .get("shouldStripMetadata")
            .and_then(|v| v.as_bool())
        {
            parts.push(if strip {
                t_or("presets.summary.metadataRemoved", "Metadata removed").to_string()
            } else {
                t_or("presets.summary.metadataKept", "Metadata kept").to_string()
            });
        } else if let Some(keep) = self.settings.get("keepMetadata").and_then(|v| v.as_bool()) {
            parts.push(if keep {
                t_or("presets.summary.metadataKept", "Metadata kept").to_string()
            } else {
                t_or("presets.summary.metadataRemoved", "Metadata removed").to_string()
            });
        }
        if parts.is_empty() {
            "Custom settings".to_string()
        } else {
            parts.join(" · ")
        }
    }

    pub fn save_location(&self) -> String {
        self.output
            .as_ref()
            .and_then(|o| o.get("saveLocation"))
            .and_then(|v| v.as_str())
            .unwrap_or("standard")
            .to_string()
    }

    pub fn save_folder(&self) -> Option<String> {
        self.output
            .as_ref()
            .and_then(|o| o.get("saveFolder"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    }

    pub fn file_name_template(&self) -> Option<String> {
        self.output
            .as_ref()
            .and_then(|o| o.get("fileNameTemplate"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PresetsStoreData {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub presets: Vec<StoredPreset>,
    #[serde(default)]
    pub default_preset_ids: DefaultPresetIds,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for PresetsStoreData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            presets: Vec::new(),
            default_preset_ids: DefaultPresetIds::default(),
        }
    }
}

fn store_path() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join(FILE_NAME))
}

pub(super) fn sanitize(mut data: PresetsStoreData) -> PresetsStoreData {
    data.schema_version = SCHEMA_VERSION;
    let pick = |id: &str, media_type: &str| {
        if data
            .presets
            .iter()
            .any(|p| p.id == id && p.media_type == media_type)
        {
            id.to_string()
        } else {
            standard_id()
        }
    };
    data.default_preset_ids.video = pick(&data.default_preset_ids.video, "video");
    data.default_preset_ids.image = pick(&data.default_preset_ids.image, "image");
    data.default_preset_ids.audio = pick(&data.default_preset_ids.audio, "audio");
    data.default_preset_ids.document = pick(&data.default_preset_ids.document, "document");
    data
}

pub fn load_presets() -> PresetsStoreData {
    let Some(path) = store_path() else {
        return PresetsStoreData::default();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return PresetsStoreData::default();
    };
    serde_json::from_str::<PresetsStoreData>(&text)
        .map(sanitize)
        .unwrap_or_default()
}

pub fn save_presets(data: &PresetsStoreData) -> Result<(), String> {
    let path = store_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
    let clean = sanitize(data.clone());
    let text = serde_json::to_string_pretty(&clean)
        .map_err(|e| format!("serialize presets failed: {e}"))?;
    write_atomically(&path, &text)
}

pub fn get_name_by_id(data: &PresetsStoreData, id: &str) -> Option<String> {
    if id == STANDARD_PRESET_ID {
        return Some("Standard".to_string());
    }
    data.presets
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.name.clone())
}

impl PresetsStoreData {
    pub fn rename(&mut self, id: &str, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty()
            || id == STANDARD_PRESET_ID
            || trimmed.eq_ignore_ascii_case("standard")
        {
            return false;
        }
        let Some(mt) = self
            .presets
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.media_type.clone())
        else {
            return false;
        };
        if self.presets.iter().any(|p| {
            p.id != id && p.media_type == mt && p.name.eq_ignore_ascii_case(trimmed)
        }) {
            return false;
        }
        if let Some(p) = self.presets.iter_mut().find(|p| p.id == id) {
            if p.name != trimmed {
                p.name = trimmed.to_string();
                p.revision = Some(p.revision.unwrap_or(1) + 1);
                return true;
            }
        }
        false
    }

    pub fn set_default(&mut self, media_type: &str, id: &str) {
        self.default_preset_ids.set(media_type, id.to_string());
    }

    pub fn move_in_media_type(&mut self, id: &str, delta: isize) -> bool {
        let Some(pos) = self.presets.iter().position(|p| p.id == id) else {
            return false;
        };
        let mt = self.presets[pos].media_type.clone();
        let indices: Vec<usize> = self
            .presets
            .iter()
            .enumerate()
            .filter(|(_, p)| p.media_type == mt)
            .map(|(i, _)| i)
            .collect();
        let Some(local_idx) = indices.iter().position(|&i| i == pos) else {
            return false;
        };
        let target_local = local_idx as isize + delta;
        if target_local < 0 || (target_local as usize) >= indices.len() {
            return false;
        }
        let target_global = indices[target_local as usize];
        self.presets.swap(pos, target_global);
        true
    }

    fn available_name(&self, media_type: &str, base: &str) -> String {
        let exists = |cand: &str| {
            cand.eq_ignore_ascii_case("standard")
                || self.presets.iter().any(|p| {
                    p.media_type == media_type && p.name.eq_ignore_ascii_case(cand)
                })
        };
        if !exists(base) {
            return base.to_string();
        }
        for n in 2..1000 {
            let cand = format!("{base} ({n})");
            if !exists(&cand) {
                return cand;
            }
        }
        format!("{base} Copy")
    }

    pub fn duplicate(&mut self, id: &str, media_type: &str) -> StoredPreset {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let new_id = format!("preset-{now_ms}-{seq}");
        let insert_pos = self.presets.iter().position(|p| p.id == id).map(|i| i + 1);
        let cloned = if id == STANDARD_PRESET_ID {
            let name = self.available_name(media_type, "Standard Copy");
            StoredPreset {
                id: new_id,
                name,
                media_type: media_type.to_string(),
                settings: crate::core::contract::translate::standard_preset(media_type).settings,
                output: None,
                revision: Some(1),
                updated_at: None,
            }
        } else if let Some(src) = self.presets.iter().find(|p| p.id == id).cloned() {
            let name = self.available_name(&src.media_type, &format!("{} Copy", src.name));
            let mut copy = src;
            copy.id = new_id;
            copy.name = name;
            copy.revision = Some(1);
            copy
        } else {
            let name = self.available_name(media_type, "New Preset");
            StoredPreset {
                id: new_id,
                name,
                media_type: media_type.to_string(),
                settings: crate::core::contract::translate::standard_preset(media_type).settings,
                output: None,
                revision: Some(1),
                updated_at: None,
            }
        };
        if let Some(pos) = insert_pos {
            self.presets.insert(pos, cloned.clone());
        } else {
            self.presets.push(cloned.clone());
        }
        cloned
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.presets.len();
        self.presets.retain(|p| p.id != id);
        if self.presets.len() != before {
            let clean = sanitize(self.clone());
            self.default_preset_ids = clean.default_preset_ids;
            true
        } else {
            false
        }
    }

    pub fn set_save_location(&mut self, id: &str, loc: &str) -> bool {
        if let Some(p) = self.presets.iter_mut().find(|p| p.id == id) {
            if loc == "standard" {
                p.output = None;
            } else {
                let mut obj = p
                    .output
                    .clone()
                    .and_then(|v| v.as_object().cloned())
                    .unwrap_or_default();
                obj.insert("saveLocation".to_string(), Value::String(loc.to_string()));
                p.output = Some(Value::Object(obj));
            }
            return true;
        }
        false
    }

    pub fn set_save_folder(&mut self, id: &str, folder: Option<String>) -> bool {
        if let Some(p) = self.presets.iter_mut().find(|p| p.id == id) {
            let mut obj = p
                .output
                .clone()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            match folder.filter(|s| !s.trim().is_empty()) {
                Some(f) => {
                    obj.insert("saveFolder".to_string(), Value::String(f));
                }
                None => {
                    obj.remove("saveFolder");
                }
            }
            p.output = Some(Value::Object(obj));
            return true;
        }
        false
    }

    pub fn set_file_name_template(&mut self, id: &str, template: Option<String>) -> bool {
        if let Some(p) = self.presets.iter_mut().find(|p| p.id == id) {
            let mut obj = p
                .output
                .clone()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            match template.filter(|s| !s.trim().is_empty()) {
                Some(t) => {
                    obj.insert("fileNameTemplate".to_string(), Value::String(t));
                }
                None => {
                    obj.remove("fileNameTemplate");
                }
            }
            p.output = Some(Value::Object(obj));
            return true;
        }
        false
    }
}

/// Host-aware presets getter for the persisted profile.
pub fn get(app_handle: &crate::core::host::AppHandle) -> PresetsStoreData {
    let Some(dir) = crate::core::host::app_data_dir(app_handle) else {
        return load_presets();
    };
    let path = dir.join(FILE_NAME);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return PresetsStoreData::default();
    };
    serde_json::from_str::<PresetsStoreData>(&text)
        .map(sanitize)
        .unwrap_or_default()
}

/// Host-aware presets saver for the persisted profile.
pub fn save(
    app_handle: &crate::core::host::AppHandle,
    data: PresetsStoreData,
) -> Result<PresetsStoreData, String> {
    let clean = sanitize(data);
    let dir = crate::core::host::app_data_dir(app_handle)
        .ok_or_else(|| "app data dir unavailable".to_string())?;
    let path = dir.join(FILE_NAME);
    let text = serde_json::to_string_pretty(&clean)
        .map_err(|e| format!("serialize presets failed: {e}"))?;
    write_atomically(&path, &text)?;
    let _ = app_handle.emit(
        crate::core::domain::CustomEvents::CorePresetsChanged.as_ref(),
        &clean,
    );
    Ok(clean)
}

/// Resolves `"default"`, `"standard"`, a preset id, or a case-insensitive preset name for
/// `media_type` (`"video"`, `"image"`, `"audio"`, `"document"`). Returns `None` if unknown.
pub fn resolve_preset_choice(
    raw: &str,
    media_type: &str,
    data: &PresetsStoreData,
) -> Option<String> {
    let wanted = raw.trim();
    if wanted.is_empty() || wanted.eq_ignore_ascii_case("default") {
        return Some(String::from("default"));
    }
    if wanted.eq_ignore_ascii_case("standard") {
        return Some(String::from("standard"));
    }
    data.presets
        .iter()
        .find(|preset| {
            preset.media_type == media_type
                && (preset.id == wanted || preset.name.eq_ignore_ascii_case(wanted))
        })
        .map(|preset| preset.id.clone())
}

pub fn preset_names_for_media_type(media_type: &str, data: &PresetsStoreData) -> Vec<String> {
    let mut names = vec![String::from("Standard")];
    names.extend(
        data.presets
            .iter()
            .filter(|preset| preset.media_type == media_type)
            .map(|preset| preset.name.clone()),
    );
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_rename_move_delete_preset() {
        let mut store = PresetsStoreData::default();
        let a = store.duplicate(STANDARD_PRESET_ID, "video");
        let b = store.duplicate(&a.id, "video");
        assert_eq!(store.presets.len(), 2);
        assert!(store.rename(&a.id, "Fast Web"));
        assert_eq!(store.presets[0].name, "Fast Web");
        assert!(store.move_in_media_type(&b.id, -1));
        assert_eq!(store.presets[0].id, b.id);
        assert!(store.delete(&b.id));
        assert_eq!(store.presets.len(), 1);
    }
}

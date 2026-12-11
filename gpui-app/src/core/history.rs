//! Native persisted compression history (`app_data_dir/history.json`).
//!
//! 1:1 schema-compatible with `src-tauri/src/sys/history.rs`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::paths::{app_data_dir, write_atomically};

const FILE_NAME: &str = "history.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub completed_at: i64,
    pub media_type: String,
    pub source: String,
    #[serde(default)]
    pub watch_folder_name: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub folder_name: Option<String>,
    #[serde(default)]
    pub relative_dir: Option<String>,
    pub original_path: String,
    #[serde(default)]
    pub original_size: Option<u64>,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub output_size: Option<u64>,
    #[serde(default)]
    pub preset_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<serde_json::Value>,
}

impl HistoryEntry {
    pub fn file_name(&self) -> String {
        PathBuf::from(&self.original_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.original_path)
            .to_string()
    }

    pub fn saved_bytes(&self) -> u64 {
        match (self.original_size, self.output_size) {
            (Some(orig), Some(out)) if orig > out => orig - out,
            _ => 0,
        }
    }

    pub fn reduction_pct(&self) -> Option<f64> {
        match (self.original_size, self.output_size) {
            (Some(orig), Some(out)) if orig > 0 => {
                Some(((orig as f64 - out as f64) / orig as f64) * 100.0)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HistoryStats {
    pub total_saved_bytes: u64,
    pub total_files: usize,
    pub avg_reduction_pct: f64,
}

pub fn compute_stats(entries: &[HistoryEntry]) -> HistoryStats {
    let mut total_orig: u64 = 0;
    let mut total_out: u64 = 0;
    let mut total_saved: u64 = 0;
    for e in entries {
        total_saved = total_saved.saturating_add(e.saved_bytes());
        if let (Some(orig), Some(out)) = (e.original_size, e.output_size) {
            total_orig = total_orig.saturating_add(orig);
            total_out = total_out.saturating_add(out);
        }
    }
    let avg_reduction_pct = if total_orig > 0 && total_orig >= total_out {
        ((total_orig - total_out) as f64 / total_orig as f64) * 100.0
    } else {
        0.0
    };
    HistoryStats {
        total_saved_bytes: total_saved,
        total_files: entries.len(),
        avg_reduction_pct,
    }
}

fn store_path() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join(FILE_NAME))
}

pub fn load_history() -> Vec<HistoryEntry> {
    let Some(path) = store_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<HistoryEntry>>(&text).unwrap_or_default()
}

pub fn clear_history() -> Result<(), String> {
    let path = store_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
    write_atomically(&path, "[]")
}

pub fn append_history(entry: HistoryEntry) -> Result<Vec<HistoryEntry>, String> {
    let mut entries = load_history();
    entries.push(entry);
    if entries.len() > 20_000 {
        let excess = entries.len() - 20_000;
        entries.drain(0..excess);
    }
    let path = store_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
    let text = serde_json::to_string(&entries)
        .map_err(|e| format!("serialize history failed: {e}"))?;
    write_atomically(&path, &text)?;
    Ok(entries)
}

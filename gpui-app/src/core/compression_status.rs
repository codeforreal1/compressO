//! Main-window compression status state & event broadcast.
//!
//! Ported from `src-tauri/src/tauri_commands/compression_status.rs` (Tauri-free).

use std::sync::{Mutex, OnceLock};

use crate::core::host::AppHandle;

const TRAY_WINDOW_LABEL: &str = "tray";
const COMPRESSION_STATUS_EVENT: &str = "compression-status";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompressionState {
    #[default]
    Idle,
    Compressing,
    Completed,
}

#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionStatus {
    pub state: CompressionState,
    pub progress: f64,
    pub media_count: usize,
    // Probing can use the cache before the first file has been added.
    #[serde(skip)]
    pub importing: bool,
    pub file_name: Option<String>,
    pub has_unsaved_output: bool,
    #[serde(default)]
    pub is_paused: bool,
}

static STATUS: OnceLock<Mutex<CompressionStatus>> = OnceLock::new();

fn status_cell() -> &'static Mutex<CompressionStatus> {
    STATUS.get_or_init(|| Mutex::new(CompressionStatus::default()))
}

fn current_status(_app_handle: &AppHandle) -> CompressionStatus {
    status_cell().lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn is_compressing(app_handle: &AppHandle) -> bool {
    current_status(app_handle).state == CompressionState::Compressing
}

pub fn has_unsaved_output(app_handle: &AppHandle) -> bool {
    current_status(app_handle).has_unsaved_output
}

pub fn update_compression_status(app_handle: &AppHandle, status: CompressionStatus) {
    let finished = {
        let Ok(mut current) = status_cell().lock() else {
            return;
        };
        if *current == status {
            return;
        }
        let finished = current.state == CompressionState::Compressing
            && status.state != CompressionState::Compressing;
        *current = status.clone();
        finished
    };
    // Tauri parity: while compressing, mirror progress into the Dock
    // badge + menu bar title (single funnel in `sys::dock`).
    if matches!(status.state, CompressionState::Compressing) && status.progress > 0.0 {
        let _ = crate::sys::dock::set_dock_progress(app_handle.clone(), status.progress);
    }
    let _ = app_handle.emit_to(TRAY_WINDOW_LABEL, COMPRESSION_STATUS_EVENT, status);
    if finished {
        let _ = crate::sys::dock::clear_dock_badge(app_handle.clone());
        crate::core::queue_runner::ensure_started(app_handle);
    }
}

pub fn set_compression_status(app_handle: AppHandle, status: CompressionStatus) {
    update_compression_status(&app_handle, status);
}

pub fn get_compression_status(app_handle: AppHandle) -> CompressionStatus {
    current_status(&app_handle)
}

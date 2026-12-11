//! macOS/Windows Dock/taskbar progress & badge helpers (native bridge wired in Phase 5).

use crate::core::host::AppHandle;

pub fn set_dock_progress(_app: AppHandle, _progress: f64) -> Result<(), String> {
    Ok(())
}

pub fn clear_dock_badge(_app: AppHandle) -> Result<(), String> {
    Ok(())
}

//! macOS/Windows Dock/taskbar progress & badge helpers.
//!
//! On macOS, drives `NSApp.dockTile.badgeLabel` via `objc` (`"45%"` while
//! compressing, cleared to `""` on completion/cancel/quit). Throttled so
//! AppKit is only called when the rounded integer percentage changes.

use std::sync::atomic::{AtomicI32, Ordering};

use crate::core::host::AppHandle;

/// Last integer percentage sent to the dock badge (-1 = cleared / unset).
static LAST_BADGE_PCT: AtomicI32 = AtomicI32::new(-1);

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)]
fn set_macos_dock_badge_label(label: &str) -> Result<(), String> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::CString;

    let c_str = CString::new(label).map_err(|e| e.to_string())?;
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return Err("NSApplication sharedApplication returned null".to_string());
        }
        let dock_tile: *mut Object = msg_send![app, dockTile];
        if dock_tile.is_null() {
            return Err("NSApplication dockTile returned null".to_string());
        }
        let ns_str: *mut Object = msg_send![class!(NSString), stringWithUTF8String: c_str.as_ptr()];
        if ns_str.is_null() {
            return Err("Failed to allocate NSString for dock badge".to_string());
        }
        let _: () = msg_send![dock_tile, setBadgeLabel: ns_str];
        let _: () = msg_send![dock_tile, display];
    }
    Ok(())
}

/// Sets the macOS Dock badge to `"N%"` for `progress` in `0.0..=100.0`,
/// or clears it when `progress <= 0.0`.
pub fn set_dock_progress(_app: AppHandle, progress: f64) -> Result<(), String> {
    let clamped = progress.clamp(0.0, 100.0);
    let rounded = if clamped <= 0.0 {
        0
    } else {
        clamped.round() as i32
    };
    let prev = LAST_BADGE_PCT.swap(rounded, Ordering::Relaxed);
    if prev == rounded {
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        if rounded <= 0 {
            set_macos_dock_badge_label("")?;
        } else {
            set_macos_dock_badge_label(&format!("{rounded}%"))?;
        }
    }

    Ok(())
}

/// Clears the macOS Dock badge immediately.
pub fn clear_dock_badge(_app: AppHandle) -> Result<(), String> {
    let prev = LAST_BADGE_PCT.swap(-1, Ordering::Relaxed);
    if prev == -1 {
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        set_macos_dock_badge_label("")?;
    }

    Ok(())
}

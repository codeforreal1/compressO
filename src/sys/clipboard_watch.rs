#![allow(unexpected_cfgs)]

//! Watches the OS clipboard for newly copied media files and images.

#[cfg(target_os = "linux")]
pub mod linux;

pub fn supported() -> bool {
    #[cfg(target_os = "linux")]
    return linux::supported();
    #[cfg(not(target_os = "linux"))]
    true
}

use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "linux"))]
use std::{
    sync::{atomic::AtomicIsize, Mutex},
    time::Duration,
};

#[cfg(not(target_os = "linux"))]
use clipboard_rs::ClipboardContext;

use crate::core::host::AppHandle;

static IS_ENABLED: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_os = "linux"))]
static HANDLED_CHANGE_COUNT: AtomicIsize = AtomicIsize::new(-1);

#[cfg(not(target_os = "linux"))]
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const CLIPBOARD_WATCH_EVENT: &str = "clipboard-watch-changed";

#[cfg(target_os = "macos")]
fn pasteboard_change_count() -> isize {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let pasteboard: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
        msg_send![pasteboard, changeCount]
    }
}

#[cfg(windows)]
fn pasteboard_change_count() -> isize {
    #[link(name = "user32")]
    extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    unsafe { GetClipboardSequenceNumber() as isize }
}

pub fn is_enabled() -> bool {
    supported() && IS_ENABLED.load(Ordering::SeqCst)
}

pub fn set_enabled(app_handle: &AppHandle, enabled: bool) {
    #[cfg(target_os = "linux")]
    let enabled = enabled && crate::core::settings::get(app_handle).show_menu_bar_icon;
    let was_enabled = IS_ENABLED.swap(enabled, Ordering::SeqCst);
    #[cfg(not(target_os = "linux"))]
    if enabled && !was_enabled {
        HANDLED_CHANGE_COUNT.store(pasteboard_change_count(), Ordering::SeqCst);
    }
    if enabled != was_enabled {
        #[cfg(target_os = "linux")]
        linux::request(enabled);
        let _ = app_handle.emit(CLIPBOARD_WATCH_EVENT, enabled);
    }
}

pub fn ignore_current_change() {
    // Linux filters ownership markers on the offer instead of skipping the next copy.
    #[cfg(not(target_os = "linux"))]
    HANDLED_CHANGE_COUNT.store(pasteboard_change_count(), Ordering::SeqCst);
}

#[cfg(not(target_os = "linux"))]
static LAST_SAVED_IMAGE: Mutex<Option<(isize, String)>> = Mutex::new(None);

#[cfg(not(target_os = "linux"))]
pub fn read_clipboard_media(app_handle: &AppHandle) -> Vec<String> {
    let Ok(ctx) = ClipboardContext::new() else {
        return Vec::new();
    };
    let files = crate::sys::fs_ops::clipboard_file_paths(&ctx);
    if !files.is_empty() {
        return files;
    }

    let change_count = pasteboard_change_count();
    let Ok(mut last_saved) = LAST_SAVED_IMAGE.lock() else {
        return Vec::new();
    };
    if let Some((count, path)) = last_saved.as_ref() {
        if *count == change_count && std::path::Path::new(path).exists() {
            return vec![path.clone()];
        }
    }
    match crate::sys::fs_ops::save_clipboard_image(app_handle, &ctx) {
        Ok(Some(path)) => {
            *last_saved = Some((change_count, path.clone()));
            vec![path]
        }
        _ => Vec::new(),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn init(app_handle: &AppHandle) {
    let app_handle = app_handle.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(POLL_INTERVAL);
        if !IS_ENABLED.load(Ordering::SeqCst) {
            continue;
        }
        let change_count = pasteboard_change_count();
        if HANDLED_CHANGE_COUNT.swap(change_count, Ordering::SeqCst) == change_count {
            continue;
        }
        let paths = read_clipboard_media(&app_handle);
        if paths.is_empty() {
            continue;
        }
        log::info!(
            "[clipboard-watch] Copied {} media: {:?}",
            paths.len(),
            paths
        );
        if crate::core::drop_queue::is_auto_compress_enabled() {
            crate::core::drop_queue::add_to_queue(&app_handle, paths, |p| {
                let path = std::path::Path::new(p);
                path.is_dir() || crate::core::probe::is_supported_media(path)
            });
        } else {
            crate::app::tray_window::add_staged_files(paths);
        }
    });
}

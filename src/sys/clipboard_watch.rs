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

// Keep the watcher from reading our own output between a pasteboard write
// and recording its new change count.
#[cfg(not(target_os = "linux"))]
static CLIPBOARD_WRITE: Mutex<()> = Mutex::new(());

#[cfg(not(target_os = "linux"))]
pub fn write_own_media<T, E>(write: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let _guard = CLIPBOARD_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let result = write()?;
    HANDLED_CHANGE_COUNT.store(pasteboard_change_count(), Ordering::SeqCst);
    Ok(result)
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
        let Ok(guard) = CLIPBOARD_WRITE.try_lock() else {
            continue;
        };
        let change_count = pasteboard_change_count();
        if HANDLED_CHANGE_COUNT.swap(change_count, Ordering::SeqCst) == change_count {
            continue;
        }
        drop(guard);
        let paths = read_clipboard_media(&app_handle);
        if change_count != pasteboard_change_count() {
            continue;
        }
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

#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
#[ignore = "Writes to the system clipboard. Run only in an isolated clipboard test."]
async fn macos_clipboard_output_round_trip() {
    use super::fs_ops::{copy_files_to_clipboard, write_clipboard_files, ClipboardFile};
    use clipboard_rs::Clipboard;
    let dir = tempfile::Builder::new()
        .prefix("compresso-clipboard-check-")
        .tempdir()
        .unwrap();
    let files = [
        dir.path().join("file #1.mov"),
        dir.path().join("café 2.pdf"),
    ];
    for path in &files {
        std::fs::write(path, b"test").unwrap();
    }
    let app = AppHandle::default();
    let expected = files
        .iter()
        .map(|p| p.to_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let clipboard = ClipboardContext::new().unwrap();
    clipboard
        .set_text("compresso-clipboard-check-stale".into())
        .unwrap();
    write_clipboard_files(&files[..1]).unwrap();
    assert_eq!(read_clipboard_media(&app), expected[..1]);
    assert_eq!(
        HANDLED_CHANGE_COUNT.load(Ordering::SeqCst),
        pasteboard_change_count()
    );
    let outputs = expected
        .iter()
        .map(|path| ClipboardFile {
            path: path.clone(),
            file_name: None,
        })
        .collect();
    copy_files_to_clipboard(app.clone(), outputs).await.unwrap();
    // AppKit can return decomposed Unicode even for a composed filename.
    use std::os::unix::fs::MetadataExt;
    let identity = |path: &String| {
        let meta = std::fs::metadata(path).unwrap();
        (meta.dev(), meta.ino())
    };
    let pasted = read_clipboard_media(&app);
    assert!(pasted
        .iter()
        .map(identity)
        .eq(expected.iter().map(identity)));
    assert_eq!(
        HANDLED_CHANGE_COUNT.load(Ordering::SeqCst),
        pasteboard_change_count()
    );
    std::fs::remove_file(&files[0]).unwrap();
    assert!(write_clipboard_files(&files).is_err());
    assert_eq!(
        HANDLED_CHANGE_COUNT.load(Ordering::SeqCst),
        pasteboard_change_count()
    );
}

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

use std::sync::LazyLock;
#[cfg(not(target_os = "linux"))]
use std::{
    sync::{
        atomic::{AtomicIsize, Ordering},
        Mutex,
    },
    time::Duration,
};
use tokio::sync::watch;

#[cfg(not(target_os = "linux"))]
use clipboard_rs::ClipboardContext;

use crate::core::host::AppHandle;

static REQUESTED: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);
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
    supported() && *REQUESTED.borrow()
}

fn should_watch(settings: &crate::core::settings::DomainSettings) -> bool {
    settings.show_menu_bar_icon && settings.watch_clipboard
}

// Called under the settings write lock. Preserve the user's preference while
// hidden and start a fresh session (no replay of hidden copies) on resume.
pub fn sync(app_handle: &AppHandle, settings: &crate::core::settings::DomainSettings) {
    let enabled = should_watch(settings);
    if enabled == *REQUESTED.borrow() {
        return;
    }
    #[cfg(not(target_os = "linux"))]
    if enabled {
        HANDLED_CHANGE_COUNT.store(pasteboard_change_count(), Ordering::SeqCst);
    }
    REQUESTED.send_replace(enabled);
    let _ = app_handle.emit(CLIPBOARD_WATCH_EVENT, enabled);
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
fn poll_change(
    requested: &watch::Receiver<bool>,
    handled: &AtomicIsize,
    count: impl Fn() -> isize,
    read: impl FnOnce() -> Vec<String>,
) -> Option<Vec<String>> {
    let guard = CLIPBOARD_WRITE.try_lock().ok()?;
    if !*requested.borrow() || requested.has_changed().unwrap_or(true) {
        return None;
    }
    let change = count();
    if handled.swap(change, Ordering::SeqCst) == change {
        return None;
    }
    drop(guard);
    let paths = read();
    // Even an off/on cycle invalidates a read that was in flight.
    if paths.is_empty() || requested.has_changed().unwrap_or(true) || count() != change {
        return None;
    }
    Some(paths)
}

#[cfg(not(target_os = "linux"))]
pub fn init(app_handle: &AppHandle) {
    let app_handle = app_handle.clone();
    let mut requested = REQUESTED.subscribe();
    std::thread::spawn(move || loop {
        if !*requested.borrow_and_update() {
            if crate::core::host::runtime()
                .block_on(requested.changed())
                .is_err()
            {
                break;
            }
            continue;
        }
        std::thread::sleep(POLL_INTERVAL);
        let poll = || {
            poll_change(
                &requested,
                &HANDLED_CHANGE_COUNT,
                pasteboard_change_count,
                || read_clipboard_media(&app_handle),
            )
        };
        // The polling thread has no AppKit run loop to drain temporary objects.
        #[cfg(target_os = "macos")]
        let paths = objc::rc::autoreleasepool(poll);
        #[cfg(windows)]
        let paths = poll();
        if let Some(paths) = paths {
            crate::app::tray_window::ingest_drop_zone_paths(paths);
        }
    });
}

#[test]
fn tray_visibility_gates_watching_without_changing_the_preference() {
    for show_menu_bar_icon in [true, false] {
        for watch_clipboard in [true, false] {
            let settings = crate::core::settings::DomainSettings {
                show_menu_bar_icon,
                watch_clipboard,
                ..Default::default()
            };
            assert_eq!(
                should_watch(&settings),
                watch_clipboard && show_menu_bar_icon
            );
        }
    }
}

#[cfg(all(test, not(target_os = "linux")))]
#[test]
fn clipboard_poll_skips_hidden_copies_and_invalidates_in_flight_reads() {
    let (tx, mut rx) = watch::channel(false);
    let handled = AtomicIsize::new(1);
    let unread = || panic!("unexpected clipboard read");
    assert_eq!(
        poll_change(&rx, &handled, || panic!("hidden"), unread),
        None
    );

    // Start at the current pasteboard count, including copies made while hidden.
    handled.store(2, Ordering::SeqCst);
    tx.send_replace(true);
    rx.borrow_and_update();
    assert_eq!(poll_change(&rx, &handled, || 2, unread), None);
    let paths = || vec!["new.png".to_owned()];
    assert_eq!(poll_change(&rx, &handled, || 3, paths), Some(paths()));
    assert_eq!(poll_change(&rx, &handled, || 3, unread), None);
    assert_eq!(
        poll_change(
            &rx,
            &handled,
            || 4,
            || {
                tx.send_replace(false);
                tx.send_replace(true);
                paths()
            }
        ),
        None
    );
    tx.send_replace(false);
    assert_eq!(
        poll_change(&rx, &handled, || panic!("hidden"), unread),
        None
    );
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

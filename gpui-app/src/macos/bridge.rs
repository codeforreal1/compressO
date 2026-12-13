// FFI to the Swift library in `swift-library/` (compiled & linked by `build.rs`).
// Bridges macOS CoreImage HDR dynamic-range processing and the native menu bar
// `NSStatusItem` icon + drag-to-icon events.

// `swift-bridge` resolves `std::ffi::c_void` through `super::`
use std;
use std::sync::OnceLock;

use crossbeam_channel::{Receiver, Sender};

#[derive(Debug, Clone)]
pub enum TrayIconEvent {
    /// Menu bar icon clicked (`open_only == false`) or hovered with dragged files (`open_only == true`).
    /// Coordinates are in GPUI top-left logical screen points.
    Activated {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        open_only: bool,
    },
    /// Files dropped directly onto the menu bar status icon.
    FilesDropped(Vec<std::path::PathBuf>),
    /// Right-click context menu: Open App.
    OpenApp,
    /// Right-click context menu: Quit App.
    QuitApp,
}

static TRAY_TX: OnceLock<Sender<TrayIconEvent>> = OnceLock::new();
static TRAY_RX: OnceLock<Receiver<TrayIconEvent>> = OnceLock::new();

pub fn tray_event_receiver() -> Receiver<TrayIconEvent> {
    let _ = TRAY_TX.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::unbounded();
        let _ = TRAY_RX.set(rx);
        tx
    });
    TRAY_RX
        .get()
        .expect("tray receiver initialized")
        .clone()
}

fn on_tray_icon_clicked(x: f64, y: f64, w: f64, h: f64, open_only: bool) {
    if let Some(tx) = TRAY_TX.get() {
        let _ = tx.send(TrayIconEvent::Activated {
            x,
            y,
            w,
            h,
            open_only,
        });
    }
}

fn on_tray_icon_files_dropped(paths_json: String) {
    if let Ok(paths) = serde_json::from_str::<Vec<String>>(&paths_json) {
        let bufs = paths.into_iter().map(std::path::PathBuf::from).collect();
        if let Some(tx) = TRAY_TX.get() {
            let _ = tx.send(TrayIconEvent::FilesDropped(bufs));
        }
    }
}

fn on_tray_menu_action(action: String) {
    if let Some(tx) = TRAY_TX.get() {
        match action.as_str() {
            "open" => {
                let _ = tx.send(TrayIconEvent::OpenApp);
            }
            "quit" => {
                let _ = tx.send(TrayIconEvent::QuitApp);
            }
            _ => {}
        }
    }
}

#[swift_bridge::bridge]
pub mod ffi {
    extern "Rust" {
        fn on_tray_icon_clicked(x: f64, y: f64, w: f64, h: f64, open_only: bool);
        fn on_tray_icon_files_dropped(pathsJson: String);
        fn on_tray_menu_action(action: String);
    }

    extern "Swift" {
        fn initMenuBarItem(iconPngPath: String, openLabel: String, quitLabel: String);
        fn destroyMenuBarItem();
        fn setMenuBarProgressTitle(title: String);
        fn applyPopoverVibrancy();

        fn imageDynamicRangeInfo(path: String) -> String;
        fn processImageDynamicRange(
            inputPath: String,
            outputPath: String,
            mode: String,
            intensity: f32,
            stripMetadata: bool,
            sdrOutputPath: String,
        ) -> String;
        fn encodeHdrJpeg(
            basePath: String,
            hdrPath: String,
            outputPath: String,
            quality: u8,
            stripMetadata: bool,
        ) -> String;
    }
}

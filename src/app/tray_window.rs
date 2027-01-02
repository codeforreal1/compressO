//! Shared GPUI Drop Zone for the macOS menu bar, Windows tray and Linux StatusNotifierItem.
//!
//! Uses CompressO's `tray.png` template icon in the macOS menu bar (`NSStatusItem`
//! via `swift-library/tray_status_item.swift`) and opens a frosted-glass GPUI `PopUp`
//! window (native blur and system-themed tint,
//! always following the OS Light/Dark appearance) anchored near the icon.
//!
//! Feature & UI parity with Tauri's `TrayWindow` (`src/routes/webviews/tray/index.tsx`)
//! and `DropQueueList` (`src/ui/DropQueueList/index.tsx`):
//! - Left-click toggles popover; hosts forwarding right-click show `Open App` / `Quit App`.
//! - Clicking outside dismisses unless Pinned; dragging over the menu bar icon opens it.
//! - Auto-compress ON: dropped/pasted/clipboard files queue into `core::drop_queue` &
//!   `core::queue_runner` with live progress, Pause/Resume, Stop/Clear, Reveal, Retry, Remove,
//!   and live `%` progress in the macOS menu bar title.
//! - Auto-compress OFF: dropped/pasted/clipboard files are staged in `"N items ready"` until
//!   the user clicks the CompressO logo button to open them in the main window.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    div, point, px, size, AnimationExt, AnyElement, AnyWindowHandle, AppContext, Bounds, Context,
    DragMoveEvent, ExternalPaths, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseExitEvent, ParentElement, Render, StatefulInteractiveElement, Styled,
    TaskExt, Window, WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions,
};

use crate::core::drop_queue::{self, DropQueueItem, DropQueueItemStatus};
use crate::core::host::AppHandle;
use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::is_supported_media;
use crate::i18n::{t_fmt, t_or};
use crate::ui::motion::{anim, FAST_MS};
use crate::ui::tokens::{rgba, ThemeTokens, UiAccent, ZINC_900};
use crate::ui::{
    CircularProgress, CircularProgressSize, CompressoIcon, CompressoIconName, DashedBorder,
    InfoTooltip, Progress, ProgressColor, ProgressSize, Switch, Tooltip, TooltipPlacement,
};

#[cfg(any(windows, target_os = "linux", test))]
mod placement;

pub const TRAY_POPOVER_W: f32 = 304.0;
// Match the native Windows popup corners and the custom macOS frame.
const TRAY_CORNER_RADIUS: f32 = if cfg!(windows) { 8.0 } else { 14.0 };
pub const TRAY_POPOVER_H_EMPTY: f32 = 352.0;
pub const TRAY_POPOVER_H_MAX: f32 = 388.0;

#[cfg(target_os = "macos")]
const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/images/tray.png");

// ---------------------------------------------------------------------------
// Staged dropped files (when auto-compress is OFF)
// ---------------------------------------------------------------------------

static STAGED_FILES: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn staged_store() -> &'static Mutex<Vec<String>> {
    STAGED_FILES.get_or_init(|| Mutex::new(Vec::new()))
}

fn is_supported_drop_path(path: &str) -> bool {
    let p = Path::new(path);
    p.is_dir() || is_supported_media(p)
}

/// Add supported files/folders to the tray's staged list (deduplicated).
pub fn add_staged_files(paths: Vec<String>) -> usize {
    let mut skipped = 0usize;
    if let Ok(mut guard) = staged_store().lock() {
        for p in paths {
            if !is_supported_drop_path(&p) {
                skipped += 1;
                continue;
            }
            if !guard.iter().any(|existing| existing == &p) {
                guard.push(p);
            }
        }
    }
    skipped
}

pub fn get_staged_files() -> Vec<String> {
    staged_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn remove_staged_file(path: &str) {
    if let Ok(mut guard) = staged_store().lock() {
        guard.retain(|p| p != path);
    }
}

pub fn clear_staged_files() {
    if let Ok(mut guard) = staged_store().lock() {
        guard.clear();
    }
}

pub fn take_staged_files() -> Vec<String> {
    staged_store()
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

/// Route dropped / pasted / clipboard paths according to `auto_compress`.
pub fn ingest_drop_zone_paths(paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    let host = AppHandle::default();
    drop_queue::sync_auto_compress_from_core(&host);
    if drop_queue::is_auto_compress_enabled() {
        drop_queue::add_to_queue(&host, paths, is_supported_drop_path);
    } else {
        add_staged_files(paths);
    }
}

/// Whether at least one Drop Zone preset saves automatically without asking where.
pub fn can_auto_compress_from_core() -> bool {
    let host = AppHandle::default();
    let settings = crate::core::settings::get(&host);
    let presets = crate::core::presets::get(&host);
    let can_any = [
        ("video", Some(settings.drop_zone_video_preset_id.as_str())),
        ("image", Some(settings.drop_zone_image_preset_id.as_str())),
        ("audio", Some(settings.drop_zone_audio_preset_id.as_str())),
        ("document", Some(settings.drop_zone_document_preset_id.as_str())),
    ]
    .into_iter()
    .any(|(media_type, choice)| {
        let id = crate::core::planning::resolve_preset_choice_id(choice, media_type, &presets);
        crate::core::planning::resolve_preset_output(Some(&id), &presets, &settings)
            .saves_automatically()
    });
    can_any
}

fn update_domain_setting(mutate: impl FnOnce(&mut crate::core::settings::DomainSettings)) {
    let host = AppHandle::default();
    let _ = crate::core::settings::update_with(&host, |d| {
        mutate(d);
        Ok(())
    });
}

// ---------------------------------------------------------------------------
// Controller state & macOS menu bar lifecycle
// ---------------------------------------------------------------------------

/// Shared handle to the currently open tray popover window (if any) and pinned state.
#[derive(Clone, Default)]
struct TrayControllerState {
    popover_window: Arc<Mutex<Option<AnyWindowHandle>>>,
    is_pinned: Arc<Mutex<bool>>,
}

/// Ensure the embedded `tray.png` exists on disk and initialize the macOS menu bar icon.
#[cfg(target_os = "macos")]
pub fn sync_menu_bar_icon(show: bool, _cx: &mut gpui_kit::App) {
    if !show {
        crate::macos::bridge::ffi::destroyMenuBarItem();
        return;
    }
    let Some(cache_dir) = crate::core::paths::app_cache_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&cache_dir);
    let icon_path = cache_dir.join("tray-icon.png");
    if !icon_path.is_file() {
        let _ = std::fs::write(&icon_path, TRAY_ICON_PNG);
    }
    crate::macos::bridge::ffi::initMenuBarItem(
        icon_path.to_string_lossy().to_string(),
        t_or("dropZone.openApp", "Open App").to_string(),
        t_or("dropZone.quitApp", "Quit App").to_string(),
    );
}

#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
pub fn sync_menu_bar_icon(show: bool, cx: &mut gpui_kit::App) {
    windows::set_visible(show, cx);
}

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "linux")]
pub fn sync_menu_bar_icon(show: bool, _cx: &mut gpui_kit::App) {
    linux::set_visible(show);
}

/// Compute the live menu bar progress title (`" 42%"` while compressing, `""` otherwise)
/// and numeric percentage (for the macOS Dock icon badge).
#[cfg(target_os = "macos")]
fn compute_queue_progress(items: &[DropQueueItem], is_paused: bool) -> (String, Option<f64>) {
    if is_paused {
        return (String::new(), None);
    }
    let active_batch = items
        .iter()
        .find(|i| i.status == DropQueueItemStatus::Compressing)
        .or_else(|| {
            items
                .iter()
                .find(|i| i.status == DropQueueItemStatus::Waiting)
        })
        .map(|i| i.batch_id.as_str());
    let Some(batch_id) = active_batch else {
        return (String::new(), None);
    };
    let mut count = 0usize;
    let mut sum = 0.0f64;
    for item in items.iter().filter(|i| i.batch_id == batch_id) {
        count += 1;
        match item.status {
            DropQueueItemStatus::Done
            | DropQueueItemStatus::Failed
            | DropQueueItemStatus::Cancelled => sum += 100.0,
            DropQueueItemStatus::Compressing => sum += item.progress.clamp(0.0, 100.0),
            DropQueueItemStatus::Waiting => {}
        }
    }
    if count == 0 {
        return (String::new(), None);
    }
    let pct_f = (sum / count as f64).clamp(0.0, 100.0);
    let pct = pct_f.round() as u32;
    (format!(" {pct}%"), Some(pct_f))
}

/// Start the macOS menu bar status item and background event bridge that toggles
/// the GPUI `PopUp` tray popover window and updates menu bar progress.
pub fn start_tray_controller(
    main_window_slot: Arc<Mutex<Option<AnyWindowHandle>>>,
    main_app_slot: Arc<Mutex<Option<gpui_kit::Entity<super::CompressoApp>>>>,
    cx: &mut gpui_kit::App,
) {
    let host = AppHandle::default();
    // The tray can outlive the main window. Follow settings from every writer.
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let event = crate::core::domain::CustomEvents::CoreSettingsChanged;
    let id = host.listen_any(event.as_ref(), move |_| {
        let _ = tx.try_send(());
    });
    let guard = crate::core::host::EventListenerGuard::for_app(host.clone(), id);
    let domain = crate::core::settings::get(&host);
    let mut visible = domain.show_menu_bar_icon;
    cx.spawn(async move |cx| {
        let _guard = guard;
        while rx.recv().await.is_some() {
            let show = crate::core::settings::get(&host).show_menu_bar_icon;
            if show != visible {
                visible = show;
                cx.update(|cx| sync_menu_bar_icon(show, cx));
            }
        }
    }).detach();

    #[cfg(target_os = "macos")]
    {
        sync_menu_bar_icon(domain.show_menu_bar_icon, cx);

        let rx = crate::macos::bridge::tray_event_receiver();
        let state = TrayControllerState::default();

        cx.spawn(async move |cx| {
            let mut last_dock_active = false;
            let mut ticks: u32 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(35))
                    .await;
                ticks = ticks.wrapping_add(1);

                // Every ~210ms, keep the macOS menu bar & Dock progress in
                // sync. The main window's own compression wins over the
                // drop queue (Tauri parity); the queue shows only when
                // the main window is idle. Both go through the dock
                // funnel, which sets badge + menu bar title together.
                if ticks % 6 == 0 {
                    let (busy, tenths) = main_window_status();
                    let main_pct = busy.then_some(f64::from(tenths) / 10.0);
                    let items = drop_queue::get_drop_queue(AppHandle::default());
                    let paused = drop_queue::is_drop_queue_paused();
                    let (_queue_title, queue_pct) =
                        compute_queue_progress(&items, paused);
                    match main_pct.or(queue_pct.filter(|p| *p > 0.0)) {
                        Some(pct) => {
                            let _ =
                                crate::sys::dock::set_dock_progress(AppHandle::default(), pct);
                            last_dock_active = true;
                        }
                        None => {
                            if last_dock_active {
                                let _ = crate::sys::dock::set_dock_progress(
                                    AppHandle::default(),
                                    0.0,
                                );
                                last_dock_active = false;
                            }
                        }
                    }
                }

                while let Ok(evt) = rx.try_recv() {
                    match evt {
                        crate::macos::bridge::TrayIconEvent::Activated {
                            x,
                            y,
                            w,
                            h,
                            open_only,
                        } => {
                            let st = state.clone();
                            let mw = main_window_slot.clone();
                            let ma = main_app_slot.clone();
                            let _ = cx.update(|cx| {
                                handle_tray_activated(
                                    &st,
                                    mw,
                                    ma,
                                    (x as f32, y as f32, w as f32, h as f32),
                                    open_only,
                                    cx,
                                );
                            });
                        }
                        crate::macos::bridge::TrayIconEvent::FilesDropped(paths) => {
                            let strs: Vec<String> = paths
                                .into_iter()
                                .map(|p| p.to_string_lossy().to_string())
                                .collect();
                            ingest_drop_zone_paths(strs);
                        }
                        crate::macos::bridge::TrayIconEvent::OpenApp => {
                            let st = state.clone();
                            let mw = main_window_slot.clone();
                            let ma = main_app_slot.clone();
                            let _ = cx.update(|cx| {
                                close_popover_if_open(&st, cx);
                                open_main_and_flush_staged(&mw, &ma, cx);
                            });
                        }
                        crate::macos::bridge::TrayIconEvent::QuitApp => {
                            let st = state.clone();
                            let mw = main_window_slot.clone();
                            let ma = main_app_slot.clone();
                            if let Some(reason) = crate::sys::quit::quit_reason() {
                                // Open the main window first so the sheet-modal
                                // dialog has a visible window to attach to (it
                                // may be hidden in menu-bar-only mode).
                                let _ = cx.update(|cx| {
                                    open_main_and_flush_staged(&mw, &ma, cx);
                                });
                                let texts =
                                    crate::sys::quit::quit_dialog_texts(reason, false);
                                if !crate::sys::quit::show_quit_dialog_async(&texts).await {
                                    continue;
                                }
                                crate::sys::quit::mark_quit_confirmed();
                            }
                            let _ = cx.update(|cx| {
                                close_popover_if_open(&st, cx);
                                cx.quit();
                            });
                        }
                    }
                }
            }
        })
        .detach();
    }

    #[cfg(windows)]
    windows::start(domain.show_menu_bar_icon, main_window_slot, main_app_slot, cx);

    #[cfg(target_os = "linux")]
    linux::start(domain.show_menu_bar_icon, main_window_slot, main_app_slot, cx);
}

fn compute_popover_height(queue_len: usize, staged_len: usize, is_auto_compressing: bool) -> f32 {
    let list_len = if is_auto_compressing && queue_len > 0 {
        queue_len
    } else if staged_len > 0 {
        staged_len
    } else if queue_len > 0 {
        queue_len
    } else {
        0
    };
    if list_len == 0 {
        TRAY_POPOVER_H_EMPTY
    } else {
        (132.0 + list_len as f32 * 40.0).clamp(TRAY_POPOVER_H_EMPTY, TRAY_POPOVER_H_MAX)
    }
}

fn handle_tray_activated(
    state: &TrayControllerState,
    main_window_slot: Arc<Mutex<Option<AnyWindowHandle>>>,
    main_app_slot: Arc<Mutex<Option<gpui_kit::Entity<super::CompressoApp>>>>,
    icon_rect: (f32, f32, f32, f32),
    open_only: bool,
    cx: &mut gpui_kit::App,
) {
    let existing = state.popover_window.lock().ok().and_then(|g| *g);
    if let Some(handle) = existing {
        if open_only {
            let _ = handle.update(cx, |_, window, _| {
                window.activate_window();
            });
            return;
        }
        // Toggle closed
        if let Ok(mut g) = state.popover_window.lock() {
            *g = None;
        }
        if let Ok(mut p) = state.is_pinned.lock() {
            *p = false;
        }
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
        return;
    }

    // Compute initial height based on current queue / staged items.
    let queue_len = drop_queue::get_drop_queue(AppHandle::default()).len();
    let staged_len = get_staged_files().len();
    let initial_h =
        compute_popover_height(queue_len, staged_len, drop_queue::is_auto_compress_enabled());

    let options = tray_options(icon_rect, TRAY_POPOVER_W, initial_h, cx);
    let pop_slot = state.popover_window.clone();
    let pin_slot = state.is_pinned.clone();
    #[cfg(target_os = "linux")]
    if let Ok(mut pinned) = pin_slot.lock() {
        *pinned = true;
    }
    cx.activate(true);
    // Open directly via `cx.open_window` (without `gpui_kit::Root`) so the tray
    // popover is never painted over by the main window's `theme.colors.background`
    // and stays 100% independent of the main window's Tinted Window setting.
    let build = move |window: &mut Window, cx: &mut gpui_kit::App| {
        // Windows displays acrylic as a solid fill until the popup has focus.
        #[cfg(windows)]
        window.activate_window();
        // Request normal focus once mapped. Compositors may decline, so
        // never take exclusive keyboard focus or require it for dismissal.
        #[cfg(target_os = "linux")]
        window.on_next_frame(|window, _| {
            if !window.is_window_active() {
                window.activate_window();
            }
        });
        let win_handle = window.window_handle();
        if let Ok(mut g) = pop_slot.lock() {
            *g = Some(win_handle);
        }
        cx.new(|cx| {
            TrayPopoverView::new(
                pop_slot.clone(),
                pin_slot.clone(),
                main_window_slot.clone(),
                main_app_slot.clone(),
                initial_h,
                window,
                cx,
            )
        })
    };
    open_popup(options, build, cx);
}

fn tray_options(
    icon_rect: (f32, f32, f32, f32),
    width: f32,
    height: f32,
    cx: &gpui_kit::App,
) -> WindowOptions {
    let zoom = crate::ui_scale::popup_zoom();
    let (width, height) = (width * zoom, height * zoom);
    let (ix, iy, iw, ih) = icon_rect;
    let display = cx
        .displays()
        .into_iter()
        .find(|d| {
            let b = d.bounds();
            b.contains(&point(px(ix), px(iy)))
        })
        .or_else(|| cx.primary_display());
    let area = display.as_ref().map(|d| {
        if cfg!(target_os = "macos") {
            d.bounds()
        } else {
            d.visible_bounds()
        }
    });
    let screen = display
        .as_ref()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.))));
    let area = area.unwrap_or(screen);
    let x = ix + iw * 0.5;
    let y = iy + ih * 0.5;
    #[cfg(target_os = "macos")]
    let (pop_x, pop_y) = {
        let left = f32::from(area.left()) + 8.;
        (
            (x - width * 0.5).clamp(left, (f32::from(area.right()) - width - 8.).max(left)),
            (y + ih * 0.5 + 6.).max(f32::from(area.top()) + 26.),
        )
    };
    #[cfg(windows)]
    let (_, pop_x, pop_y) = placement::place(screen, area, x, y, width, height, 4.);
    #[cfg(target_os = "linux")]
    let (edge, pop_x, pop_y) = linux::position(screen, area, x, y, width, height);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(pop_x), px(pop_y)),
            size(px(width), px(height)),
        ))),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        // Windows only starts moves on explicitly marked caption hit regions.
        is_movable: cfg!(any(windows, target_os = "linux")),
        is_resizable: false,
        is_minimizable: false,
        // macOS installs its own NSVisualEffectView in TrayPopoverView::new.
        window_background: if cfg!(windows) {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        ..Default::default()
    };

    #[cfg(target_os = "linux")]
    let options = {
        let mut options = options;
        options.app_id = Some(crate::core::paths::APP_IDENTIFIER.into());
        options.display_id = display.as_ref().map(|d| d.id());
        if cx.compositor_name() == "Wayland" {
            linux::configure(&mut options, area, edge);
        }
        options
    };
    options
}

fn open_popup<V: Render + 'static>(
    options: WindowOptions,
    build: impl FnOnce(&mut Window, &mut gpui_kit::App) -> gpui_kit::Entity<V> + Clone + 'static,
    cx: &mut gpui_kit::App,
) {
    #[cfg(target_os = "linux")]
    if matches!(options.kind, WindowKind::LayerShell(_)) {
        let bounds = options.window_bounds;
        let open = cx.open_window(options, build.clone());
        cx.spawn(async move |cx| {
            if let Err(err) = open.await {
                log::debug!("Layer popup unavailable, using a floating window: {err}");
                let _ = cx.update(|cx| {
                    cx.open_window(
                        WindowOptions {
                            window_bounds: bounds,
                            app_id: Some(crate::core::paths::APP_IDENTIFIER.into()),
                            titlebar: None,
                            kind: WindowKind::Floating,
                            is_resizable: false,
                            is_minimizable: false,
                            window_background: WindowBackgroundAppearance::Transparent,
                            ..Default::default()
                        },
                        build,
                    )
                    .detach_and_log_err(cx);
                });
            }
        })
        .detach();
        return;
    }
    cx.open_window(options, build).detach_and_log_err(cx);
}

fn close_popover_if_open(state: &TrayControllerState, cx: &mut gpui_kit::App) {
    let existing = state.popover_window.lock().ok().and_then(|mut g| g.take());
    if let Ok(mut p) = state.is_pinned.lock() {
        *p = false;
    }
    if let Some(handle) = existing {
        let _ = handle.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
}

fn open_main_and_flush_staged(
    main_window_slot: &Arc<Mutex<Option<AnyWindowHandle>>>,
    main_app_slot: &Arc<Mutex<Option<gpui_kit::Entity<super::CompressoApp>>>>,
    cx: &mut gpui_kit::App,
) {
    let paths = take_staged_files().into_iter().map(PathBuf::from).collect();
    super::open_or_focus_main_window(paths, main_window_slot, main_app_slot, cx);
}

// ---------------------------------------------------------------------------
// Queue formatting helpers (1:1 with `src/ui/DropQueueList/index.tsx`)
// ---------------------------------------------------------------------------

pub(crate) fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

fn media_icon_for_path(path: &str) -> CompressoIconName {
    let p = Path::new(path);
    if p.is_dir() {
        return CompressoIconName::FileExplorer;
    }
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aiff" | "aif" => {
            CompressoIconName::Music
        }
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "mts" | "m2ts" | "ts" | "flv"
        | "wmv" | "ogv" | "3gp" => CompressoIconName::Video,
        ext if crate::core::document::EXTENSIONS.contains(&ext) => CompressoIconName::Document,
        _ => CompressoIconName::Image,
    }
}

/// Truncate long filenames in the middle so the extension at the end always stays visible
/// (e.g. `Welcome to MKBHQ! The…udio.mp4`).
fn truncate_middle_filename(name: &str, max_chars: usize) -> String {
    let total = name.chars().count();
    if total <= max_chars || max_chars < 8 {
        return name.to_string();
    }
    // Keep extension (up to 10 chars) + last 3 stem chars intact at the tail.
    let tail_len = match name.rfind('.') {
        Some(dot_byte) if dot_byte > 0 => {
            let ext_chars = name[dot_byte..].chars().count();
            if ext_chars <= 10 {
                (ext_chars + 3).min(max_chars / 2)
            } else {
                (max_chars / 3).max(4)
            }
        }
        _ => (max_chars / 3).max(4),
    };
    let head_len = max_chars.saturating_sub(tail_len + 1).max(3);
    let head: String = name.chars().take(head_len).collect();
    let tail: String = name
        .chars()
        .skip(total.saturating_sub(tail_len))
        .collect();
    format!("{head}…{tail}")
}

pub(crate) fn queue_item_message(item: &DropQueueItem) -> Option<String> {
    match item.reason.as_deref() {
        Some("larger") => Some(t_or("queue.notSavedLarger", "Not saved (larger than original)").to_string()),
        Some("noSaveLocation") => Some(t_or("queue.noSaveLocation", "Set a save location in Settings").to_string()),
        Some("saveFailed") if item.page_retry.is_some() => {
            let saved = item.saved_paths.len();
            let total = saved + item.output_paths.len();
            Some(format!("{saved}/{total} · {}", crate::i18n::t("queue.saveFailed")))
        }
        Some("saveFailed") => Some(t_or("queue.saveFailed", "Could not save output").to_string()),
        Some("accessDenied") => Some(t_or("queue.accessDenied", "Permission denied").to_string()),
        Some("compressFailed") => Some(t_or("queue.compressFailed", "Compression failed").to_string()),
        _ => item.message.clone(),
    }
}

pub(crate) fn has_replaced_original(item: &DropQueueItem) -> bool {
    if item.replaced_original {
        return true;
    }
    if let Some(ref saved) = item.saved_path {
        return saved.replace('\\', "/") == item.path.replace('\\', "/");
    }
    false
}

pub(crate) fn is_progress_unknown(item: &DropQueueItem) -> bool {
    item.status == DropQueueItemStatus::Compressing && item.progress <= 0.0
}

pub(crate) fn retry_unprocessed_items(items: &[DropQueueItem]) {
    let host = AppHandle::default();
    for item in items {
        if matches!(
            item.status,
            DropQueueItemStatus::Cancelled | DropQueueItemStatus::Failed
        ) {
            drop_queue::retry_drop_queue_item(host.clone(), item.id.clone());
        }
    }
}

pub(crate) fn queue_summary(items: &[DropQueueItem], is_paused: bool) -> String {
    let pending_count = items
        .iter()
        .filter(|i| {
            matches!(
                i.status,
                DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
            )
        })
        .count();
    if pending_count == 0 {
        let failed_count = items
            .iter()
            .filter(|i| i.status == DropQueueItemStatus::Failed)
            .count();
        let cancelled_count = items
            .iter()
            .filter(|i| i.status == DropQueueItemStatus::Cancelled)
            .count();
        if cancelled_count > 0 {
            let cancelled = t_fmt(
                "queue.summary.cancelled",
                "{{count}} cancelled",
                &[("count", &cancelled_count.to_string())],
            );
            if failed_count > 0 {
                let failed = t_fmt(
                    "queue.summary.failed",
                    "{{count}} failed",
                    &[("count", &failed_count.to_string())],
                );
                return t_fmt(
                    "queue.summary.cancelledAndFailed",
                    "{{cancelled}}, {{failed}}",
                    &[("cancelled", &cancelled), ("failed", &failed)],
                );
            }
            return cancelled;
        }
        return if failed_count > 0 {
            t_fmt(
                "queue.summary.failed",
                "{{count}} failed",
                &[("count", &failed_count.to_string())],
            )
        } else {
            t_or("queue.summary.complete", "Complete").to_string()
        };
    }

    let finished_count = items.len().saturating_sub(pending_count);
    let position = finished_count + 1;
    let is_compressing = items
        .iter()
        .any(|i| i.status == DropQueueItemStatus::Compressing);
    if is_paused {
        if is_compressing {
            t_fmt(
                "queue.summary.pausing",
                "Pausing ({{position}} of {{total}})",
                &[
                    ("position", &position.to_string()),
                    ("total", &items.len().to_string()),
                ],
            )
        } else {
            t_fmt(
                "queue.summary.paused",
                "Paused ({{count}})",
                &[("count", &pending_count.to_string())],
            )
        }
    } else if is_compressing {
        t_fmt(
            "queue.summary.compressing",
            "Compressing {{position}} of {{total}}",
            &[
                ("position", &position.to_string()),
                ("total", &items.len().to_string()),
            ],
        )
    } else {
        t_fmt(
            "queue.summary.waiting",
            "Waiting ({{count}})",
            &[("count", &pending_count.to_string())],
        )
    }
}

/// Fingerprint of queue + staged + settings state so our 120ms sync loop only calls
/// `cx.notify()` when visible data actually changes.
#[derive(PartialEq)]
struct TrayStateSnapshot {
    queue_sig: Vec<(String, u8, i32, Option<u64>, Option<u64>, Option<String>)>,
    staged_files: Vec<String>,
    is_paused: bool,
    auto_compress: bool,
    can_auto_compress: bool,
    show_menu_bar_icon: bool,
    watch_clipboard: bool,
    main_busy: bool,
    /// Main-window progress in tenths of a percent (0..=1000).
    main_progress: u16,
}

fn main_window_status() -> (bool, u16) {
    use crate::core::compression_status::{get_compression_status, CompressionState};
    let status = get_compression_status(AppHandle::default());
    if status.state == CompressionState::Compressing {
        (true, (status.progress * 10.0).round() as u16)
    } else {
        (false, 0)
    }
}

fn capture_snapshot() -> (TrayStateSnapshot, Vec<DropQueueItem>) {
    let host = AppHandle::default();
    let items = drop_queue::get_drop_queue(host.clone());
    let staged_files = get_staged_files();
    let is_paused = drop_queue::is_drop_queue_paused();
    let domain = crate::core::settings::get(&host);
    let can_auto = can_auto_compress_from_core();
    let (main_busy, main_progress) = main_window_status();

    let queue_sig = items
        .iter()
        .map(|i| {
            let st = match i.status {
                DropQueueItemStatus::Waiting => 0,
                DropQueueItemStatus::Compressing => 1,
                DropQueueItemStatus::Done => 2,
                DropQueueItemStatus::Failed => 3,
                DropQueueItemStatus::Cancelled => 4,
            };
            (
                i.id.clone(),
                st,
                (i.progress * 10.0) as i32,
                i.original_size,
                i.output_size,
                i.saved_path.clone(),
            )
        })
        .collect();

    let snap = TrayStateSnapshot {
        queue_sig,
        staged_files,
        is_paused,
        auto_compress: domain.auto_compress,
        can_auto_compress: can_auto,
        show_menu_bar_icon: domain.show_menu_bar_icon,
        watch_clipboard: domain.watch_clipboard,
        main_busy,
        main_progress,
    };
    (snap, items)
}

// ---------------------------------------------------------------------------
// TrayPopoverView
// ---------------------------------------------------------------------------

struct TrayPopoverView {
    #[cfg(target_os = "linux")]
    manual_only: bool,
    focus: gpui_kit::FocusHandle,
    popover_window: Arc<Mutex<Option<AnyWindowHandle>>>,
    is_pinned: Arc<Mutex<bool>>,
    main_window_slot: Arc<Mutex<Option<AnyWindowHandle>>>,
    main_app_slot: Arc<Mutex<Option<gpui_kit::Entity<super::CompressoApp>>>>,
    is_dragging: bool,
    queue_items: Vec<DropQueueItem>,
    staged_files: Vec<String>,
    is_paused: bool,
    auto_compress: bool,
    can_auto_compress: bool,
    show_menu_bar_icon: bool,
    watch_clipboard: bool,
    main_busy: bool,
    /// Main-window compression progress percent (0..=100).
    main_progress: f32,
    current_height: f32,
    _poll_task: gpui_kit::Task<()>,
}

impl TrayPopoverView {
    fn new(
        popover_window: Arc<Mutex<Option<AnyWindowHandle>>>,
        is_pinned: Arc<Mutex<bool>>,
        main_window_slot: Arc<Mutex<Option<AnyWindowHandle>>>,
        main_app_slot: Arc<Mutex<Option<gpui_kit::Entity<super::CompressoApp>>>>,
        initial_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pop_clear = popover_window.clone();
        // Wayland focus can follow the pointer before it reaches the popup.
        // Only enable automatic dismissal on X11 after confirming focus.
        #[cfg(target_os = "linux")]
        if cx.compositor_name() == "X11" {
            cx.on_next_frame(window, |this, window, cx| {
                if window.is_window_active() {
                    this.manual_only = false;
                    if let Ok(mut pinned) = this.is_pinned.lock() {
                        *pinned = false;
                    }
                    cx.notify();
                }
            });
        }
        let pin_check = is_pinned.clone();
        cx.observe_window_activation(window, move |_this, window, _cx| {
            if !window.is_window_active() {
                let pinned = pin_check.lock().map(|g| *g).unwrap_or(false);
                if !pinned {
                    #[cfg(target_os = "linux")]
                    linux::dismissed_on_blur();
                    if let Ok(mut g) = pop_clear.lock() {
                        *g = None;
                    }
                    window.remove_window();
                }
            }
        })
        .detach();

        #[cfg(target_os = "macos")]
        crate::macos::bridge::ffi::applyPopoverVibrancy();

        cx.observe_window_appearance(window, |_this, _window, cx| {
            cx.notify();
        })
        .detach();

        let (initial_snap, initial_items) = capture_snapshot();
        let poll_win = window.window_handle();

        let poll_task = cx.spawn(async move |this, cx| {
            let mut prev_snap = initial_snap;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let keep_going = cx.update(|cx| {
                    let (next_snap, next_items) = capture_snapshot();
                    if next_snap == prev_snap {
                        return this.upgrade().is_some();
                    }
                    let is_auto = next_snap.auto_compress && next_snap.can_auto_compress;
                    let target_h = compute_popover_height(
                        next_items.len(),
                        next_snap.staged_files.len(),
                        is_auto,
                    );

                    let updated = this
                        .update(cx, |view, cx| {
                            view.queue_items = next_items;
                            view.staged_files = next_snap.staged_files.clone();
                            view.is_paused = next_snap.is_paused;
                            view.auto_compress = next_snap.auto_compress;
                            view.can_auto_compress = next_snap.can_auto_compress;
                            view.show_menu_bar_icon = next_snap.show_menu_bar_icon;
                            view.watch_clipboard = next_snap.watch_clipboard;
                            view.main_busy = next_snap.main_busy;
                            view.main_progress = next_snap.main_progress as f32 / 10.0;
                            let height_changed = (view.current_height - target_h).abs() > 0.5;
                            if height_changed {
                                view.current_height = target_h;
                                let _ = poll_win.update(cx, |_, window, _| {
                                    window.resize(size(px(TRAY_POPOVER_W), px(target_h)));
                                });
                            }
                            cx.notify();
                        })
                        .is_ok();
                    prev_snap = next_snap;
                    updated
                });
                if !keep_going {
                    break;
                }
            }
        });

        let (
            staged_files,
            is_paused,
            auto_compress,
            can_auto_compress,
            show_menu_bar_icon,
            watch_clipboard,
            main_busy,
            main_progress,
        ) = {
            let host = AppHandle::default();
            let domain = crate::core::settings::get(&host);
            let can_auto = can_auto_compress_from_core();
            let (main_busy, main_progress_tenths) = main_window_status();
            (
                get_staged_files(),
                drop_queue::is_drop_queue_paused(),
                domain.auto_compress,
                can_auto,
                domain.show_menu_bar_icon,
                domain.watch_clipboard,
                main_busy,
                main_progress_tenths as f32 / 10.0,
            )
        };

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            #[cfg(target_os = "linux")]
            manual_only: true,
            popover_window,
            is_pinned,
            main_window_slot,
            main_app_slot,
            is_dragging: false,
            queue_items: initial_items,
            staged_files,
            is_paused,
            auto_compress,
            can_auto_compress,
            show_menu_bar_icon,
            watch_clipboard,
            main_busy,
            main_progress,
            current_height: initial_height,
            _poll_task: poll_task,
        }
    }

    fn close_self(&self, window: &mut Window) {
        if let Ok(mut g) = self.popover_window.lock() {
            *g = None;
        }
        if let Ok(mut p) = self.is_pinned.lock() {
            *p = false;
        }
        window.remove_window();
    }

    fn refresh_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (snap, items) = capture_snapshot();
        self.queue_items = items;
        self.staged_files = snap.staged_files;
        self.is_paused = snap.is_paused;
        self.auto_compress = snap.auto_compress;
        self.can_auto_compress = snap.can_auto_compress;
        self.show_menu_bar_icon = snap.show_menu_bar_icon;
        self.watch_clipboard = snap.watch_clipboard;
        self.main_busy = snap.main_busy;
        self.main_progress = snap.main_progress as f32 / 10.0;

        let is_auto = self.auto_compress && self.can_auto_compress;
        let target_h = compute_popover_height(self.queue_items.len(), self.staged_files.len(), is_auto);
        if (self.current_height - target_h).abs() > 0.5 {
            self.current_height = target_h;
            window.resize(size(px(TRAY_POPOVER_W), px(target_h)));
        }
        cx.notify();
    }

    fn render_clipboard_switch(
        &self,
        id: &'static str,
        system_dark: bool,
        muted: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !crate::sys::clipboard_watch::supported() || !self.show_menu_bar_icon {
            return div().into_any_element();
        }
        let view = cx.entity();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                Switch::new(id)
                    .xs()
                    .dark(system_dark)
                    .checked(self.watch_clipboard)
                    .on_change(move |v, window, cx| {
                        update_domain_setting(|d| d.watch_clipboard = v);
                        view.update(cx, |this, cx| this.refresh_now(window, cx));
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(t_or("settings.dropZone.clipboard.watch.title", "Watch clipboard")),
            )
            .into_any_element()
    }

    fn render_empty_drop_zone(
        &self,
        system_dark: bool,
        fg: gpui_kit::Hsla,
        muted: gpui_kit::Hsla,
        primary: gpui_kit::Hsla,
        drop_bg: gpui_kit::Hsla,
        is_auto_compressing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("tray-drop-zone")
            .relative()
            .flex_1()
            .w_full()
            .rounded(px(TRAY_CORNER_RADIUS))
            .bg(drop_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .px(px(12.0))
            .child(
                DashedBorder::new(TRAY_CORNER_RADIUS)
                    .active(self.is_dragging)
                    .dark(system_dark),
            )
            .child(
                CompressoIcon::new(CompressoIconName::AddMedia)
                    .size(38.0)
                    .color(primary),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if self.is_dragging { primary } else { fg })
                    .text_center()
                    .child(if self.is_dragging {
                        t_or("dropZone.release", "Release to add the media")
                    } else if is_auto_compressing {
                        t_or("dropZone.dropToCompress", "Drop or paste media here to compress")
                    } else {
                        t_or("dropZone.dropToStore", "Drop or paste media here to store")
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .text_center()
                    .child(t_or(
                        "dropZone.mediaTypes",
                        "Videos, images, or folders...",
                    )),
            )
            // Inline Settings -> Drop Zone switches (matching Tauri 1:1)
            .child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child({
                                let view = cx.entity();
                                Switch::new("tray-auto-compress-sw")
                                    .xs()
                                    .dark(system_dark)
                                    .checked(is_auto_compressing)
                                    .disabled(!self.can_auto_compress)
                                    .on_change(move |v, window, cx| {
                                        update_domain_setting(|d| d.auto_compress = v);
                                        view.update(cx, |this, cx| this.refresh_now(window, cx));
                                    })
                            })
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(t_or(
                                        "settings.dropZone.compression.autoCompress.title",
                                        "Compress automatically",
                                    )),
                            )
                            .when(!self.can_auto_compress, |d| {
                                d.child(
                                    InfoTooltip::new("tray-auto-compress-info").content(
                                        crate::i18n::t("settings.dropZone.compression.autoCompress.needsSaveLocation"),
                                    ),
                                )
                            }),
                    )
                    .child(self.render_clipboard_switch(
                        "tray-clip-empty-sw",
                        system_dark,
                        muted,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_staged_files(
        &self,
        system_dark: bool,
        fg: gpui_kit::Hsla,
        muted: gpui_kit::Hsla,
        primary: gpui_kit::Hsla,
        drop_bg: gpui_kit::Hsla,
        row_hover_bg: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut list = div()
            .id("tray-staged-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .pt(px(6.0))
            .px(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for (idx, path) in self.staged_files.iter().enumerate() {
            let name = truncate_middle_filename(&file_name_of(path), 30);
            let kind_icon = media_icon_for_path(path);
            let path_rm = path.clone();
            list = list.child(
                div()
                    .id(("tray-staged-row", idx))
                    .w_full()
                    .h(px(34.0))
                    .px(px(8.0))
                    .rounded(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .hover(move |s| s.bg(row_hover_bg))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(CompressoIcon::new(kind_icon).size(13.0).color(muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.0))
                            .text_color(fg)
                            .child(name),
                    )
                    .child(
                        div()
                            .id(("tray-staged-rm", idx))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(row_hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, window, cx| {
                                    remove_staged_file(&path_rm);
                                    this.refresh_now(window, cx);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Cross)
                                    .size(11.0)
                                    .color(muted),
                            ),
                    ),
            );
        }

        div()
            .id("tray-staged-card")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .rounded(px(TRAY_CORNER_RADIUS))
            .bg(drop_bg)
            .flex()
            .flex_col()
            .child(
                DashedBorder::new(TRAY_CORNER_RADIUS)
                    .active(self.is_dragging)
                    .dark(system_dark),
            )
            .child(list)
            .when(self.is_dragging, |d| {
                d.child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .text_size(px(11.0))
                        .text_center()
                        .text_color(primary)
                        .child(t_or("dropZone.release", "Release to add the media")),
                )
            })
            .child(
                div()
                    .w_full()
                    .pt(px(6.0))
                    .pb(px(8.0))
                    .flex()
                    .justify_center()
                    .child(self.render_clipboard_switch(
                        "tray-clip-staged-sw",
                        system_dark,
                        muted,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_drop_queue(
        &self,
        system_dark: bool,
        fg: gpui_kit::Hsla,
        muted: gpui_kit::Hsla,
        primary: gpui_kit::Hsla,
        danger: gpui_kit::Hsla,
        drop_bg: gpui_kit::Hsla,
        row_hover_bg: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let badge_bg = if system_dark {
            rgba(255, 255, 255, 0.12)
        } else {
            rgba(0, 0, 0, 0.08)
        };

        let mut list = div()
            .id("tray-queue-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .pt(px(6.0))
            .px(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for (idx, item) in self.queue_items.iter().enumerate() {
            let has_badge = item.cli_job.is_some()
                || item.watch_folder_name.is_some()
                || item.clip_count > 1;
            let name = truncate_middle_filename(
                &file_name_of(&item.path),
                if has_badge { 21 } else { 28 },
            );
            let kind_icon = media_icon_for_path(&item.path);
            let display_msg = queue_item_message(item);
            let unknown_prog = is_progress_unknown(item);
            let reduction = match (item.original_size, item.output_size) {
                (Some(orig), Some(out)) if orig > 0 => {
                    Some((((orig as i64 - out as i64) * 100) as f64 / orig as f64).round() as i64)
                }
                _ => None,
            };

            let mut title_row = div()
                .w_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .text_color(fg)
                        .child(name.clone()),
                );

            let source_badge = |text: String| {
                div()
                    .flex_shrink_0()
                    .max_w(px(90.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .rounded(px(4.0))
                    .px(px(4.0))
                    .bg(badge_bg)
                    .text_size(px(9.0))
                    .text_color(muted)
                    .child(text)
            };
            // Reserve the full second line for sizes and compression progress.
            if item.cli_job.is_some() {
                title_row = title_row.child(source_badge(t_or("queue.commandLine", "CLI").to_string()));
            } else if let Some(folder) = &item.watch_folder_name {
                title_row = title_row.child(source_badge(folder.clone()));
            }

            if item.clip_count > 1 {
                title_row = title_row.child(
                    div()
                        .flex_shrink_0()
                        .rounded(px(4.0))
                        .px(px(4.0))
                        .bg(primary.opacity(0.14))
                        .text_size(px(9.0))
                        .text_color(primary)
                        .child(t_fmt(
                            "clips.count",
                            "{{count}} clips",
                            &[("count", &item.clip_count.to_string())],
                        )),
                );
            }

            let subtitle: AnyElement = if item.status == DropQueueItemStatus::Compressing {
                div()
                    .w_full()
                    .mt(px(3.0))
                    .child(
                        Progress::new(("tray-q-prog", idx))
                            .size(ProgressSize::Sm)
                            .dark(system_dark)
                            .value(item.progress as f32)
                            .indeterminate(unknown_prog),
                    )
                    .into_any_element()
            } else if item.status == DropQueueItemStatus::Waiting {
                div()
                    .text_size(px(10.0))
                    .text_color(muted)
                    .child(t_or("queue.status.waiting", "Waiting..."))
                    .into_any_element()
            } else if item.status == DropQueueItemStatus::Cancelled {
                div()
                    .text_size(px(10.0))
                    .text_color(muted)
                    .child(t_or("queue.status.cancelled", "Cancelled"))
                    .into_any_element()
            } else if item.status == DropQueueItemStatus::Failed {
                div()
                    .w_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(10.0))
                    .text_color(danger)
                    .child(
                        display_msg
                            .clone()
                            .unwrap_or_else(|| t_or("queue.compressFailed", "Failed").to_string()),
                    )
                    .into_any_element()
            } else if let (Some(orig), Some(out)) = (item.original_size, item.output_size) {
                let size_change = t_fmt(
                    "common.sizeChange",
                    "{{from}} → {{to}}",
                    &[("from", &format_bytes(orig)), ("to", &format_bytes(out))],
                );
                let mut sub = div()
                    .w_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(10.0))
                    .text_color(muted)
                    .child(size_change);
                if let Some(red) = reduction.filter(|&r| r > 0) {
                    sub = sub
                        .child(",")
                        .child(
                            div()
                                .text_color(primary)
                                .child(t_fmt(
                                    "queue.status.smaller",
                                    "{{value}}% smaller",
                                    &[("value", &red.to_string())],
                                )),
                        );
                }
                if let Some(ref msg) = display_msg {
                    sub = sub.child(format!("· {msg}"));
                }
                sub.into_any_element()
            } else {
                div()
                    .text_size(px(10.0))
                    .text_color(muted)
                    .child(
                        display_msg
                            .clone()
                            .unwrap_or_else(|| t_or("queue.status.done", "Done").to_string()),
                    )
                    .into_any_element()
            };

            let mut actions = div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0));

            if item.status == DropQueueItemStatus::Compressing {
                actions = actions.child(
                    div()
                        .w(px(28.0))
                        .text_right()
                        .text_size(px(10.0))
                        .text_color(if unknown_prog {
                            rgba(0, 0, 0, 0.0)
                        } else {
                            muted
                        })
                        .child(format!("{}%", item.progress.round() as i32)),
                );
            }

            if item.status == DropQueueItemStatus::Done {
                if let Some(saved_path) = item.saved_path.clone() {
                    actions = actions.child(
                        Tooltip::new(
                            ("tray-q-reveal-tip", idx),
                            t_or("common.showInFileManager", "Show in Finder"),
                            div()
                                .id(("tray-q-reveal", idx))
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(row_hover_bg))
                                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                    let _ = reveal_in_file_manager(Path::new(&saved_path));
                                })
                                .child(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(13.0)
                                        .color(muted),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Top),
                    );
                }
            }

            let can_retry = matches!(
                item.status,
                DropQueueItemStatus::Failed | DropQueueItemStatus::Cancelled
            ) || (item.status == DropQueueItemStatus::Done && !has_replaced_original(item));
            if can_retry {
                let id_retry = item.id.clone();
                let tip = if item.status == DropQueueItemStatus::Done {
                    t_or("queue.compressAgain", "Compress again")
                } else {
                    t_or("queue.tryAgain", "Try again")
                };
                actions = actions.child(
                    Tooltip::new(
                        ("tray-q-retry-tip", idx),
                        tip,
                        div()
                            .id(("tray-q-retry", idx))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(row_hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, window, cx| {
                                    drop_queue::retry_drop_queue_item(
                                        AppHandle::default(),
                                        id_retry.clone(),
                                    );
                                    this.refresh_now(window, cx);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Redo)
                                    .size(12.0)
                                    .color(muted),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            if item.status == DropQueueItemStatus::Failed && item.needs_save_location {
                actions = actions.child(
                    Tooltip::new(
                        ("tray-q-saveloc-tip", idx),
                        t_or("queue.chooseSaveLocation", "Choose save location"),
                        div()
                            .id(("tray-q-saveloc", idx))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(row_hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, window, cx| {
                                    open_main_and_flush_staged(
                                        &this.main_window_slot,
                                        &this.main_app_slot,
                                        cx,
                                    );
                                    if let Ok(g) = this.main_app_slot.lock() {
                                        if let Some(app_ent) = g.clone() {
                                            app_ent.update(cx, |app, cx| {
                                                app.settings_state.update(cx, |s, cx| {
                                                    s.is_open = true;
                                                    s.page = crate::ui::settings_dialog::SettingsPageId::Output;
                                                    cx.notify();
                                                });
                                                cx.notify();
                                            });
                                        }
                                    }
                                    this.close_self(window);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Setting)
                                    .size(12.0)
                                    .color(muted),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            if item.status == DropQueueItemStatus::Failed && item.is_access_denied {
                actions = actions.child(
                    Tooltip::new(
                        ("tray-q-access-tip", idx),
                        t_or("media.openSettings", "Open Files & Folders settings"),
                        div()
                            .id(("tray-q-access", idx))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(row_hover_bg))
                            .on_mouse_down(MouseButton::Left, |_ev, _w, _cx| {
                                let _ = crate::core::paths::open_files_access_settings();
                            })
                            .child(
                                CompressoIcon::new(CompressoIconName::Setting)
                                    .size(12.0)
                                    .color(muted),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            if item.status != DropQueueItemStatus::Compressing {
                let id_rm = item.id.clone();
                actions = actions.child(
                    div()
                        .id(("tray-q-rm", idx))
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(row_hover_bg))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                drop_queue::remove_drop_queue_item(
                                    AppHandle::default(),
                                    id_rm.clone(),
                                );
                                this.refresh_now(window, cx);
                            }),
                        )
                        .child(
                            CompressoIcon::new(CompressoIconName::Cross)
                                .size(12.0)
                                .color(muted),
                        ),
                );
            }

            list = list.child(
                div()
                    .id(("tray-q-row", idx))
                    .w_full()
                    .h(px(46.0))
                    .px(px(8.0))
                    .rounded(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .hover(move |s| s.bg(row_hover_bg))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(CompressoIcon::new(kind_icon).size(14.0).color(muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(title_row)
                            .child(subtitle),
                    )
                    .child(actions),
            );
        }

        div()
            .id("tray-queue-card")
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .rounded(px(TRAY_CORNER_RADIUS))
            .bg(drop_bg)
            .flex()
            .flex_col()
            .child(
                DashedBorder::new(TRAY_CORNER_RADIUS)
                    .active(self.is_dragging)
                    .dark(system_dark),
            )
            .child(list)
            .when(self.is_dragging, |d| {
                d.child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .text_size(px(11.0))
                        .text_center()
                        .text_color(primary)
                        .child(t_or("dropZone.release", "Release to add the media")),
                )
            })
            .child(
                div()
                    .w_full()
                    .pt(px(4.0))
                    .pb(px(8.0))
                    .flex()
                    .justify_center()
                    .child(self.render_clipboard_switch(
                        "tray-clip-queue-sw",
                        system_dark,
                        muted,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// Compact status pill + controls placed in the center of the top header bar
    /// (reusing the empty space between Pin and Open App / Quit).
    fn render_header_center(
        &self,
        showing_queue: bool,
        showing_staged: bool,
        system_dark: bool,
        fg: gpui_kit::Hsla,
        muted: gpui_kit::Hsla,
        primary: gpui_kit::Hsla,
        danger: gpui_kit::Hsla,
        success: gpui_kit::Hsla,
        btn_hover_bg: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pill_bg = if system_dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(0, 0, 0, 0.06)
        };

        if showing_staged {
            let n = self.staged_files.len();
            let can_start = self.can_auto_compress;
            return Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .h(px(20.0))
                            .px(px(8.0))
                            .rounded_full()
                            .bg(pill_bg)
                            .flex()
                            .items_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(format!("{n} ready")),
                    )
                    .child(
                        Tooltip::new(
                            "tray-hdr-start-tip",
                            if can_start {
                                t_or("dropZone.startCompression", "Start compression")
                            } else {
                                crate::i18n::t("dropZone.needsSaveLocation")
                            },
                            div()
                                .id("tray-hdr-start-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(can_start, |d| {
                                    d.cursor_pointer()
                                        .hover(move |s| s.bg(btn_hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, window, cx| {
                                                let staged = take_staged_files();
                                                if !staged.is_empty() {
                                                    drop_queue::add_to_queue(
                                                        &AppHandle::default(),
                                                        staged,
                                                        is_supported_drop_path,
                                                    );
                                                }
                                                this.refresh_now(window, cx);
                                            }),
                                        )
                                })
                                .when(!can_start, |d| d.opacity(0.40))
                                .child(
                                    CompressoIcon::new(CompressoIconName::Play)
                                        .size(12.0)
                                        .color(if can_start { primary } else { muted }),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                    .child(
                        Tooltip::new(
                            "tray-hdr-discard-tip",
                            t_or("dropZone.discardAll", "Discard all"),
                            div()
                                .id("tray-hdr-discard-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, window, cx| {
                                        clear_staged_files();
                                        this.refresh_now(window, cx);
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(CompressoIconName::Cross)
                                        .size(12.0)
                                        .color(muted),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                    .into_any_element(),
            );
        }

        if !showing_queue {
            return None;
        }

        let total = self.queue_items.len();
        let pending_count = self
            .queue_items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
                )
            })
            .count();
        let is_active = pending_count > 0;
        let is_compressing = self
            .queue_items
            .iter()
            .any(|i| i.status == DropQueueItemStatus::Compressing);
        let paused_now = self.is_paused;

        if is_active {
            let position = total.saturating_sub(pending_count) + 1;
            let short_label = if paused_now {
                if is_compressing {
                    t_fmt("queue.summary.pausing", "{{position}}/{{total}}", &[("position", &position.to_string()), ("total", &total.to_string())])
                } else {
                    t_fmt("queue.summary.paused", "{{count}}", &[("count", &pending_count.to_string())])
                }
            } else if is_compressing {
                format!("{position}/{total}")
            } else {
                t_fmt("queue.summary.waiting", "{{count}}", &[("count", &pending_count.to_string())])
            };

            return Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .h(px(20.0))
                            .px(px(8.0))
                            .rounded_full()
                            .bg(pill_bg)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .w(px(5.0))
                                    .h(px(5.0))
                                    .rounded_full()
                                    .bg(if paused_now { muted } else { primary }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(short_label),
                            ),
                    )
                    .child(
                        Tooltip::new(
                            "tray-hdr-pause-tip",
                            if paused_now {
                                t_or("queue.resume", "Resume")
                            } else {
                                t_or("queue.pauseAfterCurrent", "Pause after current")
                            },
                            div()
                                .id("tray-hdr-pause-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, window, cx| {
                                        drop_queue::set_drop_queue_paused(
                                            AppHandle::default(),
                                            !paused_now,
                                        );
                                        this.refresh_now(window, cx);
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(if paused_now {
                                        CompressoIconName::Play
                                    } else {
                                        CompressoIconName::Pause
                                    })
                                    .size(12.0)
                                    .color(fg),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                    .child(
                        Tooltip::new(
                            "tray-hdr-stop-tip",
                            t_or("queue.stopAndCancel", "Stop and cancel"),
                            div()
                                .id("tray-hdr-stop-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, window, cx| {
                                        drop_queue::cancel_drop_queue(AppHandle::default());
                                        this.refresh_now(window, cx);
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(CompressoIconName::Stop)
                                        .size(12.0)
                                        .color(danger),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                    .into_any_element(),
            );
        }

        // Finished queue: compact status pill (✓ N / N failed / N stopped) + Clear button.
        let failed_count = self
            .queue_items
            .iter()
            .filter(|i| i.status == DropQueueItemStatus::Failed)
            .count();
        let cancelled_count = self
            .queue_items
            .iter()
            .filter(|i| i.status == DropQueueItemStatus::Cancelled)
            .count();

        let status_pill: AnyElement = if failed_count > 0 {
            div()
                .h(px(20.0))
                .px(px(8.0))
                .rounded_full()
                .bg(danger.opacity(0.16))
                .flex()
                .items_center()
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(danger)
                .child(format!("{failed_count} failed"))
                .into_any_element()
        } else if cancelled_count > 0 {
            div()
                .h(px(20.0))
                .px(px(8.0))
                .rounded_full()
                .bg(pill_bg)
                .flex()
                .items_center()
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child(format!("{cancelled_count} stopped"))
                .into_any_element()
        } else {
            div()
                .h(px(20.0))
                .px(px(8.0))
                .rounded_full()
                .bg(success.opacity(0.16))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    CompressoIcon::new(CompressoIconName::Tick)
                        .size(11.0)
                        .color(success),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(success)
                        .child(format!("{total}")),
                )
                .into_any_element()
        };

        let has_unprocessed = failed_count > 0 || cancelled_count > 0;
        Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(3.0))
                .child(status_pill)
                .when(has_unprocessed, |d| {
                    d.child(
                        Tooltip::new(
                            "tray-hdr-retry-all-tip",
                            t_or("queue.retryUnprocessed", "Retry unprocessed"),
                            div()
                                .id("tray-hdr-retry-all-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, window, cx| {
                                        retry_unprocessed_items(&this.queue_items);
                                        this.refresh_now(window, cx);
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(CompressoIconName::Redo)
                                        .size(12.0)
                                        .color(primary),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                })
                .child(
                    Tooltip::new(
                        "tray-hdr-clear-tip",
                        t_or("queue.clearFinished", "Clear finished"),
                        div()
                            .id("tray-hdr-clear-btn")
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(btn_hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, window, cx| {
                                    drop_queue::clear_finished_drop_queue(AppHandle::default());
                                    this.refresh_now(window, cx);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Cross)
                                    .size(12.0)
                                    .color(muted),
                            ),
                    )
                    .dark(system_dark)
                    .placement(TooltipPlacement::Bottom),
                )
                .into_any_element(),
        )
    }
}

impl Render for TrayPopoverView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let system_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let tokens = ThemeTokens::new(system_dark, UiAccent::current(cx));
        let pinned = self.is_pinned.lock().map(|g| *g).unwrap_or(false);
        let fg = tokens.foreground();
        let muted = if system_dark {
            rgba(255, 255, 255, 0.72)
        } else {
            rgba(0, 0, 0, 0.56)
        };
        let primary = tokens.primary();
        let danger = tokens.danger();
        let success = tokens.success();
        // Keep text legible over the native blur, independent of main-window preferences.
        let alpha = if cfg!(target_os = "linux") {
            // Linux compositors do not consistently blur the background.
            1.0
        } else if cfg!(windows) {
            0.45
        } else {
            0.22
        };
        let root_tint = if system_dark {
            rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, alpha)
        } else {
            rgba(255, 255, 255, alpha)
        };
        let btn_hover_bg = if system_dark {
            rgba(255, 255, 255, 0.12)
        } else {
            rgba(0, 0, 0, 0.08)
        };
        let pin_active_bg = if system_dark {
            primary.opacity(0.20)
        } else {
            primary.opacity(0.14)
        };
        let drop_bg = if self.is_dragging {
            primary.opacity(0.16)
        } else if system_dark {
            rgba(255, 255, 255, 0.04)
        } else {
            rgba(0, 0, 0, 0.03)
        };

        let is_auto_compressing = self.auto_compress && self.can_auto_compress;
        let showing_queue = (is_auto_compressing && !self.queue_items.is_empty())
            || (self.staged_files.is_empty() && !self.queue_items.is_empty());
        let showing_staged = !showing_queue && !self.staged_files.is_empty();
        let header_center = self.render_header_center(
            showing_queue,
            showing_staged,
            system_dark,
            fg,
            muted,
            primary,
            danger,
            success,
            btn_hover_bg,
            cx,
        );

        // Only the empty space on either side of the status controls is draggable.
        #[cfg(target_os = "linux")]
        let manual_only = self.manual_only;
        #[cfg(not(target_os = "linux"))]
        let manual_only = false;
        let drag_area = || {
            let area = div().flex_1().h_full().cursor_grab();
            #[cfg(not(windows))]
            let area = area.on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            });
            #[cfg(windows)]
            let area = area.window_control_area(gpui_kit::WindowControlArea::Drag);
            area
        };

        let header = div()
            .w_full()
            .h(px(24.0))
            .px(px(2.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .when(!manual_only, |d| d.child(
                Tooltip::new(
                    "tray-pin-tip",
                    if pinned {
                        t_or("dropZone.unpin", "Unpin")
                    } else {
                        t_or("dropZone.pin", "Pin")
                    },
                    div()
                        .id("tray-pin-btn")
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(pinned, |d| d.bg(pin_active_bg))
                        .hover(move |s| s.bg(if pinned { pin_active_bg } else { btn_hover_bg }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if let Ok(mut g) = this.is_pinned.lock() {
                                    *g = !pinned;
                                }
                                #[cfg(target_os = "macos")]
                                crate::macos::bridge::ffi::setDropZonePinned(!pinned);
                                #[cfg(windows)]
                                if pinned {
                                    windows::return_to_tray(
                                        _w,
                                        this.current_height,
                                        this.is_pinned.clone(),
                                        cx,
                                    );
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            CompressoIcon::new(if pinned {
                                CompressoIconName::PinFilled
                            } else {
                                CompressoIconName::Pin
                            })
                            .size(16.0)
                            .color(if pinned { primary } else { muted }),
                        ),
                )
                .dark(system_dark)
                .placement(TooltipPlacement::Bottom),
            ))
            .when(pinned, |d| {
                d.child(
                    Tooltip::new(
                        "tray-close-tip",
                        t_or("common.close", "Close"),
                        div()
                            .id("tray-close-btn")
                            .size(px(24.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(btn_hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, _| this.close_self(window)),
                            )
                            .child(CompressoIcon::new(CompressoIconName::Cross).size(13.0).color(muted)),
                    )
                    .dark(system_dark)
                    .placement(TooltipPlacement::Bottom),
                )
            });
        let header = header.when(pinned, |d| d.child(drag_area()));
        let header = header.when_some(header_center, |d, center| d.child(center));
        let header = header.when(pinned, |d| d.child(drag_area()));
        let header = header
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        Tooltip::new(
                            "tray-open-app-tip",
                            if self.main_busy {
                                let progress = format!("{}", self.main_progress.round() as i32);
                                t_fmt(
                                    "dropZone.openAppCompressing",
                                    "Open App, compressing {{progress}}%",
                                    &[("progress", &progress)],
                                )
                            } else {
                                t_or("dropZone.openApp", "Open App").to_string()
                            },
                            div()
                                .id("tray-open-app-btn")
                                .relative()
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .when(self.main_busy, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                CircularProgress::new("tray-main-progress")
                                                    .value(self.main_progress.clamp(0.0, 100.0))
                                                    .size(CircularProgressSize::Xs)
                                                    .stroke_width(2.0)
                                                    .color(ProgressColor::Primary),
                                            ),
                                    )
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, window, cx| {
                                        open_main_and_flush_staged(
                                            &this.main_window_slot,
                                            &this.main_app_slot,
                                            cx,
                                        );
                                        this.close_self(window);
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(CompressoIconName::Compresso)
                                        .size(14.0)
                                        .color(muted),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    )
                    .child(
                        Tooltip::new(
                            "tray-quit-tip",
                            t_or("dropZone.quitApp", "Quit App"),
                            div()
                                .id("tray-quit-btn")
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(btn_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _window, cx| {
                                        cx.spawn(async move |this, cx| {
                                            if let Some(reason) =
                                                crate::sys::quit::quit_reason()
                                            {
                                                let texts = crate::sys::quit::quit_dialog_texts(
                                                    reason, false,
                                                );
                                                if !crate::sys::quit::show_quit_dialog_async(
                                                    &texts,
                                                )
                                                .await
                                                {
                                                    if matches!(
                                                        reason,
                                                        crate::sys::quit::QuitReason::UnsavedOutput
                                                    ) {
                                                        let _ = this.update(cx, |this, cx| {
                                                            open_main_and_flush_staged(
                                                                &this.main_window_slot,
                                                                &this.main_app_slot,
                                                                cx,
                                                            );
                                                        });
                                                    }
                                                    return;
                                                }
                                                crate::sys::quit::mark_quit_confirmed();
                                            }
                                            let _ = this.update(cx, |this, cx| {
                                                cx.quit();
                                            });
                                        })
                                        .detach();
                                    }),
                                )
                                .child(
                                    CompressoIcon::new(CompressoIconName::Power)
                                        .size(16.0)
                                        .color(muted),
                                ),
                        )
                        .dark(system_dark)
                        .placement(TooltipPlacement::Bottom),
                    ),
            );

        // Exact Tauri view precedence:
        // 1. Auto-compressing with queue items -> DropQueue
        // 2. Staged dropped files -> DroppedFiles ("N items ready")
        // 3. Any remaining queue items (e.g. from watched folders / CLI) -> DropQueue
        // 4. Empty -> DropZone
        let body: AnyElement = if is_auto_compressing && !self.queue_items.is_empty() {
            self.render_drop_queue(
                system_dark,
                fg,
                muted,
                primary,
                danger,
                drop_bg,
                btn_hover_bg,
                cx,
            )
        } else if !self.staged_files.is_empty() {
            self.render_staged_files(
                system_dark,
                fg,
                muted,
                primary,
                drop_bg,
                btn_hover_bg,
                cx,
            )
        } else if !self.queue_items.is_empty() {
            self.render_drop_queue(
                system_dark,
                fg,
                muted,
                primary,
                danger,
                drop_bg,
                btn_hover_bg,
                cx,
            )
        } else {
            self.render_empty_drop_zone(
                system_dark,
                fg,
                muted,
                primary,
                drop_bg,
                is_auto_compressing,
                cx,
            )
        };

        div()
            .id("tray-popover-root")
            .track_focus(&self.focus)
            .w_full()
            .h_full()
            .p(px(8.0))
            // Windows clips the native frame. A second, larger radius exposes
            // the frame through the transparent corners.
            .when(!cfg!(windows), |d| d.rounded(px(TRAY_CORNER_RADIUS)))
            .bg(root_tint)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .font_family("Poppins")
            .text_color(fg)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // Cmd+V / Ctrl+V pastes clipboard media into the Drop Zone.
                let is_paste = (ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control)
                    && ev.keystroke.key.eq_ignore_ascii_case("v");
                if is_paste {
                    #[cfg(target_os = "linux")]
                    let paths = super::CompressoApp::clipboard_paths(cx).into_iter()
                        .map(|path| path.to_string_lossy().into_owned()).collect::<Vec<_>>();
                    #[cfg(not(target_os = "linux"))]
                    let paths = crate::sys::clipboard_watch::read_clipboard_media(&AppHandle::default());
                    if !paths.is_empty() {
                        ingest_drop_zone_paths(paths);
                        this.refresh_now(window, cx);
                    }
                } else if ev.keystroke.key == "escape" {
                    this.close_self(window);
                }
            }))
            .on_drag_move(cx.listener(|this, _ev: &DragMoveEvent<ExternalPaths>, _w, cx| {
                if !this.is_dragging {
                    this.is_dragging = true;
                    cx.notify();
                }
            }))
            .on_mouse_exit(cx.listener(|this, _ev: &MouseExitEvent, _w, cx| {
                if this.is_dragging {
                    this.is_dragging = false;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.is_dragging = false;
                let strs: Vec<String> = paths
                    .paths()
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                ingest_drop_zone_paths(strs);
                this.refresh_now(window, cx);
            }))
            .child(header)
            .child(body)
            .with_animation("tray-pop-in", anim(FAST_MS), |el, delta| {
                el.opacity(delta)
            })
    }
}

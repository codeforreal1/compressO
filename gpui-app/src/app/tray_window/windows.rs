//! Keep the notification icon on the GPUI event thread. Native callbacks
//! only enqueue events, so GPUI never re-enters a view during a click.
use super::*;
use std::cell::RefCell;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

thread_local! {
    static ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
}

enum Action {
    Click(f64, f64),
    Open,
    Quit,
}

static VISIBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn active() -> bool {
    VISIBLE.load(std::sync::atomic::Ordering::Acquire)
}

fn update_quit_mode(show: bool, cx: &mut gpui_kit::App) {
    VISIBLE.store(show, std::sync::atomic::Ordering::Release);
    cx.set_quit_mode(if show {
        gpui_kit::QuitMode::Explicit
    } else {
        gpui_kit::QuitMode::LastWindowClosed
    });
}

pub(super) fn set_visible(show: bool, cx: &mut gpui_kit::App) {
    ICON.with(|slot| {
        if let Some(icon) = slot.borrow().as_ref() {
            if let Err(err) = icon.set_visible(show) {
                log::error!("Could not update system tray visibility: {err}");
            } else {
                update_quit_mode(show, cx);
            }
        }
    });
}

fn create(
    visible: bool,
    tx: tokio::sync::mpsc::UnboundedSender<Action>,
) -> Result<(), Box<dyn std::error::Error>> {
    let image = image::load_from_memory(include_bytes!("../../../assets/images/logo.png"))?
        .thumbnail(64, 64)
        .into_rgba8();
    let (w, h) = image.dimensions();
    let icon = Icon::from_rgba(image.into_raw(), w, h)?;
    let open = MenuItem::new(t_or("dropZone.openApp", "Open App"), true, None);
    let quit = MenuItem::new(t_or("dropZone.quitApp", "Quit App"), true, None);
    let menu = Menu::with_items(&[&open, &quit])?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("CompressO")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    if !visible {
        tray.set_visible(false)?;
    }
    let open_id = open.id().clone();
    let quit_id = quit.id().clone();
    let menu_tx = tx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == open_id {
            let _ = menu_tx.send(Action::Open);
        }
        if event.id == quit_id {
            let _ = menu_tx.send(Action::Quit);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            position,
            ..
        } = event
        {
            let _ = tx.send(Action::Click(position.x, position.y));
        }
    }));
    ICON.with(|slot| slot.replace(Some(tray)));
    Ok(())
}

pub(super) fn start(
    visible: bool,
    mw: Arc<Mutex<Option<AnyWindowHandle>>>,
    ma: Arc<Mutex<Option<gpui_kit::Entity<super::super::CompressoApp>>>>,
    cx: &mut gpui_kit::App,
) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    if let Err(err) = create(visible, tx) {
        log::error!("Cannot create system tray icon: {err}");
        if !crate::sys::cli_server::is_background_launch() {
            open_main_and_flush_staged(&mw, &ma, cx);
        }
        return;
    }
    update_quit_mode(visible, cx);
    let state = TrayControllerState::default();
    cx.spawn(async move |cx| {
        while let Some(action) = rx.recv().await {
            crate::sys::cli_server::keep_app_open();
            match action {
                Action::Click(x, y) => {
                    let _ = cx.update(|cx| {
                        let scale = monitor_scale(x, y);
                        handle_tray_activated(
                            &state,
                            mw.clone(),
                            ma.clone(),
                            (x as f32 / scale, y as f32 / scale, 0., 0.),
                            false,
                            cx,
                        );
                    });
                }
                Action::Open => {
                    let _ = cx.update(|cx| {
                        close_popover_if_open(&state, cx);
                        open_main_and_flush_staged(&mw, &ma, cx);
                    });
                }
                Action::Quit => {
                    if let Some(reason) = crate::sys::quit::quit_reason() {
                        let texts = crate::sys::quit::quit_dialog_texts(reason, false);
                        if !crate::sys::quit::show_quit_dialog_async(&texts).await {
                            continue;
                        }
                        crate::sys::quit::mark_quit_confirmed();
                    }
                    let _ = cx.update(|cx| cx.quit());
                }
            }
        }
    })
    .detach();
}

// Tray events use device pixels, while GPUI window bounds use logical pixels.
fn monitor_scale(x: f64, y: f64) -> f32 {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };
    let point = POINT {
        x: x as i32,
        y: y as i32,
    };
    let (mut dx, mut dy) = (96, 96);
    // SAFETY: MonitorFromPoint borrows no data. Both output pointers are
    // valid for the DPI query and the monitor handle is owned by Windows.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if !monitor.is_null()
            && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0
            && dx > 0
        {
            return dx as f32 / 96.0;
        }
    }
    1.0
}

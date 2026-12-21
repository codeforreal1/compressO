//! Dedicated first-run window. Never restore or persist the main window's bounds here.
use super::*;
use crate::core::{host::AppHandle, tool_bundle};
use crate::ui::{CircularProgress, CircularProgressSize, ProgressColor};
use gpui_kit::{AnyWindowHandle, App, Global, WindowKind};
use std::sync::Mutex;

const SIDE: f32 = 360.;

struct PendingOpen {
    paths: Vec<PathBuf>,
    window: Option<AnyWindowHandle>,
}
impl Global for PendingOpen {}

struct Preparation {
    status: tool_bundle::ToolStatus,
    log_error: bool,
}

// All foreground entry points, including tray clicks and forwarded files, share
// the same gate. Background launches still prepare tools without showing UI.
pub(super) fn gate(
    paths: Vec<PathBuf>,
    main: &Arc<Mutex<Option<AnyWindowHandle>>>,
    app: &Arc<Mutex<Option<Entity<CompressoApp>>>>,
    cx: &mut App,
) -> Option<Vec<PathBuf>> {
    if let Some(pending) = cx.try_global::<PendingOpen>() {
        let handle = pending.window;
        cx.global_mut::<PendingOpen>().paths.extend(paths);
        if let Some(handle) = handle {
            let _ = cx.update_window(handle, |_, window, _| window.activate_window());
        }
        return None;
    }
    let status = tool_bundle::get_tool_status(AppHandle::new());
    if status.ready {
        return Some(paths);
    }
    cx.set_global(PendingOpen {
        paths,
        window: None,
    });
    let main = main.clone();
    let app = app.clone();
    let side = px(SIDE * crate::ui_scale::popup_zoom());
    let bounds = Bounds::centered(None, size(side, side), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind: WindowKind::PopUp,
        titlebar: None,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        show: !cfg!(windows),
        focus: !cfg!(windows),
        icon: super::window_icon(),
        ..Default::default()
    };
    let opening = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.global_mut::<PendingOpen>().window = Some(window.window_handle());
        // Only the ready handoff or the error screen's Exit action dismisses setup.
        window.on_window_should_close(cx, |_, _| false);
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        crate::theme::apply_mode(
            cx,
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
        );
        #[cfg(windows)]
        window.defer(cx, |window, cx| {
            float_on_windows(window);
            super::reveal_window(window, cx);
        });
        cx.new(|_| Preparation {
            status,
            log_error: false,
        })
    });
    cx.spawn(async move |cx| {
        let (handle, view) = match opening.await {
            Ok(result) => result,
            Err(err) => {
                log::error!("Could not open preparation window: {err}");
                let _ = cx.update(|cx| {
                    cx.remove_global::<PendingOpen>();
                    cx.quit();
                });
                return;
            }
        };
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let status = tool_bundle::get_tool_status(AppHandle::new());
            if status.ready {
                let _ = cx.update(|cx| {
                    let pending = cx.remove_global::<PendingOpen>();
                    super::open_or_focus_main_window(pending.paths, &main, &app, cx);
                    let _ = cx.update_window(handle, |_, window, _| window.remove_window());
                });
                break;
            }
            view.update(cx, |view, cx| {
                if view.status.phase != status.phase || view.status.progress != status.progress {
                    view.status = status;
                    cx.notify();
                }
            });
        }
    })
    .detach();
    None
}

// Center the popup in the monitor's work area at its actual Windows DPI.
#[cfg(windows)]
fn float_on_windows(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE,
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as _;
    let side = (SIDE * window.scale_factor()).round() as i32;
    // SAFETY: the window owns this live HWND. All output buffers are local.
    unsafe {
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let mut outer = std::mem::zeroed();
        let mut client = std::mem::zeroed();
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
            || GetWindowRect(hwnd, &mut outer) == 0
            || GetClientRect(hwnd, &mut client) == 0
        {
            return;
        }
        let w = side + outer.right - outer.left - client.right;
        let h = side + outer.bottom - outer.top - client.bottom;
        let r = monitor.rcWork;
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            r.left + (r.right - r.left - w) / 2,
            r.top + (r.bottom - r.top - h) / 2,
            w,
            h,
            SWP_NOACTIVATE,
        );
    }
}

impl Render for Preparation {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let error = self.status.phase == "error";
        let progress = self.status.progress.clamp(0., 1.) as f32 * 100.;
        let step = match self.status.phase.as_str() {
            "verifying" => t_or("toolPreparation.verifying", "Verifying compression tools…"),
            "extracting" => t_or(
                "toolPreparation.extracting",
                "Extracting compression tools…",
            ),
            "validating" => t_or(
                "toolPreparation.validating",
                "Validating compression tools…",
            ),
            _ => t_or("toolPreparation.checking", "Checking compression tools…"),
        };
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .font_family("Poppins")
            .text_center()
            .px(px(32.))
            .bg(tokens.canvas())
            .text_color(tokens.foreground())
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .mb(px(24.))
                    .child(
                        CircularProgress::new("tool-prep-ring")
                            .value(progress)
                            .size(CircularProgressSize::Preparation)
                            .stroke_width(5.)
                            .color(if error {
                                ProgressColor::Danger
                            } else {
                                ProgressColor::Primary
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Image::asset("images/logo.png").size(92.)),
                    ),
            );
        if error {
            let retry = cx.entity();
            let logs = cx.entity();
            return content
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(tokens.danger_flat_text())
                        .child(t_or(
                            "toolPreparation.failed",
                            "Could not prepare compression tools. Show logs for details.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            Button::new("tool-prep-retry")
                                .label(t_or("toolPreparation.retry", "Retry"))
                                .size(ButtonSize::Sm)
                                .color(ButtonColor::Primary)
                                .variant(ButtonVariant::Solid)
                                .on_click(move |_, _, cx| {
                                    retry.update(cx, |view, cx| {
                                        view.log_error = false;
                                        view.status = tool_bundle::start_preparation();
                                        cx.notify();
                                    })
                                }),
                        )
                        .child(
                            Button::new("tool-prep-exit")
                                .label(t_or("toolPreparation.exit", "Exit"))
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Flat)
                                .on_click(|_, _, cx| cx.quit()),
                        ),
                )
                .child(
                    Button::new("tool-prep-logs")
                        .label(t_or("toolPreparation.showLogs", "Show logs"))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Light)
                        .on_click(move |_, _, cx| {
                            logs.update(cx, |view, cx| {
                                view.log_error = crate::core::paths::open_logs_folder().is_err();
                                cx.notify();
                            })
                        }),
                )
                .when(self.log_error, |el| {
                    el.child(
                        div()
                            .text_size(px(12.))
                            .text_color(tokens.danger())
                            .child(t_or(
                                "toolPreparation.logOpenFailed",
                                "Could not open the log file.",
                            )),
                    )
                });
        }
        content
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(32.))
                    .child(format!("{progress:.0}%")),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(if tokens.dark {
                        rgb(161, 161, 170)
                    } else {
                        rgb(82, 82, 91)
                    })
                    .child(step),
            )
            .child(
                div()
                    .mt(px(24.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(rgb(113, 113, 122))
                    .child(t_or("toolPreparation.onlyOnce", "This only happens once.")),
            )
    }
}

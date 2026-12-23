//! Direct-activation StatusNotifierItem. Registration happens off the UI thread.
//! A desktop without a host can still open the same window from Settings.
use super::placement::Edge;
use super::*;
use futures_util::StreamExt;
use gpui_kit::{
    layer_shell::{Anchor, LayerShellOptions},
    QuitMode,
};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{mpsc, watch};

enum Action {
    Active(bool),
    Toggle(i32, i32),
    ContextMenu(i32, i32),
    Quit,
    MainWindowPress,
    Dismissed(std::time::Instant),
    Open,
}

type Sender = mpsc::UnboundedSender<Action>;
static ACTIONS: OnceLock<Sender> = OnceLock::new();
static VISIBLE: OnceLock<watch::Sender<bool>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

// Wayland layer surfaces can remain unfocused until the first click inside.
// A click in our own main window is observable even if no blur event arrives.
pub(crate) fn main_window_pressed() {
    if let Some(tx) = ACTIONS.get() {
        let _ = tx.send(Action::MainWindowPress);
    }
}

pub(super) fn dismissed_on_blur() {
    if let Some(tx) = ACTIONS.get() {
        let _ = tx.send(Action::Dismissed(std::time::Instant::now()));
    }
}

pub fn toggle() {
    if let Some(tx) = ACTIONS.get() {
        let _ = tx.send(Action::Toggle(0, 0));
    }
}

pub(super) fn set_visible(show: bool) {
    if let Some(tx) = VISIBLE.get() {
        tx.send_if_modified(|v| std::mem::replace(v, show) != show);
    }
}

struct Icon(Sender);

// Deliberately omit the optional Menu property. Some hosts (including
// COSMIC) open any advertised menu even when ItemIsMenu is false.
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Icon {
    #[zbus(property)]
    fn id(&self) -> &str {
        "compresso"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "CompressO"
    }

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        static ICON: std::sync::LazyLock<(i32, i32, Vec<u8>)> = std::sync::LazyLock::new(|| {
            let image = image::load_from_memory(include_bytes!("../../../assets/images/logo.png"))
                .expect("embedded logo")
                .thumbnail(64, 64)
                .into_rgba8();
            let (width, height) = image.dimensions();
            let mut data = image.into_raw();
            for pixel in data.chunks_exact_mut(4) {
                pixel.rotate_right(1); // Network-order ARGB.
            }
            (width as i32, height as i32, data)
        });
        vec![ICON.clone()]
    }

    fn activate(&self, x: i32, y: i32) {
        let _ = self.0.send(Action::Toggle(x, y));
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.0.send(Action::Open);
    }

    fn context_menu(&self, x: i32, y: i32) {
        let _ = self.0.send(Action::ContextMenu(x, y));
    }
}

async fn register(tx: &Sender) -> zbus::Result<()> {
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let connection = zbus::connection::Builder::session()?
        .name(name.as_str())?
        .serve_at("/StatusNotifierItem", Icon(tx.clone()))?
        .build()
        .await?;
    let watcher = zbus::Proxy::new(
        &connection,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    )
    .await?;
    let mut changes = watcher.receive_owner_changed().await?;
    if watcher
        .get_property::<bool>("IsStatusNotifierHostRegistered")
        .await?
    {
        watcher
            .call::<_, _, ()>("RegisterStatusNotifierItem", &(name.as_str(),))
            .await?;
        let _ = tx.send(Action::Active(true));
        // Re-register after a panel restart, never keep the app hidden
        // on the strength of an old registration.
        changes.next().await;
    }
    Ok(())
}

async fn serve(mut visible: watch::Receiver<bool>, tx: Sender) {
    while visible.wait_for(|show| *show).await.is_ok() {
        tokio::select! {
            _ = visible.changed() => {},
            result = register(&tx) => {
                if let Err(err) = result {
                    log::debug!("System tray unavailable: {err}");
                }
            }
        }
        let _ = tx.send(Action::Active(false));
        if *visible.borrow() {
            tokio::select! {
                _ = visible.changed() => {},
                _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            }
        }
    }
}

pub(super) fn start(
    show: bool,
    mw: Arc<Mutex<Option<AnyWindowHandle>>>,
    ma: Arc<Mutex<Option<gpui_kit::Entity<super::super::CompressoApp>>>>,
    cx: &mut gpui_kit::App,
) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (visible, changes) = watch::channel(show && !crate::sys::cli_server::is_launched_for_cli());
    let _ = VISIBLE.set(visible);
    let _ = ACTIONS.set(tx.clone());
    crate::core::host::spawn(serve(changes, tx));
    let state = TrayControllerState::default();
    let menu = TrayControllerState::default();
    let closed = state.clone();
    let main = mw.clone();
    cx.on_window_closed(move |cx, id| {
        // The main window's close observer clears its slot first. A pinned
        // Settings popup alone must not keep a trayless session running.
        if !active() && main.lock().is_ok_and(|slot| slot.is_none()) {
            close_popover_if_open(&closed, cx);
            return;
        }
        if let Ok(mut win) = closed.popover_window.lock() {
            if win.is_some_and(|h| h.window_id() == id) {
                *win = None;
                if let Ok(mut pinned) = closed.is_pinned.lock() {
                    *pinned = false;
                }
            }
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        let mut last_blur = None;
        while let Some(action) = rx.recv().await {
            match action {
                Action::Active(registered) => {
                    let _ = cx.update(|cx| {
                        if registered == ACTIVE.swap(registered, Ordering::AcqRel) {
                            return;
                        }
                        if !registered {
                            close_popover_if_open(&menu, cx);
                            // A panel restart must not strand a background app.
                            if mw.lock().is_ok_and(|slot| slot.is_none()) {
                                super::super::open_or_focus_main_window(vec![], &mw, &ma, cx);
                            }
                            close_popover_if_open(&state, cx);
                        }
                        cx.set_quit_mode(if registered {
                            QuitMode::Explicit
                        } else {
                            QuitMode::LastWindowClosed
                        });
                    });
                }
                Action::Dismissed(at) => last_blur = Some(at),
                Action::Toggle(x, y) => {
                    // The panel can take focus on mouse-down before sending
                    // Activate over D-Bus for the same click.
                    if last_blur
                        .take()
                        .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
                    {
                        continue;
                    }
                    let _ = cx.update(|cx| {
                        close_popover_if_open(&menu, cx);
                        handle_tray_activated(
                            &state,
                            mw.clone(),
                            ma.clone(),
                            (x as f32, y as f32, 0., 0.),
                            false,
                            cx,
                        );
                    });
                }
                Action::MainWindowPress | Action::ContextMenu(_, _) => {
                    let _ = cx.update(|cx| {
                        close_popover_if_open(&menu, cx);
                        if !state.is_pinned.lock().is_ok_and(|p| *p) {
                            close_popover_if_open(&state, cx);
                        }
                        if let Action::ContextMenu(x, y) = action {
                            open_menu(&menu, x, y, cx);
                        }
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
                Action::Open => {
                    let _ = cx.update(|cx| {
                        close_popover_if_open(&state, cx);
                        close_popover_if_open(&menu, cx);
                        open_main_and_flush_staged(&mw, &ma, cx);
                    });
                }
            }
        }
    })
    .detach();
}

struct TrayMenu(gpui_kit::FocusHandle);

fn open_menu(menu: &TrayControllerState, x: i32, y: i32, cx: &mut gpui_kit::App) {
    let options = tray_options((x as f32, y as f32, 0., 0.), 200., 80., cx);
    let slot = menu.popover_window.clone();
    open_popup(
        options,
        move |window, cx| {
            if let Ok(mut handle) = slot.lock() {
                *handle = Some(window.window_handle());
            }
            cx.new(|cx| {
                cx.observe_window_activation(window, |_, window, _| {
                    if !window.is_window_active() {
                        window.remove_window();
                    }
                })
                .detach();
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                TrayMenu(focus)
            })
        },
        cx,
    );
}

impl Render for TrayMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::components::{render_dropdown_menu_card, DropdownItem};
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let tokens = ThemeTokens::new(dark, UiAccent::current(cx));
        render_dropdown_menu_card(
            &"tray-actions".into(),
            vec![
                DropdownItem::new("open", t_or("dropZone.openApp", "Open App").to_string()),
                DropdownItem::new("quit", t_or("dropZone.quitApp", "Quit App").to_string()),
            ],
            None,
            &tokens,
            Some(std::rc::Rc::new(|key, window, _| {
                window.remove_window();
                if let Some(tx) = ACTIONS.get() {
                    let _ = tx.send(if key == "open" {
                        Action::Open
                    } else {
                        Action::Quit
                    });
                }
            })),
        )
        .track_focus(&self.0)
        .on_key_down(|event, window, _| {
            if event.keystroke.key == "escape" {
                window.remove_window();
            }
        })
    }
}

type Rect = Bounds<gpui_kit::Pixels>;

// COSMIC sends Activate(0, 0) and Wayland doesn't expose the global pointer.
// Use the panel containing the status area, not the dock. Read on demand so
// moving the panel while CompressO runs also moves the next popup.
fn panel_hint() -> Option<(Edge, f32)> {
    if !std::env::var("XDG_CURRENT_DESKTOP")
        .ok()?
        .split(':')
        .any(|d| d.eq_ignore_ascii_case("cosmic"))
    {
        return None;
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".config")))?;
    for entry in std::fs::read_dir(base.join("cosmic")).ok()?.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("com.system76.CosmicPanel.")
        {
            continue;
        }
        let read =
            |name| std::fs::read_to_string(entry.path().join("v1").join(name)).unwrap_or_default();
        let edge = match read("anchor").trim() {
            "Top" => Edge::Top,
            "Bottom" => Edge::Bottom,
            "Right" => Edge::Right,
            "Left" => Edge::Left,
            _ => continue,
        };
        if let Some(offset) = status_offset(&read("plugins_wings"), &read("plugins_center")) {
            return Some((edge, offset));
        }
    }
    None
}

// Signed distance from the start/end of the panel, or zero for the center.
// Applets vary in width, so this is only an estimate.
fn status_offset(wings: &str, center: &str) -> Option<f32> {
    const STATUS: &str = "com.system76.CosmicAppletStatusArea";
    if center.contains(STATUS) {
        return Some(0.);
    }
    let (before, after) = wings.split_once(STATUS)?;
    let count = |s: &str| s.matches("com.system76.").count() as f32;
    Some(if before.contains(']') {
        -(count(after) + 0.5) * 36.
    } else {
        (count(before) + 0.5) * 36.
    })
}

pub(super) fn position(
    screen: Rect,
    area: Rect,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> (Option<Edge>, f32, f32) {
    let (x, y) =
        if (x, y) != (0., 0.) && (x, y) != (-1., -1.) && screen.contains(&point(px(x), px(y))) {
            (x, y)
        } else {
            let (l, t, r, b) = (
                f32::from(area.left()),
                f32::from(area.top()),
                f32::from(area.right()),
                f32::from(area.bottom()),
            );
            let Some((edge, offset)) = panel_hint() else {
                return (
                    None,
                    l + ((r - l - w) / 2.).max(0.),
                    t + ((b - t - h) / 2.).max(0.),
                );
            };
            let along = |a: f32, b: f32| {
                if offset == 0. {
                    (a + b) / 2.
                } else {
                    (if offset > 0. { a + offset } else { b + offset })
                        .clamp(a + 1., b.max(a + 2.) - 1.)
                }
            };
            match edge {
                Edge::Left => (l, along(t, b)),
                Edge::Right => (r, along(t, b)),
                Edge::Top => (along(l, r), t),
                Edge::Bottom => (along(l, r), b),
            }
        };
    let (edge, x, y) = placement::place(screen, area, x, y, w, h, 8.);
    (Some(edge), x, y)
}

pub(super) fn configure(options: &mut WindowOptions, area: Rect, edge: Option<Edge>) {
    let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
        return;
    };
    // Layer-shell already reserves panel space. Only offset along the panel,
    // and anchor to the nearer corner so resizing stays inside the monitor.
    let mut layer = LayerShellOptions {
        namespace: "compresso-drop-zone".into(),
        ..Default::default()
    };
    if let Some(edge) = edge {
        let left = bounds.left() - area.left();
        let right = area.right() - bounds.right();
        let top = bounds.top() - area.top();
        let bottom = area.bottom() - bounds.bottom();
        let (horizontal, dx) = if left < right {
            (Anchor::LEFT, left)
        } else {
            (Anchor::RIGHT, right)
        };
        let (vertical, dy) = if top < bottom {
            (Anchor::TOP, top)
        } else {
            (Anchor::BOTTOM, bottom)
        };
        let (anchor, dx, dy) = match edge {
            Edge::Left => (Anchor::LEFT | vertical, px(8.), dy),
            Edge::Right => (Anchor::RIGHT | vertical, px(8.), dy),
            Edge::Top => (Anchor::TOP | horizontal, dx, px(8.)),
            Edge::Bottom => (Anchor::BOTTOM | horizontal, dx, px(8.)),
        };
        layer.anchor = anchor;
        layer.margin = Some((
            dy.max(px(0.)),
            dx.max(px(0.)),
            dy.max(px(0.)),
            dx.max(px(0.)),
        ));
    } else {
        options.display_id = None;
    }
    options.kind = WindowKind::LayerShell(layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_area_can_be_in_either_wing_or_center() {
        let status = "com.system76.CosmicAppletStatusArea";
        assert_eq!(
            status_offset(&format!("Some(([{status}], []))"), ""),
            Some(18.)
        );
        assert_eq!(
            status_offset(&format!("Some(([], [{status}, com.system76.Other]))"), ""),
            Some(-54.)
        );
        assert_eq!(status_offset("", status), Some(0.));
        assert_eq!(status_offset("", ""), None);
    }
}

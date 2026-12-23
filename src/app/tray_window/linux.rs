//! Direct-activation StatusNotifierItem. Registration happens off the UI thread.
//! A desktop without a host can still open the same window from Settings.
use super::placement::Edge;
use super::*;
use futures_util::StreamExt;
use gpui_kit::{
    layer_shell::{Anchor, LayerShellOptions},
    QuitMode,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{mpsc, watch};
use zbus::zvariant::{ObjectPath, Value};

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

// An unpinned X11 popup may not receive a blur event on every desktop.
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

// GNOME AppIndicator requires a DBusMenu to show an icon. Other hosts
// can prefer any advertised menu over direct activation, even for ItemIsMenu=false.
fn needs_menu(desktop: &str) -> bool {
    desktop
        .split(':')
        .any(|part| part.eq_ignore_ascii_case("gnome"))
}

const MENU_PATH: &str = "/Menu";
struct Icon(Sender, bool);

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Icon {
    #[zbus(property)]
    fn menu(&self) -> zbus::fdo::Result<ObjectPath<'static>> {
        if !self.1 {
            return Err(zbus::fdo::Error::UnknownProperty("Menu".into()));
        }
        Ok(ObjectPath::from_static_str_unchecked(MENU_PATH))
    }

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

// Flat com.canonical.dbusmenu layout. GNOME fetches the layout first,
// then requests the labels separately via GetGroupProperties.
struct IndicatorMenu(Sender);

type Properties = HashMap<String, Value<'static>>;
type Layout = (i32, Properties, Vec<Value<'static>>);
const ITEMS: [i32; 3] = [1, 2, 3];

fn properties(id: i32, names: &[String]) -> Option<Properties> {
    let (key, value) = match id {
        0 => ("children-display", "submenu"),
        1 => ("label", t_or("settings.pages.dropZone", "Drop Zone")),
        2 => ("label", t_or("dropZone.openApp", "Open App")),
        3 => ("label", t_or("dropZone.quitApp", "Quit App")),
        _ => return None,
    };
    let mut props = Properties::new();
    if names.is_empty() || names.iter().any(|name| name == key) {
        props.insert(key.into(), Value::from(value));
    }
    Some(props)
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl IndicatorMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent: i32,
        depth: i32,
        names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let props = properties(parent, &names)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(parent.to_string()))?;
        let mut children = Vec::new();
        if parent == 0 && depth != 0 {
            for (id, props) in self.get_group_properties(ITEMS.to_vec(), names) {
                children.push(Value::from((id, props, Vec::<Value>::new())));
            }
        }
        Ok((1, (parent, props, children)))
    }

    fn get_group_properties(&self, ids: Vec<i32>, names: Vec<String>) -> Vec<(i32, Properties)> {
        let ids = if ids.is_empty() {
            vec![0, 1, 2, 3]
        } else {
            ids
        };
        ids.into_iter()
            .filter_map(|id| properties(id, &names).map(|p| (id, p)))
            .collect()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn event(&self, id: i32, event: &str, _data: Value<'_>, _timestamp: u32) {
        if event != "clicked" {
            return;
        }
        let _ = self.0.send(match id {
            1 => Action::Toggle(0, 0),
            2 => Action::Open,
            3 => Action::Quit,
            _ => return,
        });
    }
}

async fn register(tx: &Sender) -> zbus::Result<()> {
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let with_menu = needs_menu(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default());
    let mut builder = zbus::connection::Builder::session()?
        .name(name.as_str())?
        .serve_at("/StatusNotifierItem", Icon(tx.clone(), with_menu))?;
    if with_menu {
        builder = builder.serve_at(MENU_PATH, IndicatorMenu(tx.clone()))?;
    }
    let connection = builder.build().await?;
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

pub(super) fn position(
    screen: Rect,
    area: Rect,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> (Option<Edge>, f32, f32) {
    // Some hosts use a sentinel instead of global activation coordinates.
    if matches!((x, y), (0., 0.) | (-1., -1.)) || !screen.contains(&point(px(x), px(y))) {
        return (
            None,
            f32::from(area.left()) + ((f32::from(area.size.width) - w) / 2.).max(0.),
            f32::from(area.top()) + ((f32::from(area.size.height) - h) / 2.).max(0.),
        );
    }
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
        // Keep centered and dragged positions in the same output coordinates.
        layer.exclusive_zone = Some(px(-1.));
        options.display_id = None;
    }
    options.kind = WindowKind::LayerShell(layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_gnome_advertises_the_menu() {
        let (tx, _) = mpsc::unbounded_channel();
        for desktop in ["GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME"] {
            assert_eq!(
                Icon(tx.clone(), needs_menu(desktop))
                    .menu()
                    .unwrap()
                    .as_str(),
                MENU_PATH
            );
        }
        for desktop in ["COSMIC", "KDE", "Hyprland", ""] {
            assert!(Icon(tx.clone(), needs_menu(desktop)).menu().is_err());
        }
    }

    #[test]
    fn indicator_layout_and_actions() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let menu = IndicatorMenu(tx);
        let (_, (_, _, children)) = menu.get_layout(0, -1, vec!["type".into()]).unwrap();
        assert_eq!(children.len(), 3);
        let props = menu.get_group_properties(ITEMS.to_vec(), vec![]);
        assert_eq!(props.len(), 3);
        assert!(props.iter().all(|(_, p)| p.contains_key("label")));
        menu.event(1, "opened", Value::from(0), 0);
        menu.event(42, "clicked", Value::from(0), 0);
        assert!(rx.try_recv().is_err());
        for id in ITEMS {
            menu.event(id, "clicked", Value::from(0), 0);
        }
        assert!(matches!(rx.try_recv(), Ok(Action::Toggle(0, 0))));
        assert!(matches!(rx.try_recv(), Ok(Action::Open)));
        assert!(matches!(rx.try_recv(), Ok(Action::Quit)));
    }

    #[test]
    fn missing_activation_centers_in_work_area() {
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(800.)));
        let area = Bounds::new(point(px(0.), px(40.)), size(px(1200.), px(760.)));
        for (x, y) in [(0., 0.), (-1., -1.), (1800., 40.)] {
            assert_eq!(position(screen, area, x, y, 300., 360.), (None, 450., 240.));
        }
        assert_eq!(
            position(screen, area, 600., 15., 300., 360.).0,
            Some(Edge::Top)
        );
    }
}

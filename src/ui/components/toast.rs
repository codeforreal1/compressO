//! CompressO Toast pills & live `Toaster` overlay (`src/components/Toast/index.tsx` + Sonner `richColors`).
//!
//! Matches CompressO's bottom-center rounded pill toasts (`rounded-[3rem] px-4 py-2`, 2500ms duration).
//!
//! Usage:
//! 1. Call `toast::init(cx)` once at app startup (and observe `toast::store(cx)` in your root view).
//! 2. Mount `Toaster::new()` in your root view (renders at `deferred` priority 70, above modals & popovers).
//! 3. Fire toasts from anywhere with `toast::success(cx, "Saved!")`, `toast::error(cx, ...)`, etc.

use std::time::Duration;

use gpui_kit::{
    anchored, deferred, div, point, px, AnimationExt, App, AppContext, BoxShadow, ElementId,
    Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::motion::anim;
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_800, ZINC_900};

pub const DEFAULT_TOAST_DURATION_MS: u64 = 2500;
const TOAST_ENTER_MS: u64 = 380;
const TOAST_EXIT_MS: u64 = 360;
const MAX_VISIBLE_TOASTS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastVariant {
    #[default]
    Default,
    Success,
    Error,
    Warning,
    Info,
}

#[derive(Clone)]
struct ToastAction {
    label: SharedString,
    run: std::rc::Rc<dyn Fn(&mut App)>,
}

#[derive(Clone)]
pub struct ToastEntry {
    pub id: u64,
    pub message: SharedString,
    pub variant: ToastVariant,
    pub exiting: bool,
    action: Option<ToastAction>,
}

#[derive(Default)]
pub struct ToastQueue {
    next_id: u64,
    entries: Vec<ToastEntry>,
}

impl ToastQueue {
    pub fn entries(&self) -> &[ToastEntry] {
        &self.entries
    }

    pub fn begin_exit(&mut self, id: u64) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id && !e.exiting) {
            entry.exiting = true;
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }
}

struct GlobalToaster(Entity<ToastQueue>);
impl Global for GlobalToaster {}

/// Initialize the global `ToastQueue` once at app startup.
pub fn init(cx: &mut App) -> Entity<ToastQueue> {
    if let Some(existing) = cx.try_global::<GlobalToaster>() {
        return existing.0.clone();
    }
    let entity = cx.new(|_| ToastQueue::default());
    cx.set_global(GlobalToaster(entity.clone()));
    entity
}

/// Access the global `ToastQueue` entity (if initialized).
pub fn store(cx: &App) -> Option<Entity<ToastQueue>> {
    cx.try_global::<GlobalToaster>().map(|g| g.0.clone())
}

/// Push a toast into the live bottom-center `Toaster` with automatic dismissal.
pub fn push(cx: &mut App, variant: ToastVariant, message: impl Into<SharedString>) {
    push_with_duration(
        cx,
        variant,
        message,
        Duration::from_millis(DEFAULT_TOAST_DURATION_MS),
    );
}

fn schedule_dismiss(cx: &mut App, entity: Entity<ToastQueue>, id: u64) {
    let started = entity.update(cx, |q, cx| {
        if q.begin_exit(id) {
            cx.notify();
            true
        } else {
            false
        }
    });
    if !started {
        return;
    }
    let weak = entity.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(TOAST_EXIT_MS))
            .await;
        let _ = cx.update(|cx| {
            if let Some(strong) = weak.upgrade() {
                strong.update(cx, |q, cx| {
                    if q.remove(id) {
                        cx.notify();
                    }
                });
            }
        });
    })
    .detach();
}

/// Push a toast with a custom auto-dismiss duration.
pub fn push_with_duration(
    cx: &mut App,
    variant: ToastVariant,
    message: impl Into<SharedString>,
    duration: Duration,
) {
    enqueue(cx, variant, message, duration, None);
}

pub fn success_with_action(
    cx: &mut App,
    message: impl Into<SharedString>,
    label: impl Into<SharedString>,
    run: impl Fn(&mut App) + 'static,
) {
    enqueue(
        cx,
        ToastVariant::Success,
        message,
        Duration::from_secs(6),
        Some(ToastAction {
            label: label.into(),
            run: std::rc::Rc::new(run),
        }),
    );
}

fn enqueue(
    cx: &mut App,
    variant: ToastVariant,
    message: impl Into<SharedString>,
    duration: Duration,
    action: Option<ToastAction>,
) {
    let entity = init(cx);
    let msg: SharedString = message.into();
    let id = entity.update(cx, |q, cx| {
        q.next_id = q.next_id.wrapping_add(1);
        let id = q.next_id;
        q.entries.push(ToastEntry {
            id,
            message: msg,
            variant,
            exiting: false,
            action,
        });
        if q.entries.len() > MAX_VISIBLE_TOASTS {
            let excess = q.entries.len() - MAX_VISIBLE_TOASTS;
            q.entries.drain(0..excess);
        }
        cx.notify();
        id
    });

    let weak = entity.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(duration).await;
        let _ = cx.update(|cx| {
            if let Some(strong) = weak.upgrade() {
                schedule_dismiss(cx, strong, id);
            }
        });
    })
    .detach();
}

#[allow(dead_code)]
pub fn default(cx: &mut App, message: impl Into<SharedString>) {
    push(cx, ToastVariant::Default, message);
}

#[allow(dead_code)]
pub fn success(cx: &mut App, message: impl Into<SharedString>) {
    push(cx, ToastVariant::Success, message);
}

#[allow(dead_code)]
pub fn error(cx: &mut App, message: impl Into<SharedString>) {
    push(cx, ToastVariant::Error, message);
}

#[allow(dead_code)]
pub fn warning(cx: &mut App, message: impl Into<SharedString>) {
    push(cx, ToastVariant::Warning, message);
}

#[allow(dead_code)]
pub fn info(cx: &mut App, message: impl Into<SharedString>) {
    push(cx, ToastVariant::Info, message);
}

/// Live bottom-center toast stack overlay (priority 70: above modals, popovers, and tooltips).
#[derive(IntoElement, Default)]
pub struct Toaster {
    blur: Option<bool>,
}

impl Toaster {
    pub fn new() -> Self {
        Self::default()
    }

    /// Override the overlay finish for every toast in this stack.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }
}

impl RenderOnce for Toaster {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(entity) = store(cx) else {
            return div().into_any_element();
        };
        let entries: Vec<ToastEntry> = entity.read(cx).entries().to_vec();
        let count = entries.len();
        if count == 0 {
            return div().into_any_element();
        }

        const SLOT_H: f32 = 46.0;
        const CONTAINER_H: f32 = 240.0;

        let vp = window.viewport_size();
        let mut stack = div()
            .w(vp.width)
            .h(px(CONTAINER_H))
            .flex()
            .flex_col()
            .justify_end()
            .items_center();

        for entry in entries {
            let toast_id = entry.id;
            let exiting = entry.exiting;
            let ent = entity.clone();
            let anim_id = ElementId::Name(
                format!(
                    "compresso-toast-{}-{toast_id}",
                    if exiting { "exit" } else { "enter" }
                )
                .into(),
            );
            let click_id = ElementId::Name(format!("compresso-toast-{toast_id}").into());
            let duration_ms = if exiting {
                TOAST_EXIT_MS
            } else {
                TOAST_ENTER_MS
            };

            let mut toast = Toast::new(entry.message).variant(entry.variant);
            if let Some(action) = entry.action {
                let queue = ent.clone();
                toast.action = Some(
                    div()
                        .id(("toast-action", toast_id))
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .underline()
                        .child(action.label)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if exiting {
                                return;
                            }
                            schedule_dismiss(cx, queue.clone(), toast_id);
                            (action.run)(cx);
                        })
                        .into_any_element(),
                );
            }
            let item = div()
                .id(click_id)
                .flex()
                .flex_col()
                .items_center()
                .overflow_hidden()
                .cursor_pointer()
                .on_click(move |_ev, _w, cx| {
                    schedule_dismiss(cx, ent.clone(), toast_id);
                })
                .child(match self.blur {
                    Some(enabled) => toast.blur(enabled),
                    None => toast,
                })
                .with_animation(anim_id, anim(duration_ms), move |el, delta| {
                    if exiting {
                        el.h(px(SLOT_H * (1.0 - delta)))
                            .pt(px(28.0 * delta))
                            .opacity((1.0 - delta).max(0.0))
                    } else {
                        el.h(px(SLOT_H * delta))
                            .pt(px(18.0 * (1.0 - delta)))
                            .opacity(delta)
                    }
                });

            stack = stack.child(item);
        }

        let top_y = (f32::from(vp.height) - CONTAINER_H - 20.0).max(16.0);

        deferred(
            anchored()
                .position(point(px(0.0), px(top_y)))
                .child(stack),
        )
        .with_priority(70)
        .into_any_element()
    }
}

#[derive(IntoElement)]
pub struct Toast {
    blur: Option<bool>,
    action: Option<gpui_kit::AnyElement>,
    message: SharedString,
    variant: ToastVariant,
}

impl Toast {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            blur: None,
            action: None,
            message: message.into(),
            variant: ToastVariant::Default,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn variant(mut self, variant: ToastVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn success(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Success)
    }

    pub fn error(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Error)
    }

    pub fn warning(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Warning)
    }

    pub fn info(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Info)
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (bg, border, text_color, icon) = match (self.variant, tokens.dark) {
            (ToastVariant::Default, false) => (
                rgb(WHITE1.0, WHITE1.1, WHITE1.2),
                rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2),
                tokens.foreground(),
                None,
            ),
            (ToastVariant::Default, true) => (
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2),
                rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2),
                tokens.foreground(),
                None,
            ),
            (ToastVariant::Success, false) => (
                rgb(0xec, 0xfd, 0xf3),
                rgb(0xbb, 0xf7, 0xd0),
                rgb(0x15, 0x80, 0x3d),
                Some(CompressoIconName::Tick),
            ),
            (ToastVariant::Success, true) => (
                rgb(0x05, 0x2e, 0x16),
                rgb(0x14, 0x53, 0x2d),
                rgb(0x86, 0xef, 0xac),
                Some(CompressoIconName::Tick),
            ),
            (ToastVariant::Error, false) => (
                rgb(0xfe, 0xf2, 0xf2),
                rgb(0xfe, 0xca, 0xca),
                rgb(0xb9, 0x1c, 0x1c),
                Some(CompressoIconName::Error),
            ),
            (ToastVariant::Error, true) => (
                rgb(0x45, 0x0a, 0x0a),
                rgb(0x7f, 0x1d, 0x1d),
                rgb(0xfc, 0xa5, 0xa5),
                Some(CompressoIconName::Error),
            ),
            (ToastVariant::Warning, false) => (
                rgb(0xff, 0xfb, 0xeb),
                rgb(0xfd, 0xe6, 0x8a),
                rgb(0xb4, 0x53, 0x09),
                Some(CompressoIconName::Warning),
            ),
            (ToastVariant::Warning, true) => (
                rgb(0x45, 0x1a, 0x03),
                rgb(0x78, 0x35, 0x0f),
                rgb(0xfc, 0xd3, 0x4d),
                Some(CompressoIconName::Warning),
            ),
            (ToastVariant::Info, false) => (
                rgb(0xef, 0xf6, 0xff),
                rgb(0xbf, 0xdb, 0xfe),
                rgb(0x1d, 0x4e, 0xd8),
                Some(CompressoIconName::Info),
            ),
            (ToastVariant::Info, true) => (
                rgb(0x17, 0x25, 0x54),
                rgb(0x1e, 0x3a, 0x8a),
                rgb(0x93, 0xc5, 0xfd),
                Some(CompressoIconName::Info),
            ),
        };

        let shadow = if tokens.dark {
            vec![BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.35)).blur_radius(px(8.0))]
        } else {
            vec![BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.06)).blur_radius(px(4.0))]
        };

        let radius = super::BackdropBlur::overlay_radius(cx, self.blur);
        let mut pill = super::BackdropBlur::background(div(), bg, radius, f32::MAX)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .px(px(16.0))
            .py(px(8.0))
            .border_1()
            .border_color(border)
            .shadow(shadow)
            .font_family("Poppins")
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_color);

        if let Some(icon_name) = icon {
            pill = pill.child(CompressoIcon::new(icon_name).size(14.0).color(text_color));
        }

        pill.child(self.message).children(self.action)
    }
}

//! CompressO Modal (`src/components/Modal/index.tsx` + `modal.animation.ts`).
//!
//! Full-window theme-aware dimmed backdrop + centered modal surface
//! (`rounded-[16px]`, `bg-zinc-100 dark:bg-zinc-900`) with smooth subtle scale +
//! fade open and close animations (`ZoomIn`, `TopToBottom`, `BottomToTop`) and
//! backdrop-click dismiss.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    anchored, deferred, div, point, px, AnimationExt, AnyElement, AppContext, BoxShadow, ElementId,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, RenderOnce,
    Styled, Window,
};

use super::BackdropBlur;
use crate::ui::motion::anim;

use crate::ui::tokens::{rgb, rgba, ThemeTokens, ZINC_100, ZINC_900};

const OPEN_MS: u64 = 180;
const CLOSE_MS: u64 = 140;

#[derive(Debug, Clone)]
struct ModalAnimState {
    was_open: bool,
    gen: usize,
    closing_since: Option<Instant>,
}

impl Default for ModalAnimState {
    fn default() -> Self {
        Self {
            was_open: false,
            gen: 0,
            closing_since: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ModalMotion {
    #[default]
    ZoomIn,
    TopToBottom,
    BottomToTop,
}

#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    open: bool,
    max_width: f32,
    motion: ModalMotion,
    blur: Option<bool>,
    raw_surface: bool,
    priority: usize,
    children: Vec<AnyElement>,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
}

impl Modal {
    /// Returns `true` while the modal is open OR still playing its close
    /// animation. Callers can gate expensive modal body construction with this
    /// helper and still get smooth close transitions without idle CPU cost.
    pub fn should_mount(
        id: impl Into<ElementId>,
        open: bool,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> bool {
        let id = id.into();
        let state_id = ElementId::NamedChild(Arc::new(id), "modal-anim-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| ModalAnimState::default());
        let current = state.read(cx).clone();
        if open {
            if !current.was_open || current.closing_since.is_some() {
                super::overlay::dismiss(window, cx);
                state.update(cx, |s, _| {
                    s.was_open = true;
                    s.closing_since = None;
                    s.gen = s.gen.wrapping_add(1);
                });
            }
            true
        } else if current.was_open {
            super::overlay::dismiss(window, cx);
            state.update(cx, |s, _| {
                s.was_open = false;
                s.closing_since = Some(Instant::now());
                s.gen = s.gen.wrapping_add(1);
            });
            // Trigger one refresh right after CLOSE_MS so the modal unmounts cleanly.
            let win_handle = window.window_handle();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(CLOSE_MS + 24))
                    .await;
                let _ = cx.update_window(win_handle, |_root, window, _cx| {
                    window.refresh();
                });
            })
            .detach();
            true
        } else if let Some(since) = current.closing_since {
            if since.elapsed() < Duration::from_millis(CLOSE_MS) {
                true
            } else {
                state.update(cx, |s, _| {
                    s.closing_since = None;
                });
                false
            }
        } else {
            false
        }
    }

    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            max_width: 440.0,
            motion: ModalMotion::ZoomIn,
            blur: None,
            raw_surface: false,
            priority: 10,
            children: Vec::new(),
            on_close: None,
        }
    }

    /// Override the host's default overlay finish. Linux always uses a solid fill.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }

    pub fn max_width(mut self, px_w: f32) -> Self {
        self.max_width = px_w;
        self
    }

    #[allow(dead_code)]
    pub fn motion(mut self, motion: ModalMotion) -> Self {
        self.motion = motion;
        self
    }

    /// Omit the default modal card background/border/shadow so callers can
    /// render a self-styled card like `AlertDialogCard` inside the animated
    /// modal backdrop and scale container.
    pub fn raw_surface(mut self, raw: bool) -> Self {
        self.raw_surface = raw;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn on_close(
        mut self,
        f: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        if !Self::should_mount(self.id.clone(), self.open, window, cx) {
            return div().into_any_element();
        }

        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "modal-anim-state".into());
        let anim_state = window.use_keyed_state(state_id, cx, |_w, _cx| ModalAnimState::default());
        let st = anim_state.read(cx).clone();
        let gen = st.gen;
        let is_closing = !self.open;

        let tokens = ThemeTokens::from_cx(cx);
        let bg = if tokens.dark {
            rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
        } else {
            rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2)
        };
        let border = if tokens.dark {
            rgba(255, 255, 255, 0.10)
        } else {
            rgba(0, 0, 0, 0.06)
        };
        let shadow = if tokens.dark {
            vec![BoxShadow::new(px(0.0), px(14.0), rgba(0, 0, 0, 0.60)).blur_radius(px(36.0))]
        } else {
            vec![BoxShadow::new(px(0.0), px(12.0), rgba(0, 0, 0, 0.18)).blur_radius(px(30.0))]
        };

        let slide_from: f32 = match self.motion {
            ModalMotion::ZoomIn => 6.0,
            ModalMotion::TopToBottom => -16.0,
            ModalMotion::BottomToTop => 14.0,
        };
        let base_w = self.max_width;
        let dur_ms = if is_closing { CLOSE_MS } else { OPEN_MS };
        let phase = if is_closing { "close" } else { "open" };

        let card_anim_id = ElementId::NamedChild(
            Arc::new(self.id.clone()),
            format!("modal-card-{phase}-{gen}").into(),
        );
        let radius = BackdropBlur::overlay_radius(cx, self.blur);
        let mut surface = div().relative();
        if !self.raw_surface {
            surface = BackdropBlur::dialog_background(surface, bg, radius, tokens.dark);
        }
        let mut surface = surface
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "modal-surface".into(),
            ))
            .w(px(base_w))
            .max_w_full()
            .flex()
            .flex_col()
            .font_family("Poppins")
            .text_color(tokens.foreground());

        if !self.raw_surface {
            surface = surface
                .rounded(px(16.0))
                .border_1()
                .border_color(border)
                .shadow(shadow)
                .overflow_hidden();
        }
        if !is_closing {
            surface = surface
                .occlude()
                // Absorb clicks inside the dialog so backdrop click doesn't close it
                .on_mouse_down(MouseButton::Left, |_ev: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                });
        }

        let card = surface
            .children(self.children)
            .with_animation(card_anim_id, anim(dur_ms), move |el, delta| {
                let t = if is_closing { 1.0 - delta } else { delta };
                el.opacity(t).mt(px(slide_from * (1.0 - t)))
            });

        let vp = window.viewport_size();
        let on_close = self.on_close.clone();
        let backdrop_anim_id = ElementId::NamedChild(
            Arc::new(self.id.clone()),
            format!("modal-backdrop-{phase}-{gen}").into(),
        );
        let mut backdrop = div()
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "modal-backdrop".into(),
            ))
            .w(vp.width)
            .h(vp.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0, 0, 0, if tokens.dark { 0.45 } else { 0.30 }));
        if !is_closing {
            backdrop = backdrop
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_ev: &MouseDownEvent, w, cx| {
                    if let Some(ref cb) = on_close {
                        cb(w, cx);
                    }
                });
        }
        let backdrop = backdrop
            .child(card)
            .with_animation(backdrop_anim_id, anim(dur_ms), move |el, delta| {
                let t = if is_closing { 1.0 - delta } else { delta };
                el.opacity(t)
            });

        deferred(
            anchored()
                .position(point(px(0.0), px(0.0)))
                .child(backdrop),
        )
        .with_priority(self.priority)
        .into_any_element()
    }
}

#[derive(IntoElement)]
pub struct ModalHeader {
    children: Vec<AnyElement>,
}

impl ModalHeader {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for ModalHeader {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        div()
            .w_full()
            .px(px(20.0))
            .pt(px(18.0))
            .pb(px(8.0))
            .flex()
            .flex_col()
            .children(self.children)
    }
}

#[derive(IntoElement)]
pub struct ModalBody {
    children: Vec<AnyElement>,
}

impl ModalBody {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for ModalBody {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        div()
            .w_full()
            .px(px(20.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(self.children)
    }
}

#[derive(IntoElement)]
pub struct ModalFooter {
    children: Vec<AnyElement>,
}

impl ModalFooter {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for ModalFooter {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        div()
            .w_full()
            .px(px(20.0))
            .py(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .children(self.children)
    }
}

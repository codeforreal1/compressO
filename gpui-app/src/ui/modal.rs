//! CompressO Modal (`src/components/Modal/index.tsx` + `modal.animation.ts`).
//!
//! Full-window dimmed backdrop (`rgba(0,0,0,0.45)`) + centered modal surface
//! (`rounded-[16px]`, `bg-zinc-100 dark:bg-zinc-900`) with smooth `200ms` `ease_out_quint`
//! entrance animation (`ZoomIn`, `TopToBottom`, `BottomToTop`) and backdrop-click dismiss.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    anchored, deferred, div, point, px, AnimationExt, AnyElement, BoxShadow, ElementId,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, RenderOnce,
    Styled, Window,
};

use super::motion::{anim, NORMAL_MS, SMOOTH_MS};

use super::tokens::{rgb, rgba, ThemeTokens, ZINC_100, ZINC_900};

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
    children: Vec<AnyElement>,
    on_close: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
}

impl Modal {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            max_width: 440.0,
            motion: ModalMotion::ZoomIn,
            children: Vec::new(),
            on_close: None,
        }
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
        if !self.open {
            return div().into_any_element();
        }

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

        let gen_id = ElementId::NamedChild(Arc::new(self.id.clone()), "modal-gen".into());
        let open_gen = window.use_keyed_state(gen_id, cx, |_w, _cx| 0usize);
        let gen = *open_gen.read(cx);

        let slide_from: f32 = match self.motion {
            ModalMotion::ZoomIn => 10.0,
            ModalMotion::TopToBottom => -20.0,
            ModalMotion::BottomToTop => 20.0,
        };

        let card_anim_id =
            ElementId::NamedChild(Arc::new(self.id.clone()), format!("modal-card-{gen}").into());
        let card = div()
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "modal-surface".into(),
            ))
            .occlude()
            .w(px(self.max_width))
            .max_w_full()
            .rounded(px(16.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow(shadow)
            .overflow_hidden()
            .flex()
            .flex_col()
            .font_family("Poppins")
            .text_color(tokens.foreground())
            // Absorb clicks inside the dialog so backdrop click doesn't close it
            .on_mouse_down(MouseButton::Left, |_ev: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
            })
            .children(self.children)
            .with_animation(
                card_anim_id,
                anim(SMOOTH_MS),
                move |el, delta| el.opacity(delta).mt(px(slide_from * (1.0 - delta))),
            );

        let vp = window.viewport_size();
        let on_close = self.on_close.clone();
        let backdrop_anim_id = ElementId::NamedChild(
            Arc::new(self.id.clone()),
            format!("modal-backdrop-{gen}").into(),
        );
        let backdrop = div()
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "modal-backdrop".into(),
            ))
            .occlude()
            .w(vp.width)
            .h(vp.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0, 0, 0, 0.45))
            .on_mouse_down(MouseButton::Left, move |_ev: &MouseDownEvent, w, cx| {
                if let Some(ref cb) = on_close {
                    cb(w, cx);
                }
            })
            .child(card)
            .with_animation(
                backdrop_anim_id,
                anim(NORMAL_MS),
                |el, delta| el.opacity(delta),
            );

        deferred(
            anchored()
                .position(point(px(0.0), px(0.0)))
                .child(backdrop),
        )
        .with_priority(10)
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

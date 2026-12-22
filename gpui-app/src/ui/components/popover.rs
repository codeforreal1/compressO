//! CompressO Popover (`src/components/Popover/index.tsx`).
//!
//! Trigger + floating `glassBorder` popover surface aligned flush with the trigger's
//! outer border, `170ms` `ease_out_quint` fade+slide entrance, and outside-click dismiss.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, Bounds, BoxShadow,
    DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, RenderOnce, Styled, Window,
};

use crate::ui::motion::{anim, NORMAL_MS};

use crate::ui::glass::glass_border;
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_900};

#[derive(Clone)]
struct PopoverState {
    open: super::overlay::PopupState,
    gen: usize,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    panel_bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(IntoElement)]
pub struct Popover {
    blur: Option<bool>,
    id: ElementId,
    trigger: AnyElement,
    content: AnyElement,
    width: f32,
    above: bool,
    #[cfg(feature = "gallery")]
    initially_open: bool,
}

impl Popover {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl IntoElement,
        content: impl IntoElement,
    ) -> Self {
        Self {
            blur: None,
            id: id.into(),
            trigger: trigger.into_any_element(),
            content: content.into_any_element(),
            width: 240.0,
            above: false,
            #[cfg(feature = "gallery")]
            initially_open: false,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    #[cfg(feature = "gallery")]
    pub fn initially_open(mut self, open: bool) -> Self {
        self.initially_open = open;
        self
    }

    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    pub fn width(mut self, px_w: f32) -> Self {
        self.width = px_w;
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "pop-state".into());
        let state = window.use_keyed_state(state_id, cx, |_window, _cx| {
            let open = super::overlay::PopupState::default();
            #[cfg(feature = "gallery")]
            if self.initially_open {
                open.open(_window, _cx, false);
            }
            PopoverState {
                open,
                gen: 0,
                trigger_bounds: Rc::new(Cell::new(Bounds::default())),
                panel_bounds: Rc::new(Cell::new(Bounds::default())),
            }
        });

        let (is_open, gen, tb_cell, pb_cell) = {
            let st = state.read(cx);
            (
                st.open.is_open(),
                st.gen,
                st.trigger_bounds.clone(),
                st.panel_bounds.clone(),
            )
        };

        let st_toggle = state.clone();
        let tb_for_canvas = tb_cell.clone();
        let st_outside = state.clone();
        let tb_outside = tb_cell.clone();
        let pb_outside = pb_cell.clone();

        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .on_mouse_down(MouseButton::Left, move |_ev, window, cx| {
                st_toggle.update(cx, |s, cx| {
                    s.open.toggle(window, cx);
                    if s.open.is_open() {
                        s.gen = s.gen.wrapping_add(1);
                    }
                    cx.notify();
                });
            })
            .child(self.trigger)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        tb_for_canvas.set(bounds);
                    },
                    move |_b, (), window, _cx| {
                        if !is_open {
                            return;
                        }
                        let st = st_outside.clone();
                        let tb = tb_outside.clone();
                        let pb = pb_outside.clone();
                        window.on_mouse_event(move |ev: &MouseDownEvent, phase, _w, cx| {
                            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                return;
                            }
                            if !tb.get().contains(&ev.position)
                                && !pb.get().contains(&ev.position)
                                && st.read(cx).open.is_open()
                            {
                                st.update(cx, |s, cx| {
                                    s.open.close();
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );

        if is_open {
            let tb = tb_cell.get();
            // Center under narrow triggers (like ColorPicker swatch) or align left under buttons.
            // `anchored().snap_to_window_with_margin(...)` inside `.beyond_window()` lets it
            // float beyond the window border while staying inside the screen's visible bounds.
            let ideal_x = if f32::from(tb.size.width) < self.width * 0.5 {
                f32::from(tb.origin.x) + f32::from(tb.size.width) * 0.5 - self.width * 0.5
            } else {
                f32::from(tb.origin.x)
            };
            let (anchor, y) = if self.above {
                (gpui_kit::Anchor::BottomLeft, tb.top() - px(6.0))
            } else {
                (gpui_kit::Anchor::TopLeft, tb.bottom() + px(6.0))
            };
            let pos = point(px(ideal_x), y);
            let bg = if tokens.dark {
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
            } else {
                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
            };
            let shadow = if tokens.dark {
                vec![BoxShadow::new(px(0.0), px(8.0), rgba(0, 0, 0, 0.50)).blur_radius(px(24.0))]
            } else {
                vec![BoxShadow::new(px(0.0), px(8.0), rgba(0, 0, 0, 0.14)).blur_radius(px(20.0))]
            };

            let pb_for_canvas = pb_cell.clone();
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("pop-open-{gen}").into());
            let radius = super::BackdropBlur::overlay_radius(cx, self.blur);
            let panel = super::BackdropBlur::background(div(), bg, radius, 11.)
                .occlude()
                .relative()
                .w(px(self.width))
                .p(px(12.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(glass_border(tokens.dark))
                .shadow(shadow)
                .font_family("Poppins")
                .text_color(tokens.foreground())
                .child(self.content)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            pb_for_canvas.set(bounds);
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .with_animation(
                    anim_id,
                    anim(NORMAL_MS),
                    |el, delta| el.opacity(delta).mt(px(-8.0 * (1.0 - delta))),
                );

            root = root.child(super::overlay(
                state.read(cx).open.clone(),
                pos, anchor, radius, 50, panel,
            ));
        }

        root
    }
}

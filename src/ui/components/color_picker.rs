//! CompressO ColorPicker (`src/components/ColorPicker/index.tsx` + `react-colorful` `RgbColorPicker`).
//!
//! 1:1 native GPUI port of CompressO's color picker popover:
//! - 32×32px `rounded-[12px]` swatch trigger (`border-2 border-zinc-200 dark:border-zinc-700`)
//! - 200×176px 2D Saturation/Value gradient square + draggable circular white-ring thumb
//! - 200×24px 6-stop Rainbow Hue bar + draggable circular white-ring thumb
//! - Window-wide pointer drag capture on both SV square and Hue bar
//! - Centered `rgb(r, g, b)` readout + full-width Danger `Reset` button when modified

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, linear_color_stop, linear_gradient, px, Bounds, BoxShadow, DispatchPhase,
    ElementId, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, Styled, Window,
};

use super::button::{Button, ButtonColor, ButtonSize, ButtonVariant};
use super::popover::Popover;
use crate::ui::tokens::{rgb, rgba, ThemeTokens, DEFAULT_PRIMARY_RGB, WHITE1, ZINC_200, ZINC_700};
use crate::i18n::t_or;

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let h = if delta < 1e-5 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() < 1e-5 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    let s = if max < 1e-5 { 0.0 } else { delta / max };
    (h.clamp(0.0, 360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    Sv,
    Hue,
}

#[derive(Clone)]
struct PickerState {
    h: f32,
    s: f32,
    v: f32,
    last_rgb: (u8, u8, u8),
    dragging: DragTarget,
    sv_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(IntoElement)]
pub struct ColorPicker {
    blur: Option<bool>,
    id: ElementId,
    color: (u8, u8, u8),
    default_color: (u8, u8, u8),
    on_change: Option<Rc<dyn Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App)>>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, color: (u8, u8, u8)) -> Self {
        Self {
            blur: None,
            id: id.into(),
            color,
            default_color: DEFAULT_PRIMARY_RGB,
            on_change: None,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    #[allow(dead_code)]
    pub fn default_color(mut self, color: (u8, u8, u8)) -> Self {
        self.default_color = color;
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (r, g, b) = self.color;
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "cp-hsv".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| {
            let (h, s, v) = rgb_to_hsv(r, g, b);
            PickerState {
                h,
                s,
                v,
                last_rgb: (r, g, b),
                dragging: DragTarget::None,
                sv_bounds: Rc::new(Cell::new(Bounds::default())),
                hue_bounds: Rc::new(Cell::new(Bounds::default())),
            }
        });

        let (hue, sat, val, dragging, sv_bounds_cell, hue_bounds_cell) =
            state.update(cx, |st, _cx| {
                if st.last_rgb != (r, g, b) {
                    let (nh, ns, nv) = rgb_to_hsv(r, g, b);
                    // Preserve hue when externally set to grayscale
                    if ns > 1e-4 && nv > 1e-4 {
                        st.h = nh;
                    }
                    st.s = ns;
                    st.v = nv;
                    st.last_rgb = (r, g, b);
                }
                (
                    st.h,
                    st.s,
                    st.v,
                    st.dragging,
                    st.sv_bounds.clone(),
                    st.hue_bounds.clone(),
                )
            });

        let border = if tokens.dark {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let white = rgb(WHITE1.0, WHITE1.1, WHITE1.2);
        let (hr, hg, hb) = hsv_to_rgb(hue, 1.0, 1.0);
        let pure_hue = rgb(hr, hg, hb);
        let current_color = rgb(r, g, b);

        let swatch = div()
            .w(px(32.0))
            .h(px(32.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(border)
            .bg(current_color)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08)).blur_radius(px(3.0)),
            ])
            .cursor_default();

        let sv_w = 200.0_f32;
        let sv_h = 176.0_f32;
        let hue_h = 24.0_f32;
        let thumb_d = 24.0_f32;

        // 2D Saturation / Value square
        let st_sv_down = state.clone();
        let sv_b_down = sv_bounds_cell.clone();
        let cb_sv_down = self.on_change.clone();

        let sv_b_canvas = sv_bounds_cell.clone();
        let st_sv_drag = state.clone();
        let sv_b_drag = sv_bounds_cell.clone();
        let cb_sv_drag = self.on_change.clone();

        let sv_thumb_x = (sat * sv_w - thumb_d * 0.5).clamp(-thumb_d * 0.5, sv_w - thumb_d * 0.5);
        let sv_thumb_y =
            ((1.0 - val) * sv_h - thumb_d * 0.5).clamp(-thumb_d * 0.5, sv_h - thumb_d * 0.5);

        let sv_square = div()
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "cp-sv".into(),
            ))
            .relative()
            .w(px(sv_w))
            .h(px(sv_h))
            .rounded_t(px(8.0))
            .bg(pure_hue)
            .cursor_default()
            // White-to-transparent horizontal saturation gradient
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(px(8.0))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgba(255, 255, 255, 1.0), 0.0),
                        linear_color_stop(rgba(255, 255, 255, 0.0), 1.0),
                    )),
            )
            // Transparent-to-black vertical value gradient
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(px(8.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0, 0, 0, 0.0), 0.0),
                        linear_color_stop(rgba(0, 0, 0, 1.0), 1.0),
                    )),
            )
            // Bounds capture + window-wide drag tracking for SV square
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        sv_b_canvas.set(bounds);
                    },
                    move |_b, (), window, _cx| {
                        if dragging != DragTarget::Sv {
                            return;
                        }
                        let st_mv = st_sv_drag.clone();
                        let b_mv = sv_b_drag.clone();
                        let cb_mv = cb_sv_drag.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let b = b_mv.get();
                            let bw = f32::from(b.size.width).max(1.0);
                            let bh = f32::from(b.size.height).max(1.0);
                            let ns =
                                ((f32::from(ev.position.x) - f32::from(b.origin.x)) / bw).clamp(0.0, 1.0);
                            let nv = (1.0
                                - (f32::from(ev.position.y) - f32::from(b.origin.y)) / bh)
                                .clamp(0.0, 1.0);
                            let next_rgb = st_mv.update(cx, |s, cx| {
                                s.s = ns;
                                s.v = nv;
                                let rgb_out = hsv_to_rgb(s.h, s.s, s.v);
                                s.last_rgb = rgb_out;
                                cx.notify();
                                rgb_out
                            });
                            if let Some(ref f) = cb_mv {
                                f(next_rgb, w, cx);
                            }
                        });

                        let st_up = st_sv_drag.clone();
                        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _w, cx| {
                            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                return;
                            }
                            st_up.update(cx, |s, cx| {
                                s.dragging = DragTarget::None;
                                cx.notify();
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                let b = sv_b_down.get();
                let bw = f32::from(b.size.width).max(1.0);
                let bh = f32::from(b.size.height).max(1.0);
                let ns = ((f32::from(ev.position.x) - f32::from(b.origin.x)) / bw).clamp(0.0, 1.0);
                let nv =
                    (1.0 - (f32::from(ev.position.y) - f32::from(b.origin.y)) / bh).clamp(0.0, 1.0);
                let next_rgb = st_sv_down.update(cx, |s, cx| {
                    s.dragging = DragTarget::Sv;
                    s.s = ns;
                    s.v = nv;
                    let rgb_out = hsv_to_rgb(s.h, s.s, s.v);
                    s.last_rgb = rgb_out;
                    cx.notify();
                    rgb_out
                });
                if let Some(ref f) = cb_sv_down {
                    f(next_rgb, w, cx);
                }
            })
            // Circular white-ring draggable thumb
            .child(
                div()
                    .absolute()
                    .left(px(sv_thumb_x))
                    .top(px(sv_thumb_y))
                    .w(px(thumb_d))
                    .h(px(thumb_d))
                    .rounded_full()
                    .border_2()
                    .border_color(white)
                    .bg(current_color)
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.30)).blur_radius(px(5.0)),
                    ]),
            );

        // 6-stop Rainbow Hue bar
        let st_hue_down = state.clone();
        let hue_b_down = hue_bounds_cell.clone();
        let cb_hue_down = self.on_change.clone();

        let hue_b_canvas = hue_bounds_cell.clone();
        let st_hue_drag = state.clone();
        let hue_b_drag = hue_bounds_cell.clone();
        let cb_hue_drag = self.on_change.clone();

        let hue_thumb_x =
            ((hue / 360.0) * sv_w - thumb_d * 0.5).clamp(0.0, sv_w - thumb_d);

        let rainbow_stops: [((u8, u8, u8), (u8, u8, u8)); 6] = [
            ((255, 0, 0), (255, 255, 0)),
            ((255, 255, 0), (0, 255, 0)),
            ((0, 255, 0), (0, 255, 255)),
            ((0, 255, 255), (0, 0, 255)),
            ((0, 0, 255), (255, 0, 255)),
            ((255, 0, 255), (255, 0, 0)),
        ];

        let mut rainbow_row = div()
            .w_full()
            .h_full()
            .rounded_b(px(8.0))
            .overflow_hidden()
            .grid()
            .grid_cols(6);
        for (c0, c1) in rainbow_stops {
            rainbow_row = rainbow_row.child(div().w_full().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(rgb(c0.0, c0.1, c0.2), 0.0),
                linear_color_stop(rgb(c1.0, c1.1, c1.2), 1.0),
            )));
        }

        let hue_bar = div()
            .id(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "cp-hue".into(),
            ))
            .relative()
            .w(px(sv_w))
            .h(px(hue_h))
            .cursor_default()
            .child(rainbow_row)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        hue_b_canvas.set(bounds);
                    },
                    move |_b, (), window, _cx| {
                        if dragging != DragTarget::Hue {
                            return;
                        }
                        let st_mv = st_hue_drag.clone();
                        let b_mv = hue_b_drag.clone();
                        let cb_mv = cb_hue_drag.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let b = b_mv.get();
                            let bw = f32::from(b.size.width).max(1.0);
                            let nh = (((f32::from(ev.position.x) - f32::from(b.origin.x)) / bw)
                                .clamp(0.0, 1.0))
                                * 360.0;
                            let next_rgb = st_mv.update(cx, |s, cx| {
                                s.h = nh;
                                let rgb_out = hsv_to_rgb(s.h, s.s, s.v);
                                s.last_rgb = rgb_out;
                                cx.notify();
                                rgb_out
                            });
                            if let Some(ref f) = cb_mv {
                                f(next_rgb, w, cx);
                            }
                        });

                        let st_up = st_hue_drag.clone();
                        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _w, cx| {
                            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                return;
                            }
                            st_up.update(cx, |s, cx| {
                                s.dragging = DragTarget::None;
                                cx.notify();
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                let b = hue_b_down.get();
                let bw = f32::from(b.size.width).max(1.0);
                let nh = (((f32::from(ev.position.x) - f32::from(b.origin.x)) / bw)
                    .clamp(0.0, 1.0))
                    * 360.0;
                let next_rgb = st_hue_down.update(cx, |s, cx| {
                    s.dragging = DragTarget::Hue;
                    s.h = nh;
                    let rgb_out = hsv_to_rgb(s.h, s.s, s.v);
                    s.last_rgb = rgb_out;
                    cx.notify();
                    rgb_out
                });
                if let Some(ref f) = cb_hue_down {
                    f(next_rgb, w, cx);
                }
            })
            .child(
                div()
                    .absolute()
                    .left(px(hue_thumb_x))
                    .top(px(0.0))
                    .w(px(thumb_d))
                    .h(px(thumb_d))
                    .rounded_full()
                    .border_2()
                    .border_color(white)
                    .bg(pure_hue)
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.30)).blur_radius(px(5.0)),
                    ]),
            );

        let mut panel = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(sv_square)
                    .child(hue_bar),
            )
            .child(
                div()
                    .w(px(sv_w))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(border)
                    .text_size(px(13.0))
                    .text_color(tokens.foreground())
                    .text_center()
                    .child(format!("rgb({r}, {g}, {b})")),
            );

        if self.color != self.default_color {
            let def = self.default_color;
            let cb = self.on_change.clone();
            let mut reset = Button::new(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "reset".into(),
            ))
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Solid)
            .color(ButtonColor::Danger)
            .full_width()
            .label(t_or("common.reset", "Reset"));
            if let Some(f) = cb {
                reset = reset.on_click(move |_ev, w, cx| f(def, w, cx));
            }
            panel = panel.child(reset);
        }

        let panel = Popover::new(self.id, swatch, panel).width(228.0);
        match self.blur {
            Some(enabled) => panel.blur(enabled),
            None => panel,
        }
    }
}

//! CompressO `Slider` component — 1:1 GPUI port of `src/components/Slider/index.tsx`.
//!
//! Signature 32px (`h-8`, `rounded-xl`) frosted scrubber bar with:
//! - Recessed `glassTrack` container
//! - Lighter frosted fill block (`max(pos, 14px)` standard, or bipolar from `origin`)
//! - Thin vertical pill handle (`4px` wide; `14px` resting -> `20px` hovered/dragged)
//! - Subtle vertical step ticks (when `step` is set and `1 < ticks <= 40`)
//! - Inline left label (`12px` muted) and right value (`12px` crisp / custom color)
//! - Optional clickable marks row below (`Low`, `Medium`, `High`)
//! - Pointer click & drag across full bar width, plus double-click `reset_value`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, px, relative, AnimationExt, App, Bounds, BoxShadow, DispatchPhase, ElementId,
    FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, RenderOnce, SharedString, Window,
};

use crate::ui::motion::{anim, FAST_MS};

use crate::ui::glass::glass_track;
use crate::ui::tokens::{
    rgb, rgba, ThemeTokens, WHITE1, ZINC_100, ZINC_300, ZINC_400, ZINC_500, ZINC_600, ZINC_700,
    ZINC_800, ZINC_900,
};

const MAX_TICKS: usize = 40;

#[derive(Debug, Clone)]
pub struct SliderMark {
    pub value: f64,
    pub label: SharedString,
}

impl SliderMark {
    pub fn new(value: f64, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

type ChangeHandler = Rc<dyn Fn(f64, &mut Window, &mut App) + 'static>;

struct SliderInteractionState {
    dragging: bool,
    hovered: bool,
    last_active: bool,
    from_p: f32,
    to_p: f32,
    anim_gen: usize,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let ra = a.to_rgb();
    let rb = b.to_rgb();
    gpui_kit::Rgba {
        r: ra.r + (rb.r - ra.r) * t,
        g: ra.g + (rb.g - ra.g) * t,
        b: ra.b + (rb.b - ra.b) * t,
        a: ra.a + (rb.a - ra.a) * t,
    }
    .into()
}

fn snap_and_clamp(val: f64, min: f64, max: f64, step: f64) -> f64 {
    let clamped = val.clamp(min, max);
    if step <= 0.0 {
        return clamped;
    }
    let snapped = ((clamped - min) / step).round() * step + min;
    // Strip float noise
    let rounded = (snapped * 10000.0).round() / 10000.0;
    rounded.clamp(min, max)
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    label: Option<SharedString>,
    value: f64,
    value_text: Option<SharedString>,
    value_color: Option<Hsla>,
    min: f64,
    max: f64,
    step: Option<f64>,
    origin: Option<f64>,
    reset_value: Option<f64>,
    marks: Vec<SliderMark>,
    show_ticks: bool,
    label_outside: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

#[allow(dead_code)]
impl Slider {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            value: 0.0,
            value_text: None,
            value_color: None,
            min: 0.0,
            max: 100.0,
            step: None,
            origin: None,
            reset_value: None,
            marks: Vec::new(),
            show_ticks: true,
            label_outside: false,
            disabled: false,
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }

    pub fn value_text(mut self, text: impl Into<SharedString>) -> Self {
        self.value_text = Some(text.into());
        self
    }

    pub fn value_color(mut self, color: Hsla) -> Self {
        self.value_color = Some(color);
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.min = min;
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        self.max = max;
        self
    }

    /// Sets the step increment and draws faint step ticks (when `<= 40` steps).
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// Draw the faint step ticks (default true). The quality slider
    /// hides them — with a 1% step there would be a hundred.
    pub fn ticks(mut self, show: bool) -> Self {
        self.show_ticks = show;
        self
    }

    /// Render the label (left) and value (right) on a row above the
    /// track instead of inside it (HeroUI `labelPlacement="outside"`).
    pub fn label_outside(mut self, show: bool) -> Self {
        self.label_outside = show;
        self
    }

    /// Bipolar origin (e.g. `0.0` for `-45..45` rotation). Fill extends between
    /// `origin` and `value`.
    pub fn origin(mut self, origin: f64) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Double-clicking the bar resets to this value.
    pub fn reset_value(mut self, reset: f64) -> Self {
        self.reset_value = Some(reset);
        self
    }

    pub fn marks(mut self, marks: Vec<SliderMark>) -> Self {
        self.marks = marks;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let min = self.min;
        let max = self.max;
        let range = if (max - min).abs() > f64::EPSILON {
            max - min
        } else {
            1.0
        };
        let value_step = self.step.unwrap_or(1.0);
        let clamped_value = self.value.clamp(min, max);
        let pos = ((clamped_value - min) / range).clamp(0.0, 1.0) as f32;
        let origin_pos = self
            .origin
            .map(|o| ((o.clamp(min, max) - min) / range).clamp(0.0, 1.0) as f32);

        let state_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "slider-state".into()),
            cx,
            |_w, _cx| SliderInteractionState {
                dragging: false,
                hovered: false,
                last_active: false,
                from_p: 0.0,
                to_p: 0.0,
                anim_gen: 0,
                bounds: Rc::new(Cell::new(Bounds::default())),
            },
        );
        let (is_dragging, is_active, from_p, to_p, anim_gen, bounds_cell) =
            state_entity.update(cx, |st, _cx| {
                let active = (st.dragging || st.hovered) && !self.disabled;
                if active != st.last_active {
                    st.from_p = if st.last_active { 1.0 } else { 0.0 };
                    st.to_p = if active { 1.0 } else { 0.0 };
                    st.last_active = active;
                    st.anim_gen = st.anim_gen.wrapping_add(1);
                }
                (
                    st.dragging,
                    active,
                    st.from_p,
                    st.to_p,
                    st.anim_gen,
                    st.bounds.clone(),
                )
            });

        let (track_bg, track_border) = glass_track(tokens.dark);
        let fill_bg = if tokens.dark {
            rgba(255, 255, 255, 0.09)
        } else {
            rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.60)
        };
        let fill_inset = if tokens.dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(255, 255, 255, 0.50)
        };
        let fill_shadows = vec![BoxShadow::new(px(0.0), px(1.0), fill_inset).inset()];

        let rest_handle_bg = if tokens.dark {
            rgba(255, 255, 255, 0.60)
        } else {
            rgba(ZINC_500.0, ZINC_500.1, ZINC_500.2, 0.80)
        };
        let active_handle_bg = if tokens.dark {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        } else {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        };
        let handle_el = if anim_gen > 0 {
            let handle_anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("slider-handle-{anim_gen}").into(),
            );
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.0))
                .with_animation(
                    handle_anim_id,
                    anim(FAST_MS),
                    move |el, delta| {
                        let p = from_p + (to_p - from_p) * delta;
                        let h = 14.0 + 6.0 * p;
                        let c = lerp_hsla(rest_handle_bg, active_handle_bg, p);
                        el.child(div().w(px(4.0)).h(px(h)).rounded(px(2.0)).bg(c))
                    },
                )
                .into_any_element()
        } else {
            let h = if is_active { 20.0 } else { 14.0 };
            let c = if is_active {
                active_handle_bg
            } else {
                rest_handle_bg
            };
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.0))
                .child(div().w(px(4.0)).h(px(h)).rounded(px(2.0)).bg(c))
                .into_any_element()
        };

        let tick_color = if tokens.dark {
            rgba(255, 255, 255, 0.12)
        } else {
            rgba(ZINC_400.0, ZINC_400.1, ZINC_400.2, 0.40)
        };

        let label_color = if tokens.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
        };
        let value_color = self.value_color.unwrap_or_else(|| {
            if tokens.dark {
                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
            } else {
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
            }
        });

        let shown_value = self.value_text.unwrap_or_else(|| {
            if (clamped_value - clamped_value.round()).abs() < 1e-6 {
                format!("{}", clamped_value.round() as i64).into()
            } else {
                format!("{clamped_value:.2}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
                    .into()
            }
        });

        // Build bar
        let mut bar = div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .h(px(32.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .overflow_hidden();

        if self.disabled {
            bar = bar.opacity(0.50).cursor_default();
        } else {
            bar = bar.cursor_col_resize();
        }

        // Bounds tracker + window-wide pointer capture while dragging
        // (equivalent to DOM `setPointerCapture` so dragging continues smoothly
        // even when the cursor moves outside the slider bar).
        let bounds_for_canvas = bounds_cell.clone();
        let drag_state_for_paint = state_entity.clone();
        let drag_cb_for_paint = self.on_change.clone();
        let drag_disabled = self.disabled;
        bar = bar.child(
            canvas(
                move |bounds, _w, _cx| {
                    bounds_for_canvas.set(bounds);
                    bounds
                },
                move |bounds, _prepaint, window, _cx| {
                    if !is_dragging || drag_disabled {
                        return;
                    }
                    if let Some(cb) = drag_cb_for_paint.clone() {
                        let st_move = drag_state_for_paint.clone();
                        window.on_mouse_event(
                            move |ev: &MouseMoveEvent, phase, w, cx| {
                                if phase != DispatchPhase::Bubble {
                                    return;
                                }
                                if !st_move.read(cx).dragging {
                                    return;
                                }
                                if ev.pressed_button != Some(MouseButton::Left) {
                                    st_move.update(cx, |s, cx| {
                                        s.dragging = false;
                                        cx.notify();
                                    });
                                    return;
                                }
                                let bw = f32::from(bounds.size.width).max(1.0);
                                let frac = ((f32::from(ev.position.x) - f32::from(bounds.origin.x))
                                    / bw)
                                    .clamp(0.0, 1.0) as f64;
                                let next = snap_and_clamp(min + frac * range, min, max, value_step);
                                cb(next, w, cx);
                            },
                        );
                    }
                    let st_up = drag_state_for_paint.clone();
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _w, cx| {
                        if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                            return;
                        }
                        if st_up.read(cx).dragging {
                            st_up.update(cx, |s, cx| {
                                s.dragging = false;
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        );

        // Step ticks (if explicit step provided and <= MAX_TICKS)
        if self.show_ticks {
            if let Some(st) = self.step {
            if st > 0.0 {
                let tick_count = (range / st).round() as usize;
                if tick_count > 1 && tick_count <= MAX_TICKS {
                    for i in 1..tick_count {
                        let frac = i as f32 / tick_count as f32;
                        bar = bar.child(
                            div()
                                .absolute()
                                .top(px(11.0))
                                .left(relative(frac))
                                .w(px(1.0))
                                .h(px(8.0))
                                .bg(tick_color),
                        );
                    }
                }
            }
            }
        }

        // Fill block + vertical handle
        if let Some(op) = origin_pos {
            let left_frac = pos.min(op);
            let width_frac = (pos - op).abs();
            bar = bar
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .left(relative(left_frac))
                        .w(relative(width_frac))
                        .bg(fill_bg)
                        .shadow(fill_shadows),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(5.0))
                        .left(relative(pos.clamp(0.03, 0.97)))
                        .ml(px(-2.0))
                        .child(handle_el),
                );
        } else {
            bar = bar.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .left(px(0.0))
                    .min_w(px(14.0))
                    .w(relative(pos))
                    .rounded(px(11.0))
                    .bg(fill_bg)
                    .shadow(fill_shadows)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .pr(px(6.0))
                    .child(handle_el),
            );
        }

        let label_text = self.label.clone().unwrap_or_default();
        let shown_value_out = shown_value.clone();
        // Inline left label + right value (unless placed outside)
        if !self.label_outside {
        bar = bar.child(
            div()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(12.0))
                .right(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family("Poppins")
                        .font_weight(FontWeight::NORMAL)
                        .text_size(px(12.0))
                        .text_color(label_color)
                        .child(label_text.clone()),
                )
                .child(
                    div()
                        .font_family("Poppins")
                        .font_weight(FontWeight::NORMAL)
                        .text_size(px(12.0))
                        .text_color(value_color)
                        .child(shown_value),
                ),
        );
        }

        // Pointer interactions (hover, press+drag, double-click reset)
        if !self.disabled {
            let st_hover = state_entity.clone();
            bar = bar.on_hover(move |hovered, _w, cx| {
                st_hover.update(cx, |s, cx| {
                    if s.hovered != *hovered {
                        s.hovered = *hovered;
                        cx.notify();
                    }
                });
            });

            if let Some(on_change) = self.on_change.clone() {
                let st_down = state_entity.clone();
                let bounds_down = bounds_cell.clone();
                let reset_val = self.reset_value;
                let cb_down = on_change.clone();
                bar = bar.on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                    if ev.click_count == 2 {
                        if let Some(rv) = reset_val {
                            cb_down(snap_and_clamp(rv, min, max, value_step), w, cx);
                            return;
                        }
                    }
                    st_down.update(cx, |s, cx| {
                        s.dragging = true;
                        cx.notify();
                    });
                    let b = bounds_down.get();
                    let bw = f32::from(b.size.width).max(1.0);
                    let frac = ((f32::from(ev.position.x) - f32::from(b.origin.x)) / bw)
                        .clamp(0.0, 1.0) as f64;
                    let next = snap_and_clamp(min + frac * range, min, max, value_step);
                    cb_down(next, w, cx);
                });
            }
        }

        let mut container = div().w_full().flex().flex_col();
        if self.label_outside {
            container = container.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mb(px(6.0))
                    .child(
                        div()
                            .font_family("Poppins")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.0))
                            .text_color(label_color)
                            .child(label_text),
                    )
                    .child(
                        div()
                            .font_family("Poppins")
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.0))
                            .text_color(value_color)
                            .child(shown_value_out),
                    ),
            );
        }
        container = container.child(bar);

        // Marks row below bar
        if !self.marks.is_empty() {
            let mark_color = if tokens.dark {
                rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
            } else {
                rgb(ZINC_500.0, ZINC_500.1, ZINC_500.2)
            };
            let mark_hover = if tokens.dark {
                rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2)
            } else {
                rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
            };

            let mut marks_row = div().relative().w_full().mt(px(6.0)).h(px(16.0));

            for (idx, mark) in self.marks.into_iter().enumerate() {
                let mark_val = mark.value;
                let mark_pos = ((mark_val - min) / range).clamp(0.0, 1.0) as f32;
                let mut m = div()
                    .id(ElementId::NamedChild(
                        Arc::new(self.id.clone()),
                        format!("mark-{idx}").into(),
                    ))
                    .font_family("Poppins")
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(11.0))
                    .text_color(mark_color)
                    .whitespace_nowrap()
                    .cursor_default()
                    .child(mark.label);

                if !self.disabled {
                    m = m.hover(move |s| s.text_color(mark_hover));
                    if let Some(cb) = self.on_change.clone() {
                        m = m.on_click(move |_ev, w, cx| {
                            cb(snap_and_clamp(mark_val, min, max, value_step), w, cx);
                        });
                    }
                }

                // Exact proportional positioning (edge-clamped at <=5% / >=95%, centered otherwise)
                let positioned = if mark_pos <= 0.05 {
                    div().absolute().top(px(0.0)).left(px(0.0)).child(m)
                } else if mark_pos >= 0.95 {
                    div().absolute().top(px(0.0)).right(px(0.0)).child(m)
                } else {
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(relative(mark_pos))
                        .w(px(0.0))
                        .flex()
                        .justify_center()
                        .child(m)
                };
                marks_row = marks_row.child(positioned);
            }
            container = container.child(marks_row);
        }

        container
    }
}

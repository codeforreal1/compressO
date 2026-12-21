//! CompressO Progress & CircularProgress (`src/components/Progress/index.tsx`).
//!
//! 1:1 visual port of HeroUI `Progress` and `CircularProgress`:
//! - `Progress`: linear pill bar (`Sm` 4px, `Md` 12px, `Lg` 16px), optional label + value label,
//!   determinate fill & smooth indeterminate sweep.
//! - `CircularProgress`: vector SVG-quality ring drawn via `PathBuilder::stroke`, sizes `Sm` (32px),
//!   `Md` (40px), `Lg` (48px), optional centered `value%` label, determinate & indeterminate modes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use gpui_kit::{
    canvas, div, point, px, relative, Animation, AnimationExt, AnyElement, ElementId,
    FontWeight, Hsla,
    IntoElement, ParentElement, PathBuilder, RenderOnce, SharedString, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl ProgressSize {
    fn height_px(self) -> f32 {
        match self {
            Self::Sm => 4.0,
            Self::Md => 12.0,
            Self::Lg => 16.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ProgressColor {
    #[default]
    Primary,
    Success,
    Danger,
    Warning,
    Default,
}

impl ProgressColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Success => tokens.success(),
            Self::Danger => tokens.danger(),
            Self::Warning => tokens.warning(),
            Self::Default => tokens.muted_foreground(),
        }
    }
}

#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: f32,
    size: ProgressSize,
    color: ProgressColor,
    label: Option<SharedString>,
    show_value_label: bool,
    indeterminate: bool,
    dark_override: Option<bool>,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: ProgressSize::Md,
            color: ProgressColor::Primary,
            label: None,
            show_value_label: false,
            indeterminate: false,
            dark_override: None,
        }
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: ProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let mut tokens = ThemeTokens::from_cx(cx);
        if let Some(dark) = self.dark_override {
            tokens.dark = dark;
        }
        let h = self.size.height_px();
        let fill_color = self.color.resolve(&tokens);
        // Subtle track: a faint rail so the fill reads without a gray bar.
        let track_color = if tokens.dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(0, 0, 0, 0.08)
        };

        let mut root = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .font_family("Poppins");

        if self.label.is_some() || self.show_value_label {
            let mut header = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(14.0))
                .text_color(tokens.foreground());

            if let Some(lbl) = self.label {
                header = header.child(div().child(lbl));
            } else {
                header = header.child(div());
            }

            if self.show_value_label && !self.indeterminate {
                header = header.child(div().child(format!("{}%", self.value.round() as i32)));
            }

            root = root.child(header);
        }

        let track = div()
            .relative()
            .w_full()
            .h(px(h))
            .rounded_full()
            .bg(track_color)
            .overflow_hidden();

        let track = if self.indeterminate {
            let anim_id = self.id.clone();
            track.child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(relative(0.40))
                    .rounded_full()
                    .bg(fill_color)
                    .with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(1200)).repeat(),
                        |el, delta| {
                            // Sweep smoothly from -40% to 100%
                            let left_frac = -0.40 + delta * 1.40;
                            el.left(relative(left_frac))
                        },
                    ),
            )
        } else {
            let frac = (self.value / 100.0).clamp(0.0, 1.0);
            track.child(
                div()
                    .h_full()
                    .w(relative(frac))
                    .rounded_full()
                    .bg(fill_color),
            )
        };

        root.child(track)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CircularProgressSize {
    /// 24px ring (e.g. around the tray's CompressO logo).
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    Preparation,
}

impl CircularProgressSize {
    fn diameter_px(self) -> f32 {
        match self {
            Self::Xs => 24.0,
            Self::Sm => 32.0,
            Self::Md => 40.0,
            Self::Lg => 48.0,
            Self::Xl => 96.0,
            Self::Preparation => 136.0,
        }
    }

    fn font_px(self) -> f32 {
        match self {
            Self::Xs => 8.0,
            Self::Sm => 9.0,
            Self::Md => 10.0,
            Self::Lg => 11.0,
            Self::Xl | Self::Preparation => 15.0,
        }
    }
}

#[derive(IntoElement)]
pub struct CircularProgress {
    id: ElementId,
    value: f32,
    size: CircularProgressSize,
    color: ProgressColor,
    stroke_width: f32,
    show_value_label: bool,
    indeterminate: bool,
    on_dark: bool,
}

impl CircularProgress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: CircularProgressSize::Md,
            color: ProgressColor::Primary,
            stroke_width: 3.0,
            show_value_label: false,
            indeterminate: false,
            on_dark: false,
        }
    }

    /// Use crisp white value text and translucent white track (for rings over dark media scrims).
    pub fn on_dark(mut self, on_dark: bool) -> Self {
        self.on_dark = on_dark;
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: CircularProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke_width = width;
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

/// Paints a smooth circular arc using `PathBuilder::stroke`.
pub(crate) fn paint_arc(
    window: &mut Window,
    center_x: f32,
    center_y: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
    stroke_w: f32,
    color: Hsla,
) {
    if sweep_rad.abs() < 0.001 || radius <= 0.5 {
        return;
    }
    let steps = ((sweep_rad.abs() / TAU) * 64.0).ceil().clamp(6.0, 72.0) as usize;
    let mut pb = PathBuilder::stroke(px(stroke_w));
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_rad + sweep_rad * t;
        let pt = point(
            px(center_x + radius * angle.cos()),
            px(center_y + radius * angle.sin()),
        );
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Filled circle used as a round line cap at an arc endpoint.
pub(crate) fn paint_cap_circle(window: &mut Window, x: f32, y: f32, radius: f32, color: Hsla) {
    if radius <= 0.5 {
        return;
    }
    let steps = 16;
    let mut pb = PathBuilder::fill();
    for i in 0..steps {
        let angle = TAU * i as f32 / steps as f32;
        let pt = point(px(x + radius * angle.cos()), px(y + radius * angle.sin()));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Keyed smooth-value state: displayed % chases the target % over
/// 250ms per change (interrupted ticks re-base from the in-flight
/// displayed value), so progress ticks don't snap the arc.
#[derive(Clone, Copy)]
struct CpValState {
    from: f32,
    target: f32,
    since: Option<std::time::Instant>,
    gen: u64,
}

fn cp_displayed_value(st: &CpValState) -> f32 {
    if let Some(t0) = st.since {
        let k = (t0.elapsed().as_secs_f32() / 0.25).clamp(0.0, 1.0);
        let e = k * k * (3.0 - 2.0 * k);
        st.from + (st.target - st.from) * e
    } else {
        st.target
    }
}

/// Keyed transition state for CircularProgress mode flips
/// (indeterminate spinner <-> determinate ring crossfade).
#[derive(Clone, Copy)]
struct CpTransState {
    last_indeterminate: bool,
    since: Option<std::time::Instant>,
    /// Indeterminate-cycle epoch: spinner phase is derived from elapsed
    /// time so it stays continuous across steady<->transition tree
    /// switches (animation-id clocks reset on remount and would snap it).
    ind_start: std::time::Instant,
}

impl RenderOnce for CircularProgress {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let side = self.size.diameter_px();
        let stroke_w = self.stroke_width;
        let fill_color = self.color.resolve(&tokens);
        let track_color = if self.on_dark {
            rgba(255, 255, 255, 0.12)
        } else if tokens.dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(0, 0, 0, 0.08)
        };
        let value_color = if self.on_dark {
            rgba(255, 255, 255, 0.96)
        } else {
            tokens.foreground()
        };
        let frac = (self.value / 100.0).clamp(0.0, 1.0);
        let show_label = self.show_value_label;

        // A progress of exactly 0 means "not yet known": render the
        // indeterminate (spinner) face until the first real percent
        // arrives, regardless of the caller's indeterminate flag.
        let effective_indeterminate = self.indeterminate
            || (self.value <= 0.0 && !matches!(self.size, CircularProgressSize::Preparation));

        // Mode-flip detection (first mount initializes to the current
        // mode, so it renders steady with no intro transition).
        let trans_state = window.use_keyed_state(
            ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "cp-trans-state".into(),
            ),
            cx,
            |_w, _cx| CpTransState {
                last_indeterminate: effective_indeterminate,
                since: None,
                ind_start: std::time::Instant::now(),
            },
        );
        let mut st = *trans_state.read(cx);
        if st.last_indeterminate != effective_indeterminate {
            st.last_indeterminate = effective_indeterminate;
            st.since = Some(std::time::Instant::now());
            let new_st = st;
            trans_state.update(cx, |v: &mut CpTransState, _cx| *v = new_st);
        }
        let in_transition = st
            .since
            .is_some_and(|t| t.elapsed() < Duration::from_millis(800));

        let ind_start = st.ind_start;

        let ind_id = ElementId::NamedChild(
            std::sync::Arc::new(self.id.clone()),
            "cp-ind".into(),
        );
        let base = || {
            div()
                .relative()
                .w(px(side))
                .h(px(side))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Poppins")
        };

        let root: AnyElement = if in_transition {
            // Smooth crossfade between the indeterminate spinner and
            // ring (determinate) layers over 450ms. The spinner layer
            // keeps its own repeating cycle underneath; the ring layer's
            // static geometry fades via alpha-scaled paint. Both layers
            // share the same bounds/diameter, so the switch has no size
            // jump — only the 450ms crossfade + count-up from 0.
            let target_ind = effective_indeterminate;
            let trans_id = ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                if target_ind { "cp-trans-ind" } else { "cp-trans-det" }.into(),
            );
            let ind_anim_id = ind_id.clone();
            let target_value = self.value;
            base()
                .with_animation(
                    trans_id,
                    Animation::new(Duration::from_millis(if target_ind { 450 } else { 800 })),
                    move |el, delta| {
                        let e = delta * delta * (3.0 - 2.0 * delta);
                        let (ind_a, ring_a) = if target_ind {
                            (e, 1.0 - e)
                        } else {
                            (1.0 - e, e)
                        };
                        // Determinate reveal counts up from 0 (real-world
                        // flow: progress becomes known starting at 0%);
                        // the arc fill and label follow the same eased
                        // value. Fade-out to indeterminate keeps the
                        // current value while it dissolves.
                        let ring_frac = if target_ind { frac } else { frac * e };
                        let ring_value = if target_ind {
                            target_value
                        } else {
                            target_value * e
                        };
                        let label_text = format!("{}%", ring_value.round() as i32);
                        let mut inner = div().relative().w_full().h_full();
                        if ind_a > 0.01 {
                            inner = inner.child(spinner_indeterminate_layer(
                                ind_anim_id.clone(),
                                ind_start,
                                stroke_w,
                                fill_color,
                                ind_a,
                            ));
                        }
                        if ring_a > 0.01 {
                            inner = inner.child(
                                canvas(
                                    |_b, _w, _cx| {},
                                    move |bounds, (), window, _cx| {
                                        paint_determinate_ring(
                                            window,
                                            bounds,
                                            stroke_w,
                                            track_color,
                                            fill_color,
                                            ring_frac,
                                            ring_a,
                                        );
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            );
                        }
                        if show_label {
                            inner = inner.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(cp_label(&label_text, self.size, value_color, ring_a)),
                            );
                        }
                        el.child(inner)
                    },
                )
                .into_any_element()
        } else if effective_indeterminate {
            base()
                .child(spinner_indeterminate_layer(ind_id, ind_start, stroke_w, fill_color, 1.0))
                .into_any_element()
        } else {
            // Smooth value pursuit: when the target % changes, animate
            // the displayed value from the current displayed value to
            // the new target over 250ms (arc + label together), so
            // backend progress ticks don't snap the ring.
            let val_state = window.use_keyed_state(
                ElementId::NamedChild(
                    std::sync::Arc::new(self.id.clone()),
                    "cp-val".into(),
                ),
                cx,
                |_w, _cx| CpValState {
                    from: self.value,
                    target: self.value,
                    since: None,
                    gen: 0,
                },
            );
            let mut vst = *val_state.read(cx);
            if (vst.target - self.value).abs() > 0.001 {
                vst.from = cp_displayed_value(&vst);
                vst.target = self.value;
                vst.since = Some(std::time::Instant::now());
                vst.gen = vst.gen.wrapping_add(1);
                let new_vst = vst;
                val_state.update(cx, |v: &mut CpValState, _cx| *v = new_vst);
            }
            let val_animating = vst
                .since
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
            if val_animating {
                let from_v = vst.from;
                let target_v = vst.target;
                let val_id = ElementId::NamedChild(
                    std::sync::Arc::new(self.id.clone()),
                    format!("cp-val-{}", vst.gen).into(),
                );
                let label_size = self.size;
                base()
                    .with_animation(
                        val_id,
                        Animation::new(Duration::from_millis(250)),
                        move |el, delta| {
                            let e = delta * delta * (3.0 - 2.0 * delta);
                            let v = from_v + (target_v - from_v) * e;
                            let mut inner = div().relative().w_full().h_full();
                            inner = inner.child(
                                canvas(
                                    |_b, _w, _cx| {},
                                    move |bounds, (), window, _cx| {
                                        paint_determinate_ring(
                                            window,
                                            bounds,
                                            stroke_w,
                                            track_color,
                                            fill_color,
                                            (v / 100.0).clamp(0.0, 1.0),
                                            1.0,
                                        );
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            );
                            if show_label {
                                inner = inner.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(cp_label(
                                            &format!("{}%", v.round() as i32),
                                            label_size,
                                            value_color,
                                            1.0,
                                        )),
                                );
                            }
                            el.child(inner)
                        },
                    )
                    .into_any_element()
            } else {
                let mut d = base().child(
                    canvas(
                        |_b, _w, _cx| {},
                        move |bounds, (), window, _cx| {
                            paint_determinate_ring(
                                window,
                                bounds,
                                stroke_w,
                                track_color,
                                fill_color,
                                frac,
                                1.0,
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
                if show_label {
                    d = d.child(cp_label(
                        &format!("{}%", self.value.round() as i32),
                        self.size,
                        value_color,
                        1.0,
                    ));
                }
                d.into_any_element()
            }
        };

        root
    }
}

fn cp_label(text: &str, size: CircularProgressSize, color: Hsla, opacity: f32) -> AnyElement {
    div()
        .text_size(px(size.font_px()))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .opacity(opacity)
        .child(text.to_string())
        .into_any_element()
}

/// Indeterminate face: the HeroUI default spinner (solid + dotted
/// bottom arcs, 800ms cycle) painted inside the same bounds as the
/// determinate ring — inset by 1px so its outer edge matches the
/// ring's outer edge exactly, giving a size-seamless mode switch.
/// Phase derives from `ind_start` elapsed so it stays continuous
/// across steady<->transition tree switches; `alpha` fades the
/// whole spinner during mode crossfades.
fn spinner_indeterminate_layer(
    anim_id: ElementId,
    ind_start: std::time::Instant,
    stroke_w: f32,
    fill_color: Hsla,
    alpha: f32,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .with_animation(
            anim_id,
            Animation::new(Duration::from_millis(800)).repeat(),
            move |el, _delta| {
                el.child(
                    canvas(
                        |_b, _w, _cx| {},
                        move |bounds, () , window, _cx| {
                            let phase = (std::time::Instant::now()
                                .duration_since(ind_start)
                                .as_secs_f32()
                                / 0.8)
                                .rem_euclid(1.0);
                            let color = Hsla {
                                a: fill_color.a * alpha,
                                ..fill_color
                            };
                            let (ox, oy) = (
                                f32::from(bounds.origin.x),
                                f32::from(bounds.origin.y),
                            );
                            let (w, h) = (
                                f32::from(bounds.size.width),
                                f32::from(bounds.size.height),
                            );
                            let inset = gpui_kit::Bounds {
                                origin: point(px(ox + 1.0), px(oy + 1.0)),
                                size: gpui_kit::Size {
                                    width: px((w - 2.0).max(0.0)),
                                    height: px((h - 2.0).max(0.0)),
                                },
                            };
                            super::spinner::paint_hero_spinner(
                                window, inset, stroke_w, color, phase,
                            );
                        },
                    )
                    .size_full(),
                )
            },
        )
        .into_any_element()
}

/// Determinate ring paint (subtle track + solid arc with round caps),
/// alpha-scaled for mode transitions.
fn paint_determinate_ring(
    window: &mut Window,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    stroke_w: f32,
    track_color: Hsla,
    fill_color: Hsla,
    frac: f32,
    alpha: f32,
) {
    let cx_p = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
    let cy_p = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5)
        - stroke_w * 0.5
        - 1.0;
    let track = Hsla {
        a: track_color.a * alpha,
        ..track_color
    };
    let fill = Hsla {
        a: fill_color.a * alpha,
        ..fill_color
    };
    paint_arc(window, cx_p, cy_p, r, 0.0, TAU, stroke_w, track);
    if frac > 0.0 {
        let sweep = frac * TAU;
        paint_arc(window, cx_p, cy_p, r, -FRAC_PI_2, sweep, stroke_w, fill);
        let cap_r = stroke_w * 0.5;
        paint_cap_circle(
            window,
            cx_p + r * (-FRAC_PI_2).cos(),
            cy_p + r * (-FRAC_PI_2).sin(),
            cap_r,
            fill,
        );
        paint_cap_circle(
            window,
            cx_p + r * (-FRAC_PI_2 + sweep).cos(),
            cy_p + r * (-FRAC_PI_2 + sweep).sin(),
            cap_r,
            fill,
        );
    }
}

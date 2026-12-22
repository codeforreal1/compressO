//! Shared motion & easing tokens for CompressO's GPUI UI.
//!
//! GPUI's built-in `ease_out_quint()` completes ~76% of the transition in the first 25% of the
//! duration, making short animations feel snappy/abrupt. `ease_out_cubic()` paired with
//! Framer-Motion-calibrated durations (`220ms`–`340ms`) gives every toggle, popover, accordion,
//! and sliding panel a smooth, perceptible glide.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{
    canvas, div, px, Animation, AnimationExt, AnyElement, Context, ElementId, IntoElement,
    ParentElement, SpringAnimation, SpringConfig, Styled, Window,
};

/// Smooth cubic ease-out (`1 - (1 - t)^3`), closely matching CSS `ease-out` and
/// critically-damped Framer Motion springs.
pub fn ease_out_cubic() -> impl Fn(f32) -> f32 {
    |t: f32| {
        let inv = 1.0 - t.clamp(0.0, 1.0);
        1.0 - inv * inv * inv
    }
}

/// Micro-transitions: checkbox tick, tooltip fade, slider handle hover (`220ms`).
pub const FAST_MS: u64 = 220;
/// Standard interactive controls: switch toggle, popover/menu entrance, unit switch (`260ms`).
pub const NORMAL_MS: u64 = 260;
/// Gliding pills & modals: tabs, gliding toggle, modal entrance, chevron rotation (`300ms`).
pub const SMOOTH_MS: u64 = 300;
/// Layout-morphing panels: accordion height expand/collapse, sliding panels (`340ms`).
pub const PANEL_MS: u64 = 340;

/// Critically-damped snappy spring (damping ratio ~1.0, zero overshoot/bounce).
/// Ideal for interactive controls: chevrons, pills, icons, rotate/flip.
pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(380.0, 39.0, 1.0);

/// Critically-damped crisp spring (damping ratio ~1.0, zero overshoot/bounce).
/// Ideal for compact horizontal reveals like preset action buttons (`+` / `↺`).
pub const SPRING_CRISP: SpringConfig = SpringConfig::new(420.0, 41.0, 1.0);

/// Critically-damped gentle spring (damping ratio ~1.0, zero overshoot/bounce).
/// Ideal for layout-morphing height containers: toggle sections, accordions, header bars.
pub const SPRING_GENTLE: SpringConfig = SpringConfig::new(280.0, 33.5, 1.0);

pub fn anim(duration_ms: u64) -> Animation {
    Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic())
}

/// Stateful, velocity-preserving spring animation targeting a normalized `f32` value.
pub fn spring_to(config: SpringConfig, target: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(config)
        .to(target)
        .with_epsilon(0.001)
}

/// Keep the full control mounted while its clipped height, gap and opacity
/// follow one spring. A second click can reverse the transition in place.
pub(crate) fn setting_reveal<T: 'static>(
    id: &'static str,
    open: bool,
    content: impl IntoElement,
    window: &mut Window,
    cx: &mut Context<T>,
) -> AnyElement {
    let state = window.use_keyed_state(ElementId::Name(id.into()), cx, |_, _| {
        Rc::new(Cell::new(0.0_f32))
    });
    let height = state.read(cx).clone();
    let measure = height.clone();
    let body = div()
        .relative()
        .w_full()
        .flex_shrink_0()
        .child(content)
        .child(
            canvas(
                move |bounds, _, _| {
                    let h = f32::from(bounds.size.height);
                    if h > 1.0 {
                        measure.set(h);
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        );
    div()
        .w_full()
        .overflow_hidden()
        .child(body)
        .with_spring(
            ElementId::NamedChild(Arc::new(ElementId::Name(id.into())), "reveal".into()),
            spring_to(SPRING_GENTLE, if open { 1.0 } else { 0.0 }),
            move |el, value| {
                let t = value.clamp(0.0, 1.0);
                let el = el.opacity(t);
                if t == 0.0 {
                    el.h(px(0.0)).invisible()
                } else if t == 1.0 {
                    el
                } else {
                    el.h(px(height.get() * t))
                }
            },
        )
        .into_any_element()
}

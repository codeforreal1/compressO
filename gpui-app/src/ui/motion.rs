//! Shared motion & easing tokens for CompressO's GPUI UI.
//!
//! GPUI's built-in `ease_out_quint()` completes ~76% of the transition in the first 25% of the
//! duration, making short animations feel snappy/abrupt. `ease_out_cubic()` paired with
//! Framer-Motion-calibrated durations (`220ms`–`340ms`) gives every toggle, popover, accordion,
//! and sliding panel a smooth, perceptible glide.

use std::time::Duration;

use gpui_kit::Animation;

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

pub fn anim(duration_ms: u64) -> Animation {
    Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic())
}

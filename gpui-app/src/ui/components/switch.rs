//! CompressO `Switch` component — 1:1 GPUI port of `src/components/Switch/index.tsx`
//! and HeroUI `Switch` styles + smooth toggle animation.
//!
//! Supports `Sm` (44×24px track, 20×16px thumb — default) and `Xs` (36×18px track,
//! 16×12px thumb — compact), frosted glass track with vertical sheen + inner ring,
//! dynamic `primary` accent fill when checked, glossy white thumb with drop shadow,
//! 180ms ease-out thumb glide + track color crossfade on toggle (zero initial-mount
//! jump), optional right-hand label, disabled state, and native macOS arrow cursor.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    div, linear_color_stop, linear_gradient, px, AnimationExt, App, BoxShadow, ElementId,
    FontWeight, Hsla, IntoElement, RenderOnce, SharedString, Window,
};

use crate::ui::motion::{anim, NORMAL_MS};

use crate::ui::tokens::{
    blend_over_rgb, rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_300,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwitchSize {
    /// Compact `36×18px` switch (e.g. menu bar / dense rows).
    Xs,
    /// Standard `44×24px` switch (default across Output Settings & App Settings).
    #[default]
    Sm,
}

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// Per-instance animation tracker stored via `window.use_keyed_state` so callers
/// stay completely stateless (`Switch::new(id).checked(val).on_change(...)`).
struct SwitchAnimState {
    last_checked: bool,
    from_t: f32,
    to_t: f32,
    generation: usize,
    animating: bool,
}

/// Linearly interpolate two `Hsla` colors in RGBA space for clean gray↔orange crossfades.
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

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    size: SwitchSize,
    label: Option<SharedString>,
    disabled: bool,
    dark_override: Option<bool>,
    on_change: Option<ChangeHandler>,
}

#[allow(dead_code)]
impl Switch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            size: SwitchSize::Sm,
            label: None,
            disabled: false,
            dark_override: None,
            on_change: None,
        }
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn size(mut self, size: SwitchSize) -> Self {
        self.size = size;
        self
    }

    pub fn sm(self) -> Self {
        self.size(SwitchSize::Sm)
    }

    pub fn xs(self) -> Self {
        self.size(SwitchSize::Xs)
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut tokens = ThemeTokens::from_cx(cx);
        if let Some(dark) = self.dark_override {
            tokens.dark = dark;
        }

        let (track_w, track_h, pad_x, thumb_w, thumb_h, travel, font_size, label_gap) =
            match self.size {
                SwitchSize::Sm => (44.0, 24.0, 3.0, 20.0, 16.0, 18.0, 14.0, 8.0),
                SwitchSize::Xs => (36.0, 18.0, 2.0, 16.0, 12.0, 16.0, 12.0, 6.0),
            };

        // Track state transitions without animating on first mount
        let checked = self.checked;
        let state_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "switch-anim".into()),
            cx,
            move |_w, _cx| SwitchAnimState {
                last_checked: checked,
                from_t: if checked { 1.0 } else { 0.0 },
                to_t: if checked { 1.0 } else { 0.0 },
                generation: 0,
                animating: false,
            },
        );

        let (from_t, to_t, generation, animating) = state_entity.update(cx, |st, _cx| {
            if st.last_checked != checked {
                st.from_t = if st.last_checked { 1.0 } else { 0.0 };
                st.to_t = if checked { 1.0 } else { 0.0 };
                st.last_checked = checked;
                st.generation = st.generation.wrapping_add(1);
                st.animating = true;
            }
            (st.from_t, st.to_t, st.generation, st.animating)
        });

        // Precompute Off & On frosted track endpoints for smooth color crossfade
        let (off_top, off_bot, off_ring) = if tokens.dark {
            (
                rgba(255, 255, 255, 0.18),
                rgba(255, 255, 255, 0.08),
                rgba(255, 255, 255, 0.15),
            )
        } else {
            (
                blend_over_rgb(ZINC_200, WHITE1, 0.50),
                rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2),
                rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.60),
            )
        };
        let on_sheen = if tokens.dark { 0.14 } else { 0.25 };
        let on_top = blend_over_rgb(tokens.primary_rgb, WHITE1, on_sheen);
        let on_bot = tokens.primary();
        let on_ring = rgba(255, 255, 255, 0.18);

        let thumb_shadows = vec![
            BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.90)).inset(),
            BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.30)).blur_radius(px(3.0)),
        ];

        let build_track = move |p: f32| {
            let top = lerp_hsla(off_top, on_top, p);
            let bot = lerp_hsla(off_bot, on_bot, p);
            let ring = lerp_hsla(off_ring, on_ring, p);
            let track_shadows = vec![
                BoxShadow::new(px(0.0), px(0.0), ring)
                    .spread_radius(px(1.0))
                    .inset(),
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.15)).inset(),
            ];
            let thumb = div()
                .w(px(thumb_w))
                .h(px(thumb_h))
                .rounded(px(thumb_h * 0.5))
                .bg(rgb(WHITE1.0, WHITE1.1, WHITE1.2))
                .shadow(thumb_shadows.clone())
                .ml(px(travel * p));

            div()
                .flex()
                .flex_row()
                .items_center()
                .w(px(track_w))
                .h(px(track_h))
                .px(px(pad_x))
                .rounded(px(track_h * 0.5))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(top, 0.0),
                    linear_color_stop(bot, 1.0),
                ))
                .shadow(track_shadows)
                .flex_shrink_0()
                .child(thumb)
        };

        let track_el = if animating {
            let anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("switch-slide-{generation}").into(),
            );
            div()
                .with_animation(
                    anim_id,
                    anim(NORMAL_MS),
                    move |el, delta| {
                        let p = from_t + (to_t - from_t) * delta;
                        el.child(build_track(p))
                    },
                )
                .into_any_element()
        } else {
            build_track(to_t).into_any_element()
        };

        let mut root = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(label_gap))
            .cursor_default()
            .child(track_el);

        if let Some(label) = self.label {
            root = root.child(
                div()
                    .font_family("Poppins")
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(font_size))
                    .text_color(tokens.foreground())
                    .whitespace_nowrap()
                    .child(label),
            );
        }

        if self.disabled {
            root = root.opacity(0.50);
        } else {
            let next_val = !self.checked;
            if let Some(handler) = self.on_change {
                root = root.on_click(move |_ev, window, cx| handler(next_val, window, cx));
            }
        }

        root
    }
}

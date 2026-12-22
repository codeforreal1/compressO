//! The app's single loading spinner: `HeroSpinner`, a GPUI port of
//! HeroUI's `Spinner` default variant (see the HeroSpinner section
//! below). Every loading state uses it; `CircularProgress` reuses
//! the same paint for its indeterminate face.

use std::time::Duration;

use gpui_kit::{
    canvas, div, point, px, Animation, AnimationExt, ElementId, Hsla, IntoElement, LineCap,
    ParentElement, PathBuilder, PathStyle, RenderOnce, StrokeOptions, Styled, Window,
};

use crate::ui::tokens::ThemeTokens;

// ---------------------------------------------------------------------------
// HeroSpinner — GPUI port of HeroUI's `Spinner` (default variant)
// (https://v2.heroui.com/docs/components/spinner, MIT License,
// Copyright (c) HeroUI Inc. / NextUI contributors).
//
// Specs from `@heroui/theme` `spinner.ts` + `animations/index.ts`:
// - sizes: wrapper sm 20px / md 32px / lg 40px; border sm 2px /
//   md 3px / lg 3px; label 14/16/18px below an 8px gap.
// - two bottom-only border arcs rotating 0.8s — solid with CSS
//   `ease`, dotted at 75% opacity linear; their phase drift
//   produces the trailing-dots look.
// (HeroUI's gradient/simple/bars/wave/dots variants were removed:
// the app keeps a single spinner look.)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroSpinnerSize {
    Sm,
    #[default]
    Md,
    Lg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroSpinnerColor {
    Current,
    White,
    Default,
    #[default]
    Primary,
    Secondary,
    Success,
    Warning,
    Danger,
}

#[derive(IntoElement)]
pub struct HeroSpinner {
    id: ElementId,
    size: HeroSpinnerSize,
    /// Explicit wrapper size in px (wins over `.size(..)`), for
    /// production sites that used the former loader's exact
    /// pixel sizes (14px button, 28/36px loaders, 96px XL veils).
    /// Border scales proportionally (7.5% of wrapper, clamped 1.5-5px).
    size_px: Option<f32>,
    color: HeroSpinnerColor,
    color_override: Option<Hsla>,
    label: Option<String>,
}

impl HeroSpinner {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: HeroSpinnerSize::Md,
            size_px: None,
            color: HeroSpinnerColor::Primary,
            color_override: None,
            label: None,
        }
    }

    pub fn size(mut self, size: HeroSpinnerSize) -> Self {
        self.size = size;
        self
    }

    /// Explicit wrapper size in px (wins over `.size(..)`).
    pub fn size_px(mut self, px: f32) -> Self {
        self.size_px = Some(px);
        self
    }

    pub fn color(mut self, color: HeroSpinnerColor) -> Self {
        self.color = color;
        self
    }

    /// Explicit color override (wins over `.color(..)`).
    pub fn custom_color(mut self, color: Hsla) -> Self {
        self.color_override = Some(color);
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    fn resolve_color(&self, tokens: &ThemeTokens) -> Hsla {
        if let Some(c) = self.color_override {
            return c;
        }
        match self.color {
            HeroSpinnerColor::Current => tokens.foreground(),
            HeroSpinnerColor::White => crate::ui::tokens::rgba(255, 255, 255, 1.0),
            HeroSpinnerColor::Default => tokens.muted_foreground(),
            HeroSpinnerColor::Primary => tokens.primary(),
            // HeroUI secondary (#9353d3 purple); CompressO tokens have
            // no secondary color.
            HeroSpinnerColor::Secondary => crate::ui::tokens::rgba(147, 83, 211, 1.0),
            HeroSpinnerColor::Success => tokens.success(),
            HeroSpinnerColor::Warning => tokens.warning(),
            HeroSpinnerColor::Danger => tokens.danger(),
        }
    }
}

fn hero_wrapper_px(size: HeroSpinnerSize) -> f32 {
    match size {
        HeroSpinnerSize::Sm => 20.0,
        HeroSpinnerSize::Md => 32.0,
        HeroSpinnerSize::Lg => 40.0,
    }
}

fn hero_border_px(size: HeroSpinnerSize) -> f32 {
    match size {
        HeroSpinnerSize::Sm => 2.0,
        _ => 3.0,
    }
}

/// CSS `ease` = cubic-bezier(0.25, 0.1, 0.25, 1): solve x(u)=t, return y(u).
fn hero_css_ease(t: f32) -> f32 {
    let (x1, y1, x2, y2) = (0.25f32, 0.1f32, 0.25f32, 1.0f32);
    let t = t.clamp(0.0, 1.0);
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut u = t;
    for _ in 0..14 {
        let x = 3.0 * (1.0 - u) * (1.0 - u) * u * x1 + 3.0 * (1.0 - u) * u * u * x2 + u * u * u;
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) * 0.5;
    }
    3.0 * (1.0 - u) * (1.0 - u) * u * y1 + 3.0 * (1.0 - u) * u * u * y2 + u * u * u
}

impl RenderOnce for HeroSpinner {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let color = self.resolve_color(&tokens);
        let label_color = tokens.foreground();
        let wrapper = self.size_px.unwrap_or_else(|| hero_wrapper_px(self.size));
        let border_px = if self.size_px.is_some() {
            (wrapper * 0.075).clamp(1.5, 5.0)
        } else {
            hero_border_px(self.size)
        };
        let mut root = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0));
        root = root.child(
            div()
                .w(px(wrapper))
                .h(px(wrapper))
                .flex_shrink_0()
                .with_animation(
                    self.id,
                    Animation::new(Duration::from_millis(800)).repeat(),
                    move |el, delta| {
                        el.child(
                            canvas(
                                |_b, _w, _cx| {},
                                move |bounds, (), window, _cx| {
                                    paint_hero_spinner(window, bounds, border_px, color, delta);
                                },
                            )
                            .size_full(),
                        )
                    },
                ),
        );
        if let Some(label) = self.label {
            let label_px = match self.size {
                HeroSpinnerSize::Sm => 14.0,
                HeroSpinnerSize::Md => 16.0,
                HeroSpinnerSize::Lg => 18.0,
            };
            root = root.child(
                div()
                    .text_size(px(label_px))
                    .text_color(label_color)
                    .child(label),
            );
        }
        root
    }
}

/// Paint the HeroUI default spinner arcs for cycle phase `t` (0..1 of
/// the 0.8s loop) into `bounds`. Shared with `CircularProgress`'s
/// indeterminate face (which insets the bounds by 1px to match the
/// determinate ring's outer edge).
pub(crate) fn paint_hero_spinner(
    window: &mut Window,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    border_px: f32,
    color: Hsla,
    t: f32,
) {
    let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let (cx, cy) = (ox + w * 0.5, oy + h * 0.5);

    // Both arcs are bottom-border-only quarters (45deg..135deg
    // in y-down polar coords), rotating with the element.
    let r = (w.min(h) * 0.5) - border_px * 0.5;
    let (head, trail) = spinner_angles(t);
    paint_spinner_arc(
        window,
        (cx, cy),
        r,
        border_px,
        color,
        head,
        std::f32::consts::FRAC_PI_2,
        trail,
        1.0,
    );
}

/// Unwrapped angles let a transitioning indicator keep the same leading tip.
pub(crate) fn spinner_angles(phase: f32) -> (f32, f32) {
    let turn = phase.floor();
    let head =
        135.0_f32.to_radians() + std::f32::consts::TAU * (turn + hero_css_ease(phase - turn));
    (head, 45.0_f32.to_radians() + std::f32::consts::TAU * phase)
}

pub(crate) fn paint_spinner_arc(
    window: &mut Window,
    (cx, cy): (f32, f32),
    r: f32,
    border_px: f32,
    color: Hsla,
    head: f32,
    sweep: f32,
    trail: f32,
    trail_alpha: f32,
) {
    use std::f32::consts::FRAC_PI_2;
    let at = |angle: f32| point(px(cx + r * angle.cos()), px(cy + r * angle.sin()));
    if trail_alpha > 0.0 {
        let count = ((FRAC_PI_2 * r / border_px) as usize).max(2);
        for i in 0..count {
            let pos = at(trail + FRAC_PI_2 * i as f32 / (count - 1) as f32);
            super::progress::paint_cap_circle(
                window,
                pos.x.into(),
                pos.y.into(),
                border_px * 0.5,
                color.opacity(0.75 * trail_alpha),
            );
        }
    }
    if sweep <= 0.001 {
        return;
    }
    let mut arc = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: border_px,
        line_cap: LineCap::Round,
        ..Default::default()
    }));
    // Split large sweeps so a complete turn never degenerates to one point.
    let segments = (sweep / FRAC_PI_2).ceil() as usize;
    arc.move_to(at(head - sweep));
    for i in 1..=segments {
        let angle = head - sweep * (1.0 - i as f32 / segments as f32);
        arc.arc_to(point(px(r), px(r)), px(0.0), false, true, at(angle));
    }
    if let Ok(path) = arc.build() {
        window.paint_path(path, color);
    }
}

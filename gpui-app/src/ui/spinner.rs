//! CompressO Spinner (`src/components/Spinner/index.tsx` + HeroUI `Spinner`).
//!
//! Smooth continuous 750ms rotating arc drawn via `PathBuilder::stroke` in `Sm` (20px),
//! `Md` (28px), and `Lg` (36px) sizes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use gpui_kit::{
    canvas, div, px, Animation, AnimationExt, ElementId, Hsla, IntoElement, ParentElement,
    RenderOnce, Styled, Window,
};

use super::progress::paint_arc;
use super::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpinnerSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl SpinnerSize {
    fn diameter_px(self) -> f32 {
        match self {
            Self::Xs => 14.0,
            Self::Sm => 20.0,
            Self::Md => 28.0,
            Self::Lg => 36.0,
        }
    }

    fn stroke_px(self) -> f32 {
        match self {
            Self::Xs => 1.8,
            Self::Sm => 2.2,
            Self::Md => 2.8,
            Self::Lg => 3.2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum SpinnerColor {
    #[default]
    Primary,
    Default,
    White,
    Danger,
}

impl SpinnerColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Default => tokens.muted_foreground(),
            Self::White => rgba(255, 255, 255, 1.0),
            Self::Danger => tokens.danger(),
        }
    }
}

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: SpinnerSize,
    color: SpinnerColor,
    custom_color: Option<Hsla>,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: SpinnerSize::Md,
            color: SpinnerColor::Primary,
            custom_color: None,
        }
    }

    pub fn size(mut self, size: SpinnerSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: SpinnerColor) -> Self {
        self.color = color;
        self
    }

    pub fn custom_color(mut self, color: Hsla) -> Self {
        self.custom_color = Some(color);
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let side = self.size.diameter_px();
        let stroke_w = self.size.stroke_px();
        let color = self.custom_color.unwrap_or_else(|| self.color.resolve(&tokens));

        div()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(750)).repeat(),
                move |el, delta| {
                    let start = -FRAC_PI_2 + delta * TAU;
                    el.child(
                        canvas(
                            |_b, _w, _cx| {},
                            move |bounds, (), window, _cx| {
                                let cx_p = f32::from(bounds.origin.x)
                                    + f32::from(bounds.size.width) * 0.5;
                                let cy_p = f32::from(bounds.origin.y)
                                    + f32::from(bounds.size.height) * 0.5;
                                let r = (f32::from(bounds.size.width)
                                    .min(f32::from(bounds.size.height))
                                    * 0.5)
                                    - stroke_w * 0.5
                                    - 1.0;
                                // HeroUI spinner: primary arc sweeping ~145 deg
                                paint_arc(
                                    window,
                                    cx_p,
                                    cy_p,
                                    r,
                                    start,
                                    TAU * 0.40,
                                    stroke_w,
                                    color,
                                );
                            },
                        )
                        .size_full(),
                    )
                },
            )
    }
}

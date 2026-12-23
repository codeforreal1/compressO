//! CompressO DashedBorder (`src/components/DashedBorder/index.tsx`).
//!
//! Draws a crisp rounded-rectangle dashed outline (`dash_array: [6px, 5px]`, `1px` stroke)
//! inset by `1px` inside a `relative` parent via GPUI `PathBuilder::stroke`.

use std::f32::consts::FRAC_PI_2;

use gpui_kit::{
    canvas, point, px, IntoElement, PathBuilder, RenderOnce, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(IntoElement)]
pub struct DashedBorder {
    radius: f32,
    active: bool,
    dark_override: Option<bool>,
}

impl DashedBorder {
    pub fn new(radius: f32) -> Self {
        Self {
            radius,
            active: false,
            dark_override: None,
        }
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }
}

/// Appends a quarter-circle arc (clockwise) to `pb` from `start_rad` over `FRAC_PI_2`.
fn push_corner_arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, start_rad: f32) {
    let steps = 8usize;
    for i in 1..=steps {
        let a = start_rad + FRAC_PI_2 * (i as f32 / steps as f32);
        pb.line_to(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
    }
}

impl RenderOnce for DashedBorder {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_dark = self.dark_override.unwrap_or(tokens.dark);
        let stroke_color = if self.active {
            tokens.primary()
        } else if is_dark {
            rgba(255, 255, 255, 0.24)
        } else {
            rgba(113, 113, 122, 0.65)
        };
        let radius = self.radius;

        canvas(
            |_b, _w, _cx| {},
            move |bounds, (), window, _cx| {
                let x0 = f32::from(bounds.origin.x) + 1.0;
                let y0 = f32::from(bounds.origin.y) + 1.0;
                let w = (f32::from(bounds.size.width) - 2.0).max(0.0);
                let h = (f32::from(bounds.size.height) - 2.0).max(0.0);
                if w < 4.0 || h < 4.0 {
                    return;
                }
                let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
                let x1 = x0 + w;
                let y1 = y0 + h;

                let mut pb = PathBuilder::stroke(px(1.0)).dash_array(&[px(6.0), px(5.0)]);
                pb.move_to(point(px(x0 + r), px(y0)));
                pb.line_to(point(px(x1 - r), px(y0)));
                if r > 0.5 {
                    push_corner_arc(&mut pb, x1 - r, y0 + r, r, -FRAC_PI_2);
                }
                pb.line_to(point(px(x1), px(y1 - r)));
                if r > 0.5 {
                    push_corner_arc(&mut pb, x1 - r, y1 - r, r, 0.0);
                }
                pb.line_to(point(px(x0 + r), px(y1)));
                if r > 0.5 {
                    push_corner_arc(&mut pb, x0 + r, y1 - r, r, FRAC_PI_2);
                }
                pb.line_to(point(px(x0), px(y0 + r)));
                if r > 0.5 {
                    push_corner_arc(&mut pb, x0 + r, y0 + r, r, std::f32::consts::PI);
                }
                pb.close();

                if let Ok(path) = pb.build() {
                    window.paint_path(path, stroke_color);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

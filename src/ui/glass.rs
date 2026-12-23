//! Shared frosted-glass surfaces for GPUI controls.
use gpui_kit::{linear_color_stop, linear_gradient, px, Background, BoxShadow, Hsla};

use crate::ui::tokens::{blend_over_rgb, rgb, rgba, WHITE1, ZINC_900};

/// Computed paint bundle for a frosted-glass control surface.
#[derive(Clone)]
pub struct GlassStyle {
    pub background: Background,
    pub border: Hsla,
    pub shadows: Vec<BoxShadow>,
}

/// Raised controls and selected tabs.
pub fn glass_surface(dark: bool) -> GlassStyle {
    if dark {
        GlassStyle {
            background: linear_gradient(
                180.0,
                linear_color_stop(rgba(255, 255, 255, 0.20), 0.0),
                linear_color_stop(rgba(255, 255, 255, 0.10), 1.0),
            ),
            border: rgba(255, 255, 255, 0.20),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.25)).inset(),
                BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.25)).blur_radius(px(8.0)),
            ],
        }
    } else {
        GlassStyle {
            background: linear_gradient(
                180.0,
                linear_color_stop(rgba(255, 255, 255, 0.82), 0.0),
                linear_color_stop(rgba(255, 255, 255, 0.56), 1.0),
            ),
            border: glass_border(false),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.55)).inset(),
                BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08)).blur_radius(px(4.0)),
            ],
        }
    }
}

/// Hover state for raised controls.
pub fn glass_surface_hover(dark: bool) -> GlassStyle {
    if dark {
        GlassStyle {
            background: linear_gradient(
                180.0,
                linear_color_stop(rgba(255, 255, 255, 0.26), 0.0),
                linear_color_stop(rgba(255, 255, 255, 0.14), 1.0),
            ),
            border: rgba(255, 255, 255, 0.28),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.25)).inset(),
                BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.25)).blur_radius(px(8.0)),
            ],
        }
    } else {
        GlassStyle {
            background: linear_gradient(
                180.0,
                linear_color_stop(rgba(255, 255, 255, 0.92), 0.0),
                linear_color_stop(rgba(244, 244, 245, 0.72), 1.0),
            ),
            border: glass_border(false),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.55)).inset(),
                BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08)).blur_radius(px(4.0)),
            ],
        }
    }
}

/// `glassTint` from `src/utils/glass.ts` composited over a solid RGB color:
/// - `bg-gradient-to-b from-white/[0.18] to-transparent`
/// - `ring-1 ring-inset ring-white/20`
/// - `shadow-[inset_0_1px_0_rgba(255,255,255,0.3),0_2px_8px_rgba(0,0,0,0.2)]`
pub fn glass_tint(base_rgb: (u8, u8, u8)) -> GlassStyle {
    let top = blend_over_rgb(base_rgb, WHITE1, 0.18);
    let bottom = rgb(base_rgb.0, base_rgb.1, base_rgb.2);
    GlassStyle {
        background: linear_gradient(
            180.0,
            linear_color_stop(top, 0.0),
            linear_color_stop(bottom, 1.0),
        ),
        border: rgba(255, 255, 255, 0.20),
        shadows: vec![
            BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.30)).inset(),
            BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.14)).blur_radius(px(6.0)),
        ],
    }
}

/// Recessed controls inherit the underlying surface tint.
pub fn glass_track(dark: bool) -> (Hsla, Hsla) {
    if dark {
        (rgba(255, 255, 255, 0.03), rgba(255, 255, 255, 0.08))
    } else {
        (rgba(24, 24, 27, 0.04), rgba(24, 24, 27, 0.09))
    }
}

/// Hover state for recessed controls.
pub fn glass_track_hover(dark: bool) -> Hsla {
    if dark {
        rgba(255, 255, 255, 0.06)
    } else {
        rgba(24, 24, 27, 0.075)
    }
}

/// Shared edge for floating menus.
pub fn glass_border(dark: bool) -> Hsla {
    if dark {
        rgba(255, 255, 255, 0.10)
    } else {
        rgba(24, 24, 27, 0.09)
    }
}

/// `glassMenuItem` hover/focus wash from `src/utils/glass.ts`.
#[allow(dead_code)]
pub fn glass_menu_item_hover(dark: bool) -> Hsla {
    if dark {
        rgba(255, 255, 255, 0.05)
    } else {
        rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, 0.04)
    }
}

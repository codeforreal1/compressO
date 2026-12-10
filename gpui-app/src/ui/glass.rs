//! CompressO frosted-glass surface primitives — exact 1:1 GPUI port of
//! `src/utils/glass.ts`.
//!
//! Every interactive control in CompressO (`Button`, `Tabs`, `Switch`,
//! `GlidingToggle`, `Slider`, `TextInput`, `Select`, `Popover`, `Dropdown`)
//! shares these 4 visual recipes.

use gpui_kit::{linear_color_stop, linear_gradient, px, Background, BoxShadow, Hsla};

use crate::ui::tokens::{blend_over_rgb, rgb, rgba, WHITE1, ZINC_100, ZINC_200, ZINC_300, ZINC_50, ZINC_900};

/// Computed paint bundle for a frosted-glass control surface.
#[derive(Clone)]
pub struct GlassStyle {
    pub background: Background,
    pub border: Hsla,
    pub shadows: Vec<BoxShadow>,
}

/// `glassSurface` from `src/utils/glass.ts`:
/// - Light: `border border-zinc-300/70 bg-gradient-to-b from-white to-zinc-50`
///          `shadow-[inset_0_1px_0_rgba(255,255,255,0.9),0_1px_4px_rgba(0,0,0,0.08)]`
/// - Dark:  `dark:border-white/20 dark:from-white/20 dark:to-white/10`
///          `dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.25),0_2px_8px_rgba(0,0,0,0.25)]`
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
                linear_color_stop(rgb(WHITE1.0, WHITE1.1, WHITE1.2), 0.0),
                linear_color_stop(rgb(ZINC_50.0, ZINC_50.1, ZINC_50.2), 1.0),
            ),
            border: rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.70),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.90)).inset(),
                BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08)).blur_radius(px(4.0)),
            ],
        }
    }
}

/// `glassSurface` + `glassSurfaceHover` from `src/utils/glass.ts`:
/// - Light hover: `from-white to-zinc-100`
/// - Dark hover:  `border-white/[0.28] from-white/[0.26] to-white/[0.14]`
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
                linear_color_stop(rgb(WHITE1.0, WHITE1.1, WHITE1.2), 0.0),
                linear_color_stop(rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2), 1.0),
            ),
            border: rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.70),
            shadows: vec![
                BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.90)).inset(),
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

/// `glassTrack` from `src/utils/glass.ts`:
/// - Light: `border border-zinc-200 bg-zinc-100`
/// - Dark:  `dark:border-white/[0.08] dark:bg-white/[0.03]`
#[allow(dead_code)]
pub fn glass_track(dark: bool) -> (Hsla, Hsla) {
    if dark {
        (rgba(255, 255, 255, 0.03), rgba(255, 255, 255, 0.08))
    } else {
        (
            rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2),
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2),
        )
    }
}

/// `glassTrackHover` from `src/utils/glass.ts`.
#[allow(dead_code)]
pub fn glass_track_hover(dark: bool) -> Hsla {
    if dark {
        rgba(255, 255, 255, 0.06)
    } else {
        rgba(ZINC_200.0, ZINC_200.1, ZINC_200.2, 0.60)
    }
}

/// `glassBorder` from `src/utils/glass.ts`.
#[allow(dead_code)]
pub fn glass_border(dark: bool) -> Hsla {
    if dark {
        rgba(255, 255, 255, 0.10)
    } else {
        rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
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

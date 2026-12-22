#![allow(dead_code)]

//! CompressO design tokens: Light & Dark color scales, dynamic primary accent,
//! HeroUI semantic colors, corner radii, and spacing.
//!
//! Mirrors `src/global.css`, `tailwind.config.ts`, `src/hooks/usePrimaryColor.ts`,
//! and `@heroui/theme` semantic colors.

use gpui_kit::{App, Global, Hsla, SharedString};

/// Convert 8-bit RGB + alpha (0.0..=1.0) to GPUI `Hsla`.
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let d = max - min;
    let alpha = a.clamp(0.0, 1.0);
    if d == 0.0 {
        return gpui_kit::hsla(0.0, 0.0, l, alpha);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == rf {
        60.0 * (((gf - bf) / d) % 6.0)
    } else if max == gf {
        60.0 * ((bf - rf) / d + 2.0)
    } else {
        60.0 * ((rf - gf) / d + 4.0)
    };
    let h_norm = (if h < 0.0 { h + 360.0 } else { h }) / 360.0;
    gpui_kit::hsla(h_norm, s, l, alpha)
}

/// Convert opaque 8-bit RGB to GPUI `Hsla`.
pub fn rgb(r: u8, g: u8, b: u8) -> Hsla {
    rgba(r, g, b, 1.0)
}

/// Alpha-composite a translucent sRGB foreground `(fr, fg, fb, fa)` over an opaque
/// sRGB base `(br, bg, bb)` so single-pass GPUI linear gradients match stacked CSS
/// `bg-<color> bg-gradient-to-b from-white/[0.18] to-transparent` mathematically.
pub fn blend_over_rgb(base: (u8, u8, u8), fg: (u8, u8, u8), fg_alpha: f32) -> Hsla {
    let a = fg_alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let r = (f32::from(fg.0) * a + f32::from(base.0) * inv).round() as u8;
    let g = (f32::from(fg.1) * a + f32::from(base.1) * inv).round() as u8;
    let b = (f32::from(fg.2) * a + f32::from(base.2) * inv).round() as u8;
    rgb(r, g, b)
}

// ---------------------------------------------------------------------------
// Core Neutral Scales (Tailwind Zinc + CompressO black1/white1)
// ---------------------------------------------------------------------------

pub const BLACK1: (u8, u8, u8) = (0, 0, 0);
pub const WHITE1: (u8, u8, u8) = (255, 255, 255);
pub const DEFAULT_PRIMARY_RGB: (u8, u8, u8) = (255, 132, 0); // #FF8400

pub const ZINC_50: (u8, u8, u8) = (250, 250, 250);
pub const ZINC_100: (u8, u8, u8) = (244, 244, 245);
pub const ZINC_200: (u8, u8, u8) = (228, 228, 231);
pub const ZINC_300: (u8, u8, u8) = (212, 212, 216);
pub const ZINC_400: (u8, u8, u8) = (161, 161, 170);
pub const ZINC_500: (u8, u8, u8) = (113, 113, 122);
pub const ZINC_600: (u8, u8, u8) = (82, 82, 91);
pub const ZINC_700: (u8, u8, u8) = (63, 63, 70);
pub const ZINC_800: (u8, u8, u8) = (39, 39, 42);
pub const ZINC_900: (u8, u8, u8) = (24, 24, 27);
pub const ZINC_950: (u8, u8, u8) = (9, 9, 11);

// HeroUI semantic colors (@heroui/theme commonColors)
pub const DANGER_RGB: (u8, u8, u8) = (243, 18, 96); // #F31260 (HeroUI red-500)
pub const DANGER_LIGHT_TEXT_RGB: (u8, u8, u8) = (243, 18, 96);
pub const DANGER_DARK_TEXT_RGB: (u8, u8, u8) = (245, 65, 128); // #F54180

pub const SUCCESS_RGB: (u8, u8, u8) = (23, 201, 100); // #17C964 (HeroUI green-500)
pub const SUCCESS_LIGHT_TEXT_RGB: (u8, u8, u8) = (18, 161, 80); // #12A150 (HeroUI green-600)
pub const SUCCESS_DARK_TEXT_RGB: (u8, u8, u8) = (23, 201, 100);

pub const WARNING_RGB: (u8, u8, u8) = (245, 165, 36); // #F5A524 (HeroUI yellow-500)

// HeroUI foreground defaults
pub const FOREGROUND_LIGHT: (u8, u8, u8) = (17, 24, 28); // #11181C
pub const FOREGROUND_DARK: (u8, u8, u8) = (236, 237, 238); // #ECEDEE

// ---------------------------------------------------------------------------
// Corner Radii (HeroUI + Tailwind px values)
// ---------------------------------------------------------------------------

pub const RADIUS_SM: f32 = 8.0; // HeroUI rounded-small
pub const RADIUS_MD: f32 = 12.0; // HeroUI rounded-medium (Button default)
pub const RADIUS_LG: f32 = 14.0; // HeroUI rounded-large
pub const RADIUS_XL: f32 = 16.0;
pub const RADIUS_2XL: f32 = 24.0; // Dropzone rounded-3xl
pub const RADIUS_FULL: f32 = 9999.0;

// ---------------------------------------------------------------------------
// Dynamic Accent Color Global
// ---------------------------------------------------------------------------

/// Global user-customizable primary accent RGB (mirrors `--color-primary` in
/// `src/hooks/usePrimaryColor.ts`). Defaults to CompressO orange `255 132 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiAccent {
    pub rgb: (u8, u8, u8),
}

impl Default for UiAccent {
    fn default() -> Self {
        Self {
            rgb: DEFAULT_PRIMARY_RGB,
        }
    }
}

impl Global for UiAccent {}

impl UiAccent {
    pub fn current(cx: &App) -> (u8, u8, u8) {
        cx.try_global::<UiAccent>()
            .map(|a| a.rgb)
            .unwrap_or(DEFAULT_PRIMARY_RGB)
    }

    pub fn set(cx: &mut App, rgb: (u8, u8, u8)) {
        cx.set_global(UiAccent { rgb });
    }
}

/// Resolved palette snapshot for the current theme mode + accent color.
#[derive(Debug, Clone)]
pub struct ThemeTokens {
    pub dark: bool,
    pub primary_rgb: (u8, u8, u8),
    /// Settings deep-link flash: row title to highlight + generation
    /// (only set by the settings dialog render; empty everywhere else).
    pub flash_title: Option<SharedString>,
    pub flash_gen: u64,
}

impl ThemeTokens {
    pub fn from_cx(cx: &App) -> Self {
        let dark = gpui_kit::component::Theme::global(cx).mode.is_dark();
        let primary_rgb = UiAccent::current(cx);
        Self {
            dark,
            primary_rgb,
            flash_title: None,
            flash_gen: 0,
        }
    }

    pub fn new(dark: bool, primary_rgb: (u8, u8, u8)) -> Self {
        Self {
            dark,
            primary_rgb,
            flash_title: None,
            flash_gen: 0,
        }
    }

    pub fn canvas(&self) -> Hsla {
        if self.dark {
            rgb(BLACK1.0, BLACK1.1, BLACK1.2)
        } else {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        }
    }

    pub fn surface(&self) -> Hsla {
        if self.dark {
            rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
        } else {
            rgb(ZINC_50.0, ZINC_50.1, ZINC_50.2)
        }
    }

    pub fn foreground(&self) -> Hsla {
        if self.dark {
            rgb(FOREGROUND_DARK.0, FOREGROUND_DARK.1, FOREGROUND_DARK.2)
        } else {
            rgb(FOREGROUND_LIGHT.0, FOREGROUND_LIGHT.1, FOREGROUND_LIGHT.2)
        }
    }

    pub fn muted_foreground(&self) -> Hsla {
        if self.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
        }
    }

    /// Shared line color for dividers and outlines that meet them.
    pub fn divider(&self) -> Hsla {
        if self.dark {
            rgba(63, 63, 70, 0.50)
        } else {
            rgba(161, 161, 170, 0.30)
        }
    }

    pub fn border(&self) -> Hsla {
        if self.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        }
    }

    pub fn primary(&self) -> Hsla {
        let (r, g, b) = self.primary_rgb;
        rgb(r, g, b)
    }

    pub fn primary_alpha(&self, alpha: f32) -> Hsla {
        let (r, g, b) = self.primary_rgb;
        rgba(r, g, b, alpha)
    }

    pub fn danger(&self) -> Hsla {
        rgb(DANGER_RGB.0, DANGER_RGB.1, DANGER_RGB.2)
    }

    pub fn danger_alpha(&self, alpha: f32) -> Hsla {
        rgba(DANGER_RGB.0, DANGER_RGB.1, DANGER_RGB.2, alpha)
    }

    pub fn warning(&self) -> Hsla {
        rgb(245, 165, 36)
    }

    pub fn danger_flat_text(&self) -> Hsla {
        let c = if self.dark {
            DANGER_DARK_TEXT_RGB
        } else {
            DANGER_LIGHT_TEXT_RGB
        };
        rgb(c.0, c.1, c.2)
    }

    pub fn success(&self) -> Hsla {
        rgb(SUCCESS_RGB.0, SUCCESS_RGB.1, SUCCESS_RGB.2)
    }

    pub fn success_alpha(&self, alpha: f32) -> Hsla {
        rgba(SUCCESS_RGB.0, SUCCESS_RGB.1, SUCCESS_RGB.2, alpha)
    }

    pub fn success_flat_text(&self) -> Hsla {
        let c = if self.dark {
            SUCCESS_DARK_TEXT_RGB
        } else {
            SUCCESS_LIGHT_TEXT_RGB
        };
        rgb(c.0, c.1, c.2)
    }

    pub fn default_light_hover_bg(&self) -> Hsla {
        if self.dark {
            rgba(ZINC_700.0, ZINC_700.1, ZINC_700.2, 0.40)
        } else {
            rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.40)
        }
    }
}

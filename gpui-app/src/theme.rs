//! CompressO theme mapping for the GPUI spike (Milestone 3).
//!
//! Source of truth (read-only): `tailwind.config.ts` + `src/global.css`.
//!   --font-poppins: "Poppins", system-ui, … (bundled Poppins TTFs)
//!   --color-primary:   255 132 0    (orange — buttons, links, selection)
//!   --color-secondary: 255 106 231  (pink accent)
//!   --color-black1:    0 0 0        (dark background)
//!   --color-gray1:     194 194 194
//!   --color-white1:    255 255 255  (light background)
//! Dark surfaces in the React app: zinc-800 borders (`dark:border-zinc-800`),
//! zinc-900 raised surfaces (`dark:bg-zinc-900`); radii: rounded-xl panels
//! (12px), dropzone rounded-3xl (24px, DashedBorder radius=24).
//!
//! `apply()` maps these onto GPUI Kit `Theme` as far as the 0.13 API allows;
//! the exact field names are filled in from the local registry source after
//! the first fetch (see docs/gpui-migration/progress.md).

/// RGBA color as 0..=255 components (converted to gpui `Rgba`/`Hsla` at use).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn rgba(self, a: f32) -> (u8, u8, u8, u8) {
        (self.0, self.1, self.2, (a.clamp(0.0, 1.0) * 255.0) as u8)
    }
}

pub const PRIMARY: Rgb = Rgb(255, 132, 0); // --color-primary
pub const SECONDARY: Rgb = Rgb(255, 106, 231); // --color-secondary
pub const BLACK1: Rgb = Rgb(0, 0, 0); // --color-black1 (dark bg)
pub const GRAY1: Rgb = Rgb(194, 194, 194); // --color-gray1
pub const WHITE1: Rgb = Rgb(255, 255, 255); // --color-white1 (light bg)

/// Tailwind zinc dark surfaces used by MediaConfig/Card.
pub const ZINC_900: Rgb = Rgb(24, 24, 27);
pub const ZINC_800: Rgb = Rgb(39, 39, 42);
pub const ZINC_700: Rgb = Rgb(63, 63, 70);

/// Font stack from `--font-poppins` (GPUI resolves system fonts; Poppins is
/// bundled in the React app but not embedded in this spike — documented gap).
pub const FONT_FAMILY: &[&str] = &["Poppins", "Inter", "system-ui", "sans-serif"];

/// Corner radii (px): panels rounded-xl=12, dropzone rounded-3xl=24.
pub const RADIUS_PANEL: f32 = 12.0;
pub const RADIUS_DROPZONE: f32 = 24.0;
pub const RADIUS_CONTROL: f32 = 8.0;

/// Spacing (px) matching the React layout: p-6=24 outer, p-4=16 panels.
pub const PAD_OUTER: f32 = 24.0;
pub const PAD_PANEL: f32 = 16.0;
pub const GAP: f32 = 16.0;

/// RGB → gpui `Hsla` (via the free `hsla()` helper in gpui-pre color.rs).
fn hsla(c: Rgb) -> gpui_kit::Hsla {
    let (r, g, b) = (
        f32::from(c.0) / 255.0,
        f32::from(c.1) / 255.0,
        f32::from(c.2) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return gpui_kit::hsla(0.0, 0.0, l, 1.0);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    // gpui Hsla.h is 0..=1 (hsla() clamps), NOT degrees — divide by 360.
    gpui_kit::hsla((if h < 0.0 { h + 360.0 } else { h }) / 360.0, s, l, 1.0)
}

/// Apply the CompressO dark palette to GPUI Kit's global Theme.
///
/// API (gpui-component 0.13 `theme/mod.rs`): `Theme::update` is the write
/// path that keeps colors/tokens/base projection in sync. Its docs warn
/// that setting `mode` reloads that mode's registered theme (replacing
/// colors), so mode is switched in a FIRST update and colors edited in a
/// SECOND one.
///
/// Matched: primary/secondary accents, black1 dark background, zinc-800
/// borders, radius 8 (controls) / 12 (panels, radius_lg), Poppins font
/// family name. NOT matched (documented in progress.md Milestone 3):
/// HeroUI's full token scale (semantic tokens keep gpui-component
/// defaults), tinted-window native material, bundled Poppins embedding
/// (system font lookup only; falls back gracefully per Theme docs).
pub fn apply(cx: &mut gpui_kit::App) {
    use gpui_kit::component::ThemeMode;

    apply_mode(cx, ThemeMode::Dark);
}

/// Switch mode, then re-apply palette (mode reload replaces colors,
/// so colors must be re-applied after every mode switch).
pub fn apply_mode(cx: &mut gpui_kit::App, mode: gpui_kit::component::ThemeMode) {
    use gpui_kit::component::Theme;

    let dark = mode.is_dark();
    Theme::update(cx, |theme| {
        theme.mode = mode;
    });
    apply_colors(cx, dark);
}

static WINDOW_TINTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enables or disables transparent root background so native macOS/Windows vibrancy shines through.
pub fn set_window_tint(cx: &mut gpui_kit::App, dark: bool, tinted: bool) {
    WINDOW_TINTED.store(tinted, std::sync::atomic::Ordering::SeqCst);
    apply_colors(cx, dark);
}

/// Palette only (second update). Background/foreground/border/muted
/// flip with the mode; accents/radius/font are mode-independent.
pub fn apply_colors(cx: &mut gpui_kit::App, dark: bool) {
    use gpui_kit::component::Theme;

    let tinted = WINDOW_TINTED.load(std::sync::atomic::Ordering::SeqCst);
    Theme::update(cx, |theme| {
        theme.font_family = "Poppins".into();
        theme.radius = gpui_kit::px(RADIUS_CONTROL);
        theme.radius_lg = gpui_kit::px(RADIUS_PANEL);
        theme.colors.primary = hsla(PRIMARY);
        theme.colors.primary_hover = hsla(PRIMARY);
        theme.colors.primary_active = hsla(PRIMARY);
        theme.colors.button_primary = hsla(PRIMARY);
        theme.colors.button_primary_hover = hsla(PRIMARY);
        theme.colors.button_primary_active = hsla(PRIMARY);
        theme.colors.button_primary_foreground = hsla(BLACK1);
        if dark {
            theme.colors.background = if tinted {
                gpui_kit::transparent_black()
            } else {
                hsla(BLACK1)
            };
            theme.colors.foreground = hsla(WHITE1);
            theme.colors.border = hsla(ZINC_800);
            theme.colors.muted = hsla(ZINC_900);
            theme.colors.muted_foreground = hsla(GRAY1);
        } else {
            theme.colors.background = if tinted {
                gpui_kit::transparent_black()
            } else {
                hsla(WHITE1)
            };
            theme.colors.foreground = hsla(BLACK1);
            theme.colors.border = hsla(Rgb(228, 228, 231));
            theme.colors.muted = hsla(Rgb(244, 244, 245));
            theme.colors.muted_foreground = hsla(Rgb(113, 113, 122));
        }
    });
}

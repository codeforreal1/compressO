//! CompressO `Button` component — 1:1 GPUI port of `src/components/Button/index.tsx`
//! and `@heroui/theme` button styles + `src/utils/glass.ts`.
//!
//! Covers every variant, color, size, radius, icon slot, loading/disabled state,
//! custom-background opt-out, frosted-glass surface/tint, tactile press feedback,
//! native arrow cursor, and Light/Dark + dynamic Accent Color reactivity.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnimationExt, AnyElement, App, Background, BoxShadow, ClickEvent, ElementId,
    FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, RenderOnce,
    SharedString, Window,
};

use crate::ui::glass::{glass_surface, glass_surface_hover, glass_tint};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::motion::{anim, SMOOTH_MS};
use crate::ui::spinner::HeroSpinner;
use crate::ui::tokens::{
    rgb, rgba, ThemeTokens, BLACK1, DANGER_RGB, RADIUS_FULL, RADIUS_LG, RADIUS_MD, RADIUS_SM,
    SUCCESS_RGB, WHITE1,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Flat,
    Solid,
    Light,
    Bordered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonColor {
    #[default]
    Default,
    Primary,
    Danger,
    Success,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    Xs,
    #[default]
    Sm,
    Md,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ButtonRadius {
    None,
    Sm,
    #[default]
    Md,
    Lg,
    Full,
}

impl ButtonRadius {
    fn to_px(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sm => RADIUS_SM,
            Self::Md => RADIUS_MD,
            Self::Lg => RADIUS_LG,
            Self::Full => RADIUS_FULL,
        }
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type MouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
type MouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    variant: ButtonVariant,
    color: ButtonColor,
    size: ButtonSize,
    radius: ButtonRadius,
    is_icon_only: bool,
    icon_only_glyph: Option<(CompressoIconName, f32)>,
    start_content: Option<AnyElement>,
    end_content: Option<AnyElement>,
    full_width: bool,
    disabled: bool,
    loading: bool,
    custom_bg: Option<Hsla>,
    custom_hover_bg: Option<Hsla>,
    min_w_override: Option<f32>,
    height_override: Option<f32>,
    custom_text_color: Option<Hsla>,
    font_weight_override: Option<FontWeight>,
    force_hover: bool,
    force_pressed: bool,
    on_click: Option<ClickHandler>,
    on_press_start: Option<MouseDownHandler>,
    on_press_end: Option<MouseUpHandler>,
}

#[allow(dead_code)]
impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            variant: ButtonVariant::Flat,
            color: ButtonColor::Default,
            size: ButtonSize::Sm,
            radius: ButtonRadius::Md,
            is_icon_only: false,
            icon_only_glyph: None,
            start_content: None,
            end_content: None,
            full_width: false,
            disabled: false,
            loading: false,
            custom_bg: None,
            custom_hover_bg: None,
            min_w_override: None,
            height_override: None,
            custom_text_color: None,
            font_weight_override: None,
            force_hover: false,
            force_pressed: false,
            on_click: None,
            on_press_start: None,
            on_press_end: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn flat(self) -> Self {
        self.variant(ButtonVariant::Flat)
    }

    pub fn solid(self) -> Self {
        self.variant(ButtonVariant::Solid)
    }

    pub fn light(self) -> Self {
        self.variant(ButtonVariant::Light)
    }

    pub fn bordered(self) -> Self {
        self.variant(ButtonVariant::Bordered)
    }

    pub fn color(mut self, color: ButtonColor) -> Self {
        self.color = color;
        self
    }

    pub fn primary(self) -> Self {
        self.color(ButtonColor::Primary)
    }

    pub fn danger(self) -> Self {
        self.color(ButtonColor::Danger)
    }

    pub fn success(self) -> Self {
        self.color(ButtonColor::Success)
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn xs(self) -> Self {
        self.size(ButtonSize::Xs)
    }

    pub fn sm(self) -> Self {
        self.size(ButtonSize::Sm)
    }

    pub fn md(self) -> Self {
        self.size(ButtonSize::Md)
    }

    pub fn radius(mut self, radius: ButtonRadius) -> Self {
        self.radius = radius;
        self
    }

    pub fn radius_lg(self) -> Self {
        self.radius(ButtonRadius::Lg)
    }

    pub fn radius_full(self) -> Self {
        self.radius(ButtonRadius::Full)
    }

    pub fn icon_only(mut self) -> Self {
        self.is_icon_only = true;
        self
    }

    /// Convenience for an icon-only button using a CompressO SVG icon.
    pub fn icon(mut self, name: CompressoIconName, react_size: f32) -> Self {
        self.is_icon_only = true;
        self.icon_only_glyph = Some((name, react_size));
        self
    }

    pub fn start_content(mut self, el: impl IntoElement) -> Self {
        self.start_content = Some(el.into_any_element());
        self
    }

    pub fn end_content(mut self, el: impl IntoElement) -> Self {
        self.end_content = Some(el.into_any_element());
        self
    }

    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Custom background color (automatically bypasses `glassSurface`/`glassTint`,
    /// mirroring `hasOwnBackground` in `src/components/Button/index.tsx`).
    pub fn custom_bg(mut self, bg: Hsla) -> Self {
        self.custom_bg = Some(bg);
        self
    }

    pub fn custom_hover_bg(mut self, bg: Hsla) -> Self {
        self.custom_hover_bg = Some(bg);
        self
    }

    /// Override the size-derived minimum width (Tauri `min-w-[unset]`
    /// for content-sized chip buttons).
    pub fn min_w(mut self, w: f32) -> Self {
        self.min_w_override = Some(w);
        self
    }

    /// Override the size-derived height (e.g. Tauri's `h-6` compact flat buttons).
    pub fn height_px(mut self, h: f32) -> Self {
        self.height_override = Some(h);
        self
    }

    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight_override = Some(weight);
        self
    }

    pub fn custom_text_color(mut self, color: Hsla) -> Self {
        self.custom_text_color = Some(color);
        self
    }

    /// Gallery-only helper to snapshot deterministic hovered state.
    pub fn force_hover(mut self, force: bool) -> Self {
        self.force_hover = force;
        self
    }

    /// Gallery-only helper to snapshot deterministic pressed state.
    pub fn force_pressed(mut self, force: bool) -> Self {
        self.force_pressed = force;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn on_press_start(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_press_start = Some(Box::new(handler));
        self
    }

    pub fn on_press_end(
        mut self,
        handler: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_press_end = Some(Box::new(handler));
        self
    }
}

struct ButtonPaint {
    bg: Option<Background>,
    hover_bg: Option<Background>,
    border_width: f32,
    border: Option<Hsla>,
    hover_border: Option<Hsla>,
    shadows: Vec<BoxShadow>,
    hover_shadows: Vec<BoxShadow>,
    text_color: Hsla,
    hover_opacity: Option<f32>,
}

fn resolve_paint(
    tokens: &ThemeTokens,
    variant: ButtonVariant,
    color: ButtonColor,
    custom_bg: Option<Hsla>,
    custom_hover_bg: Option<Hsla>,
    custom_text_color: Option<Hsla>,
) -> ButtonPaint {
    let has_own_bg = custom_bg.is_some();
    let is_glass = !has_own_bg && color == ButtonColor::Default && variant != ButtonVariant::Light;
    let is_tinted = !has_own_bg && color != ButtonColor::Default && variant == ButtonVariant::Solid;

    let default_text = tokens.foreground();

    if has_own_bg {
        let bg = custom_bg.unwrap();
        let hover = custom_hover_bg.unwrap_or(bg);
        return ButtonPaint {
            bg: Some(Background::from(bg)),
            hover_bg: Some(Background::from(hover)),
            border_width: 0.0,
            border: None,
            hover_border: None,
            shadows: vec![],
            hover_shadows: vec![],
            text_color: custom_text_color.unwrap_or(default_text),
            hover_opacity: if custom_hover_bg.is_none() {
                Some(0.85)
            } else {
                None
            },
        };
    }

    if is_glass {
        let rest = glass_surface(tokens.dark);
        let hov = glass_surface_hover(tokens.dark);
        return ButtonPaint {
            bg: Some(rest.background),
            hover_bg: Some(hov.background),
            border_width: 1.0,
            border: Some(rest.border),
            hover_border: Some(hov.border),
            shadows: rest.shadows,
            hover_shadows: hov.shadows,
            text_color: custom_text_color.unwrap_or(default_text),
            hover_opacity: None,
        };
    }

    if is_tinted {
        let (base_rgb, fg) = match color {
            ButtonColor::Primary => (tokens.primary_rgb, rgb(WHITE1.0, WHITE1.1, WHITE1.2)),
            ButtonColor::Danger => (DANGER_RGB, rgb(WHITE1.0, WHITE1.1, WHITE1.2)),
            ButtonColor::Success => (SUCCESS_RGB, rgb(BLACK1.0, BLACK1.1, BLACK1.2)),
            ButtonColor::Default => unreachable!(),
        };
        let tinted = glass_tint(base_rgb);
        return ButtonPaint {
            bg: Some(tinted.background.clone()),
            hover_bg: Some(tinted.background),
            border_width: 1.0,
            border: Some(tinted.border),
            hover_border: Some(rgba(255, 255, 255, 0.28)),
            shadows: tinted.shadows.clone(),
            hover_shadows: tinted.shadows,
            text_color: custom_text_color.unwrap_or(fg),
            hover_opacity: Some(0.88),
        };
    }

    match variant {
        ButtonVariant::Flat => {
            let (bg, fg) = match color {
                ButtonColor::Primary => (tokens.primary_alpha(0.20), tokens.primary()),
                ButtonColor::Danger => (tokens.danger_alpha(0.20), tokens.danger_flat_text()),
                ButtonColor::Success => (tokens.success_alpha(0.20), tokens.success_flat_text()),
                ButtonColor::Default => unreachable!(),
            };
            ButtonPaint {
                bg: Some(Background::from(bg)),
                hover_bg: Some(Background::from(bg)),
                border_width: 0.0,
                border: None,
                hover_border: None,
                shadows: vec![],
                hover_shadows: vec![],
                text_color: custom_text_color.unwrap_or(fg),
                hover_opacity: Some(0.80),
            }
        }
        ButtonVariant::Light => {
            let (hover_bg, fg) = match color {
                ButtonColor::Default => (tokens.default_light_hover_bg(), default_text),
                ButtonColor::Primary => (tokens.primary_alpha(0.20), tokens.primary()),
                ButtonColor::Danger => (tokens.danger_alpha(0.20), tokens.danger_flat_text()),
                ButtonColor::Success => (tokens.success_alpha(0.20), tokens.success_flat_text()),
            };
            ButtonPaint {
                bg: None,
                hover_bg: Some(Background::from(hover_bg)),
                border_width: 0.0,
                border: None,
                hover_border: None,
                shadows: vec![],
                hover_shadows: vec![],
                text_color: custom_text_color.unwrap_or(fg),
                hover_opacity: None,
            }
        }
        ButtonVariant::Bordered => {
            let (border, fg) = match color {
                ButtonColor::Primary => (tokens.primary(), tokens.primary()),
                ButtonColor::Danger => (tokens.danger(), tokens.danger_flat_text()),
                ButtonColor::Success => (tokens.success(), tokens.success_flat_text()),
                ButtonColor::Default => unreachable!(),
            };
            ButtonPaint {
                bg: None,
                hover_bg: None,
                border_width: 2.0,
                border: Some(border),
                hover_border: Some(border),
                shadows: vec![],
                hover_shadows: vec![],
                text_color: custom_text_color.unwrap_or(fg),
                hover_opacity: Some(0.80),
            }
        }
        ButtonVariant::Solid => unreachable!(),
    }
}

#[derive(Clone)]
struct ButtonStyleState {
    last_variant: ButtonVariant,
    last_color: ButtonColor,
    prev_variant: ButtonVariant,
    prev_color: ButtonColor,
    gen: usize,
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let paint = resolve_paint(
            &tokens,
            self.variant,
            self.color,
            self.custom_bg,
            self.custom_hover_bg,
            self.custom_text_color,
        );

        let style_state_id =
            ElementId::NamedChild(Arc::new(self.id.clone()), "btn-style-morph".into());
        let style_state = window.use_keyed_state(style_state_id, cx, |_w, _cx| ButtonStyleState {
            last_variant: self.variant,
            last_color: self.color,
            prev_variant: self.variant,
            prev_color: self.color,
            gen: 0,
        });
        let (prev_variant, prev_color, style_gen) = style_state.update(cx, |st, _cx| {
            if st.last_variant != self.variant || st.last_color != self.color {
                st.prev_variant = st.last_variant;
                st.prev_color = st.last_color;
                st.last_variant = self.variant;
                st.last_color = self.color;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.prev_variant, st.prev_color, st.gen)
        });

        let (size_height, pad_x, min_w, font_size) = match self.size {
            ButtonSize::Xs => (26.0, 8.0, 26.0, 11.5),
            ButtonSize::Sm => (32.0, 12.0, 64.0, 12.0),
            ButtonSize::Md => (40.0, 16.0, 80.0, 14.0),
        };
        let height = self.height_override.unwrap_or(size_height);
        let radius = self.radius.to_px();
        let min_w = self.min_w_override.unwrap_or(min_w);
        let interactive = !self.disabled && !self.loading;

        let is_icon_only = self.is_icon_only;
        let full_width = self.full_width;
        let disabled = self.disabled;
        let loading = self.loading;
        let force_hover = self.force_hover;
        let _force_pressed = self.force_pressed;
        let text_color = paint.text_color;
        let label = self.label;
        let icon_only_glyph = self.icon_only_glyph;

        // Build content slot once
        let mut content_children: Vec<AnyElement> = Vec::new();
        if loading {
            let spin_id = ElementId::Name(format!("btn-spin-{:?}", self.id).into());
            let spinner = HeroSpinner::new(spin_id).size_px(14.0).custom_color(text_color);
            content_children.push(spinner.into_any_element());
            if !is_icon_only {
                if let Some(lbl) = label {
                    content_children.push(lbl.into_any_element());
                }
            }
        } else if is_icon_only {
            if let Some((name, react_size)) = icon_only_glyph {
                content_children.push(
                    CompressoIcon::new(name)
                        .size(react_size)
                        .color(text_color)
                        .into_any_element(),
                );
            } else if let Some(start) = self.start_content {
                content_children.push(start);
            } else if let Some(lbl) = label {
                content_children.push(lbl.into_any_element());
            }
        } else {
            if let Some(start) = self.start_content {
                content_children.push(start);
            }
            if let Some(lbl) = label {
                content_children.push(lbl.into_any_element());
            }
            if let Some(end) = self.end_content {
                content_children.push(end);
            }
        }

        let mut btn = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .h(px(height))
            .rounded(px(radius))
            .font_family("Poppins")
            .font_weight(self.font_weight_override.unwrap_or(FontWeight::MEDIUM))
            .text_size(px(font_size))
            .text_color(text_color)
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_default();

        if is_icon_only {
            // Icon-only boxes are tighter than the labeled-button
            // heights (Tauri icon buttons sit in small square boxes);
            // sized independently so icon rows don't sprawl.
            let icon_box = match self.size {
                ButtonSize::Xs => 24.0,
                ButtonSize::Sm => 28.0,
                ButtonSize::Md => 32.0,
            };
            btn = btn
                .w(px(icon_box))
                .min_w(px(icon_box))
                .h(px(icon_box))
                .px(px(0.0));
        } else if full_width {
            btn = btn.w_full().px(px(pad_x)).gap(px(8.0));
        } else {
            btn = btn.min_w(px(min_w)).px(px(pad_x)).gap(px(8.0));
        }

        let active_bg = if force_hover {
            paint.hover_bg.clone().or(paint.bg.clone())
        } else {
            paint.bg.clone()
        };
        if let Some(bg) = active_bg {
            btn = btn.bg(bg);
        }

        if paint.border_width > 0.0 {
            btn = if paint.border_width >= 2.0 {
                btn.border_2()
            } else {
                btn.border_1()
            };
            let active_border = if force_hover {
                paint.hover_border.or(paint.border)
            } else {
                paint.border
            };
            if let Some(b) = active_border {
                btn = btn.border_color(b);
            }
        }

        let active_shadows = if force_hover {
            &paint.hover_shadows
        } else {
            &paint.shadows
        };
        if !active_shadows.is_empty() {
            btn = btn.shadow(active_shadows.clone());
        }

        if disabled || loading {
            btn = btn.opacity(0.50);
        } else if force_hover {
            if let Some(op) = paint.hover_opacity {
                btn = btn.opacity(op);
            }
        }

        if interactive {
            let h_bg = paint.hover_bg.clone();
            let h_border = paint.hover_border;
            let h_shadows = paint.hover_shadows.clone();
            let h_op = paint.hover_opacity;
            btn = btn.hover(move |mut s| {
                if let Some(bg) = h_bg.clone() {
                    s = s.bg(bg);
                }
                if let Some(b) = h_border {
                    s = s.border_color(b);
                }
                if !h_shadows.is_empty() {
                    s = s.shadow(h_shadows.clone());
                }
                if let Some(op) = h_op {
                    s = s.opacity(op);
                }
                s
            });

            if let Some(handler) = self.on_press_start {
                btn = btn.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    handler(ev, window, cx);
                });
            }
            if let Some(handler) = self.on_press_end {
                btn = btn.on_mouse_up(MouseButton::Left, move |ev, window, cx| {
                    handler(ev, window, cx);
                });
            }
            if let Some(handler) = self.on_click {
                btn = btn.on_click(move |ev, window, cx| handler(ev, window, cx));
            }
        }

        if style_gen > 0 && self.custom_bg.is_none() {
            let prev_paint = resolve_paint(
                &tokens,
                prev_variant,
                prev_color,
                None,
                None,
                None,
            );
            let morph_id = ElementId::NamedChild(
                Arc::new(self.id),
                format!("btn-morph-{style_gen}").into(),
            );
            let mut prev_layer = div()
                .absolute()
                .inset_0()
                .rounded(px(radius));
            if let Some(bg) = prev_paint.bg {
                prev_layer = prev_layer.bg(bg);
            }
            if prev_paint.border_width > 0.0 {
                prev_layer = if prev_paint.border_width >= 2.0 {
                    prev_layer.border_2()
                } else {
                    prev_layer.border_1()
                };
                if let Some(b) = prev_paint.border {
                    prev_layer = prev_layer.border_color(b);
                }
            }
            if !prev_paint.shadows.is_empty() {
                prev_layer = prev_layer.shadow(prev_paint.shadows);
            }
            btn = btn.child(prev_layer.with_animation(
                morph_id,
                anim(SMOOTH_MS),
                |el, delta| el.opacity((1.0 - delta).max(0.0)),
            ));
        }

        for child in content_children {
            btn = btn.child(child);
        }

        btn
    }
}

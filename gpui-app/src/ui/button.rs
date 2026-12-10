//! CompressO `Button` component — 1:1 GPUI port of `src/components/Button/index.tsx`
//! and `@heroui/theme` button styles + `src/utils/glass.ts`.
//!
//! Covers every variant, color, size, radius, icon slot, loading/disabled state,
//! custom-background opt-out, frosted-glass surface/tint, tactile press feedback,
//! native arrow cursor, and Light/Dark + dynamic Accent Color reactivity.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, ease_out_quint, px, Animation, AnimationExt, AnyElement, App, Background,
    BoxShadow, ClickEvent, DispatchPhase, ElementId, FontWeight, Hsla, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, RenderOnce, SharedString, Window,
};

use crate::ui::glass::{glass_surface, glass_surface_hover, glass_tint};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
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
    Sm,
    #[default]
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

/// Tracks press state per button instance so the entire button box smoothly
/// scales inward (~0.97x) on press and springs back on release with zero layout shift.
struct ButtonPressState {
    pressed: bool,
    last_pressed: bool,
    from_p: f32,
    to_p: f32,
    anim_gen: usize,
}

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
    custom_text_color: Option<Hsla>,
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
            size: ButtonSize::Md,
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
            custom_text_color: None,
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

        let (height, pad_x, min_w, font_size) = match self.size {
            ButtonSize::Sm => (32.0, 12.0, 64.0, 12.0),
            ButtonSize::Md => (40.0, 16.0, 80.0, 14.0),
        };
        let radius = self.radius.to_px();
        let interactive = !self.disabled && !self.loading;

        let press_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "btn-press".into()),
            cx,
            |_w, _cx| ButtonPressState {
                pressed: false,
                last_pressed: false,
                from_p: 0.0,
                to_p: 0.0,
                anim_gen: 0,
            },
        );

        let (is_pressed, from_p, to_p, anim_gen) = press_entity.update(cx, |st, _cx| {
            let active = (st.pressed || self.force_pressed) && interactive;
            if active != st.last_pressed {
                st.from_p = if st.last_pressed { 1.0 } else { 0.0 };
                st.to_p = if active { 1.0 } else { 0.0 };
                st.last_pressed = active;
                st.anim_gen = st.anim_gen.wrapping_add(1);
            }
            (st.pressed, st.from_p, st.to_p, st.anim_gen)
        });

        let is_icon_only = self.is_icon_only;
        let full_width = self.full_width;
        let disabled = self.disabled;
        let loading = self.loading;
        let force_hover = self.force_hover;
        let text_color = paint.text_color;
        let label = self.label;
        let icon_only_glyph = self.icon_only_glyph;

        // Build content slot once (moved into inner button)
        let mut content_children: Vec<AnyElement> = Vec::new();
        if loading {
            let spinner = Spinner::new().xsmall().color(text_color);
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

        // Visual inner button box that contracts smoothly on all 4 sides when pressed
        let mut inner = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .font_family("Poppins")
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(font_size))
            .text_color(text_color)
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_default();

        if !is_icon_only {
            inner = inner.gap(px(8.0));
        }

        let active_bg = if force_hover {
            paint.hover_bg.clone().or(paint.bg.clone())
        } else {
            paint.bg.clone()
        };
        if let Some(bg) = active_bg {
            inner = inner.bg(bg);
        }

        if paint.border_width > 0.0 {
            inner = if paint.border_width >= 2.0 {
                inner.border_2()
            } else {
                inner.border_1()
            };
            let active_border = if force_hover {
                paint.hover_border.or(paint.border)
            } else {
                paint.border
            };
            if let Some(b) = active_border {
                inner = inner.border_color(b);
            }
        }

        let active_shadows = if force_hover {
            &paint.hover_shadows
        } else {
            &paint.shadows
        };
        if !active_shadows.is_empty() {
            inner = inner.shadow(active_shadows.clone());
        }

        if disabled || loading {
            inner = inner.opacity(0.50);
        } else if force_hover {
            if let Some(op) = paint.hover_opacity {
                inner = inner.opacity(op);
            }
        }

        if interactive {
            let h_bg = paint.hover_bg.clone();
            let h_border = paint.hover_border;
            let h_shadows = paint.hover_shadows.clone();
            let h_op = paint.hover_opacity;
            inner = inner.hover(move |mut s| {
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
        }

        for child in content_children {
            inner = inner.child(child);
        }

        // Apply animated all-4-sides micro-contraction (HeroUI `scale-[0.97]` feel)
        // while keeping the outer slot footprint 100% constant (zero sibling shift).
        let apply_press_geometry = move |el: gpui_kit::Div, p: f32| -> gpui_kit::Div {
            let dh = 2.0 * p;
            if is_icon_only {
                let side = height - dh;
                el.w(px(side)).h(px(side)).min_w(px(side)).px(px(0.0))
            } else if full_width {
                let inset_x = 3.0 * p;
                el.flex_1()
                    .mx(px(inset_x))
                    .h(px(height - dh))
                    .px(px(pad_x))
            } else {
                let inset_x = 1.5 * p;
                el.mx(px(inset_x))
                    .h(px(height - dh))
                    .min_w(px(min_w - 2.0 * inset_x))
                    .px(px((pad_x - inset_x).max(0.0)))
            }
        };

        let animated_inner = if anim_gen > 0 {
            let anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("btn-scale-{anim_gen}").into(),
            );
            let dur = if to_p > from_p {
                Duration::from_millis(110)
            } else {
                Duration::from_millis(140)
            };
            inner
                .with_animation(anim_id, Animation::new(dur).with_easing(ease_out_quint()), move |el, delta| {
                    let p = from_p + (to_p - from_p) * delta;
                    apply_press_geometry(el, p)
                })
                .into_any_element()
        } else {
            apply_press_geometry(inner, to_p).into_any_element()
        };

        // Fixed outer slot preserves exact resting layout box while inner button scales
        let mut outer = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .h(px(height))
            .cursor_default()
            .child(animated_inner);

        if is_icon_only {
            outer = outer.w(px(height)).min_w(px(height));
        } else if full_width {
            outer = outer.w_full();
        }

        if interactive {
            // Window-wide MouseUp release so releasing outside the button still springs it back
            if is_pressed {
                let st_release = press_entity.clone();
                outer = outer.child(
                    canvas(
                        |_bounds, _w, _cx| {},
                        move |_bounds, (), window, _cx| {
                            let st_up = st_release.clone();
                            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _w, cx| {
                                if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                    return;
                                }
                                if st_up.read(cx).pressed {
                                    st_up.update(cx, |s, cx| {
                                        s.pressed = false;
                                        cx.notify();
                                    });
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                );
            }

            let st_down = press_entity.clone();
            let user_press_start = self.on_press_start;
            outer = outer.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                st_down.update(cx, |s, cx| {
                    if !s.pressed {
                        s.pressed = true;
                        cx.notify();
                    }
                });
                if let Some(ref handler) = user_press_start {
                    handler(ev, window, cx);
                }
            });

            let st_up_local = press_entity.clone();
            let user_press_end = self.on_press_end;
            outer = outer.on_mouse_up(MouseButton::Left, move |ev, window, cx| {
                st_up_local.update(cx, |s, cx| {
                    if s.pressed {
                        s.pressed = false;
                        cx.notify();
                    }
                });
                if let Some(ref handler) = user_press_end {
                    handler(ev, window, cx);
                }
            });

            if let Some(handler) = self.on_click {
                outer = outer.on_click(move |ev, window, cx| handler(ev, window, cx));
            }
        }

        outer
    }
}

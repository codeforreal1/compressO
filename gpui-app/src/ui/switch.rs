//! CompressO `Switch` component — 1:1 GPUI port of `src/components/Switch/index.tsx`
//! and HeroUI `Switch` styles.
//!
//! Supports `Sm` (44×24px track, 20×16px thumb — default) and `Xs` (36×18px track,
//! 16×12px thumb — compact), frosted glass track with vertical sheen + inner ring,
//! dynamic `primary` accent fill when checked, glossy white thumb with drop shadow,
//! optional right-hand label, disabled state, and native macOS arrow cursor.

use gpui_kit::prelude::*;
use gpui_kit::{
    div, linear_color_stop, linear_gradient, px, App, BoxShadow, ElementId, FontWeight,
    IntoElement, RenderOnce, SharedString, Window,
};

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

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    size: SwitchSize,
    label: Option<SharedString>,
    disabled: bool,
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
            on_change: None,
        }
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);

        let (track_w, track_h, pad_x, thumb_w, thumb_h, travel, font_size, label_gap) =
            match self.size {
                SwitchSize::Sm => (44.0, 24.0, 3.0, 20.0, 16.0, 18.0, 14.0, 8.0),
                SwitchSize::Xs => (36.0, 18.0, 2.0, 16.0, 12.0, 16.0, 12.0, 6.0),
            };

        let track_bg = if self.checked {
            // Dynamic primary accent with frosted top sheen
            let sheen_alpha = if tokens.dark { 0.14 } else { 0.25 };
            let top = blend_over_rgb(tokens.primary_rgb, WHITE1, sheen_alpha);
            let bottom = tokens.primary();
            linear_gradient(
                180.0,
                linear_color_stop(top, 0.0),
                linear_color_stop(bottom, 1.0),
            )
        } else if tokens.dark {
            // dark:bg-white/[0.06] + from-white/[0.14] to-white/[0.04]
            linear_gradient(
                180.0,
                linear_color_stop(rgba(255, 255, 255, 0.18), 0.0),
                linear_color_stop(rgba(255, 255, 255, 0.08), 1.0),
            )
        } else {
            // bg-zinc-200 + from-white/50 to-transparent
            linear_gradient(
                180.0,
                linear_color_stop(blend_over_rgb(ZINC_200, WHITE1, 0.50), 0.0),
                linear_color_stop(rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2), 1.0),
            )
        };

        let ring_color = if self.checked {
            rgba(255, 255, 255, 0.18)
        } else if tokens.dark {
            rgba(255, 255, 255, 0.15)
        } else {
            rgba(ZINC_300.0, ZINC_300.1, ZINC_300.2, 0.60)
        };

        let track_shadows = vec![
            BoxShadow::new(px(0.0), px(0.0), ring_color)
                .spread_radius(px(1.0))
                .inset(),
            BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.15)).inset(),
        ];

        let thumb_shadows = vec![
            BoxShadow::new(px(0.0), px(1.0), rgba(255, 255, 255, 0.90)).inset(),
            BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.30)).blur_radius(px(3.0)),
        ];

        let thumb = div()
            .w(px(thumb_w))
            .h(px(thumb_h))
            .rounded(px(thumb_h * 0.5))
            .bg(rgb(WHITE1.0, WHITE1.1, WHITE1.2))
            .shadow(thumb_shadows)
            .ml(px(if self.checked { travel } else { 0.0 }));

        let track = div()
            .flex()
            .flex_row()
            .items_center()
            .w(px(track_w))
            .h(px(track_h))
            .px(px(pad_x))
            .rounded(px(track_h * 0.5))
            .bg(track_bg)
            .shadow(track_shadows)
            .flex_shrink_0()
            .child(thumb);

        let mut root = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(label_gap))
            .cursor_default()
            .child(track);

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

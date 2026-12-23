//! CompressO AlertDialog (`src/ui/Dialogs/AlertDialog.tsx`).
//!
//! Centered warning/error dialog card (`max_w(320px)`, `rounded-[16px]`, `bg-zinc-100 dark:bg-zinc-900`)
//! with icon, title, description, divider, and full-width action buttons.

use gpui_kit::{
    div, px, AnyElement, BoxShadow, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::divider::Divider;
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, ZINC_100, ZINC_400, ZINC_700, ZINC_900};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum AlertType {
    #[default]
    Warning,
    Error,
}

/// The AlertDialog card surface — can be rendered inline (gallery preview) or inside `Modal`.
#[derive(IntoElement)]
pub struct AlertDialogCard {
    blur: Option<bool>,
    alert_type: AlertType,
    title: SharedString,
    description: SharedString,
    max_width: f32,
    extra_body: Option<AnyElement>,
    footer_actions: Vec<AnyElement>,
}

impl AlertDialogCard {
    pub fn new(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            blur: None,
            alert_type: AlertType::Warning,
            title: title.into(),
            description: description.into(),
            max_width: 320.0,
            extra_body: None,
            footer_actions: Vec::new(),
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn alert_type(mut self, alert_type: AlertType) -> Self {
        self.alert_type = alert_type;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    pub fn extra(mut self, el: impl IntoElement) -> Self {
        self.extra_body = Some(el.into_any_element());
        self
    }

    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.footer_actions.push(button.into_any_element());
        self
    }
}

impl RenderOnce for AlertDialogCard {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let bg = if tokens.dark {
            rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
        } else {
            rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2)
        };
        let border = if tokens.dark {
            rgba(255, 255, 255, 0.10)
        } else {
            rgba(0, 0, 0, 0.06)
        };
        let desc_color = if tokens.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        };
        let shadow = if tokens.dark {
            vec![BoxShadow::new(px(0.0), px(10.0), rgba(0, 0, 0, 0.45)).blur_radius(px(24.0))]
        } else {
            vec![BoxShadow::new(px(0.0), px(8.0), rgba(0, 0, 0, 0.12)).blur_radius(px(20.0))]
        };

        let (icon_name, icon_color) = match self.alert_type {
            AlertType::Warning => (CompressoIconName::Warning, rgb(234, 179, 8)), // yellow-500
            AlertType::Error => (CompressoIconName::Error, rgb(239, 68, 68)),     // red-500
        };

        let footer_count = self.footer_actions.len().max(1) as u16;

        let radius = super::BackdropBlur::overlay_radius(cx, self.blur);
        let mut card = super::BackdropBlur::dialog_background(div(), bg, radius, tokens.dark)
            .w_full()
            .max_w(px(self.max_width))
            .rounded(px(16.0))
            .border_1()
            .border_color(border)
            .shadow(shadow)
            .overflow_hidden()
            .pb(px(8.0))
            .flex()
            .flex_col()
            .font_family("Poppins")
            .child(
                div()
                    .w_full()
                    .pt(px(20.0))
                    .pb(px(4.0))
                    .px(px(16.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(CompressoIcon::new(icon_name).size(56.0).color(icon_color))
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.foreground())
                            .text_center()
                            .child(self.title),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px(px(24.0))
                    .mt(px(4.0))
                    .text_size(px(12.0))
                    .text_color(desc_color)
                    .text_center()
                    .child(self.description),
            );
        if let Some(extra) = self.extra_body {
            card = card.child(div().w_full().px(px(20.0)).mt(px(12.0)).child(extra));
        }
        card.child(div().my(px(14.0)).child(Divider::horizontal()))
            .child(
                div()
                    .w_full()
                    .px(px(20.0))
                    .py(px(4.0))
                    .grid()
                    .grid_cols(footer_count)
                    .gap(px(8.0))
                    .children(self.footer_actions),
            )
    }
}

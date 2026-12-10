//! CompressO Toast pills (`src/components/Toast/index.tsx` + Sonner `richColors`).
//!
//! Matches CompressO's bottom-center rounded pill toasts (`rounded-[3rem] px-4 py-2`).

use gpui_kit::{
    div, px, BoxShadow, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
};

use super::icons::{CompressoIcon, CompressoIconName};
use super::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_800, ZINC_900};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastVariant {
    #[default]
    Default,
    Success,
    Error,
    Warning,
    Info,
}

#[derive(IntoElement)]
pub struct Toast {
    message: SharedString,
    variant: ToastVariant,
}

impl Toast {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            variant: ToastVariant::Default,
        }
    }

    pub fn variant(mut self, variant: ToastVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn success(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Success)
    }

    pub fn error(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Error)
    }

    pub fn warning(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Warning)
    }

    pub fn info(message: impl Into<SharedString>) -> Self {
        Self::new(message).variant(ToastVariant::Info)
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (bg, border, text_color, icon) = match (self.variant, tokens.dark) {
            (ToastVariant::Default, false) => (
                rgb(WHITE1.0, WHITE1.1, WHITE1.2),
                rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2),
                tokens.foreground(),
                None,
            ),
            (ToastVariant::Default, true) => (
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2),
                rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2),
                tokens.foreground(),
                None,
            ),
            (ToastVariant::Success, false) => (
                rgb(0xec, 0xfd, 0xf3),
                rgb(0xbb, 0xf7, 0xd0),
                rgb(0x15, 0x80, 0x3d),
                Some(CompressoIconName::Tick),
            ),
            (ToastVariant::Success, true) => (
                rgb(0x05, 0x2e, 0x16),
                rgb(0x14, 0x53, 0x2d),
                rgb(0x86, 0xef, 0xac),
                Some(CompressoIconName::Tick),
            ),
            (ToastVariant::Error, false) => (
                rgb(0xfe, 0xf2, 0xf2),
                rgb(0xfe, 0xca, 0xca),
                rgb(0xb9, 0x1c, 0x1c),
                Some(CompressoIconName::Error),
            ),
            (ToastVariant::Error, true) => (
                rgb(0x45, 0x0a, 0x0a),
                rgb(0x7f, 0x1d, 0x1d),
                rgb(0xfc, 0xa5, 0xa5),
                Some(CompressoIconName::Error),
            ),
            (ToastVariant::Warning, false) => (
                rgb(0xff, 0xfb, 0xeb),
                rgb(0xfd, 0xe6, 0x8a),
                rgb(0xb4, 0x53, 0x09),
                Some(CompressoIconName::Warning),
            ),
            (ToastVariant::Warning, true) => (
                rgb(0x45, 0x1a, 0x03),
                rgb(0x78, 0x35, 0x0f),
                rgb(0xfc, 0xd3, 0x4d),
                Some(CompressoIconName::Warning),
            ),
            (ToastVariant::Info, false) => (
                rgb(0xef, 0xf6, 0xff),
                rgb(0xbf, 0xdb, 0xfe),
                rgb(0x1d, 0x4e, 0xd8),
                Some(CompressoIconName::Info),
            ),
            (ToastVariant::Info, true) => (
                rgb(0x17, 0x25, 0x54),
                rgb(0x1e, 0x3a, 0x8a),
                rgb(0x93, 0xc5, 0xfd),
                Some(CompressoIconName::Info),
            ),
        };

        let shadow = if tokens.dark {
            vec![BoxShadow::new(px(0.0), px(2.0), rgba(0, 0, 0, 0.35)).blur_radius(px(8.0))]
        } else {
            vec![BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.06)).blur_radius(px(4.0))]
        };

        let mut pill = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .px(px(16.0))
            .py(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow(shadow)
            .font_family("Poppins")
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_color);

        if let Some(icon_name) = icon {
            pill = pill.child(CompressoIcon::new(icon_name).size(14.0).color(text_color));
        }

        pill.child(self.message)
    }
}

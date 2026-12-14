//! CompressO ShortcutHint (`src/components/ShortcutHint/index.tsx`).
//!
//! Compact inline `Kbd` chip (`bg-black/15 dark:bg-white/15`, `rounded-[6px]`,
//! `px(6px) py(2px)`, `text_size(11px)`), typically shown inside primary/flat buttons.

use gpui_kit::{
    div, px, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(IntoElement)]
pub struct ShortcutHint {
    keys: SharedString,
    visible: bool,
    text_color: Option<Hsla>,
}

impl ShortcutHint {
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            visible: true,
            text_color: None,
        }
    }

    #[allow(dead_code)]
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn text_color(mut self, color: Hsla) -> Self {
        self.text_color = Some(color);
        self
    }
}

impl RenderOnce for ShortcutHint {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        let tokens = ThemeTokens::from_cx(cx);
        let bg = if tokens.dark {
            rgba(255, 255, 255, 0.15)
        } else {
            rgba(0, 0, 0, 0.12)
        };
        let fg = self.text_color.unwrap_or_else(|| tokens.foreground());

        div()
            .ml(px(2.0))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(6.0))
            .bg(bg)
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins")
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .child(self.keys)
            .into_any_element()
    }
}

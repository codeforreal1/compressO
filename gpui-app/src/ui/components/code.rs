//! CompressO Inline Code (`src/components/Code/index.tsx` + HeroUI `Code`).
//!
//! Monospace inline badge with HeroUI semantic tints (`Default`, `Primary`, `Success`,
//! `Warning`, `Danger`).

use gpui_kit::{div, px, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum CodeColor {
    #[default]
    Default,
    Primary,
    Success,
    Warning,
    Danger,
}

#[derive(IntoElement)]
pub struct Code {
    text: SharedString,
    color: CodeColor,
}

impl Code {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            color: CodeColor::Default,
        }
    }

    pub fn color(mut self, color: CodeColor) -> Self {
        self.color = color;
        self
    }
}

impl RenderOnce for Code {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (bg, fg) = match self.color {
            CodeColor::Default => (
                if tokens.dark {
                    rgba(63, 63, 70, 0.45)
                } else {
                    rgba(212, 212, 216, 0.45)
                },
                tokens.foreground(),
            ),
            CodeColor::Primary => (tokens.primary_alpha(0.20), tokens.primary()),
            CodeColor::Success => (tokens.success_alpha(0.20), tokens.success_flat_text()),
            CodeColor::Warning => (rgba(245, 165, 36, 0.20), tokens.warning()),
            CodeColor::Danger => (tokens.danger_alpha(0.20), tokens.danger_flat_text()),
        };

        div()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .bg(bg)
            .font_family("Menlo")
            .text_size(px(12.0))
            .text_color(fg)
            .child(self.text)
    }
}

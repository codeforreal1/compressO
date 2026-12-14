//! CompressO TextArea (`src/components/TextArea/index.tsx` + HeroUI `Textarea size="sm"`).
//!
//! Wraps `gpui_kit::component::input::Input` (multiline `InputState`) with `.appearance(false)`
//! inside CompressO's soft surface shell (`rounded-[10px]`, outside `12px` label, `min_h(76px)`).

use gpui_kit::component::input::{Textarea as KitTextarea, TextareaState};
use gpui_kit::{
    div, px, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(IntoElement)]
pub struct TextArea {
    state: Entity<TextareaState>,
    label: Option<SharedString>,
    min_height: f32,
    height: Option<f32>,
    monospace: bool,
    disabled: bool,
}

impl TextArea {
    pub fn new(state: Entity<TextareaState>) -> Self {
        Self {
            state,
            label: None,
            min_height: 76.0,
            height: None,
            monospace: false,
            disabled: false,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[allow(dead_code)]
    pub fn min_height(mut self, px_h: f32) -> Self {
        self.min_height = px_h;
        self
    }

    pub fn height(mut self, px_h: f32) -> Self {
        self.height = Some(px_h);
        self
    }

    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for TextArea {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let bg = if tokens.dark {
            rgba(39, 39, 42, 0.85) // zinc-800/85
        } else {
            rgba(228, 228, 231, 0.70) // steady soft gray (no hover/scroll flash)
        };

        let mut root = div().w_full().flex().flex_col().font_family("Poppins");

        if let Some(lbl) = self.label {
            root = root.child(
                div()
                    .mb(px(6.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(tokens.foreground())
                    .child(lbl),
            );
        }

        let mut inner = KitTextarea::new(&self.state)
            .w_full()
            .appearance(false)
            .bordered(false)
            .disabled(self.disabled);
        if let Some(h) = self.height {
            inner = inner.h(px(h));
        }
        if self.monospace {
            inner = inner.font_family("Menlo").text_size(px(12.0));
        }

        let mut shell = div()
            .w_full()
            .min_h(px(self.min_height))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(10.0))
            .bg(bg)
            .text_size(px(if self.monospace { 12.0 } else { 13.0 }))
            .text_color(tokens.foreground())
            .child(inner);

        if self.disabled {
            shell = shell.opacity(0.50);
        }

        root.child(shell)
    }
}

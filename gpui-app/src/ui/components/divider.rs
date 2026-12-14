//! CompressO Divider (`src/components/Divider/index.tsx`).
//!
//! Exact token parity: `bg-zinc-400/30 dark:bg-zinc-700/50`.

use gpui_kit::{div, px, IntoElement, RenderOnce, Styled, Window};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DividerOrientation {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(IntoElement)]
pub struct Divider {
    orientation: DividerOrientation,
    length: Option<f32>,
}

impl Divider {
    pub fn horizontal() -> Self {
        Self {
            orientation: DividerOrientation::Horizontal,
            length: None,
        }
    }

    pub fn vertical() -> Self {
        Self {
            orientation: DividerOrientation::Vertical,
            length: None,
        }
    }

    pub fn length(mut self, px_len: f32) -> Self {
        self.length = Some(px_len);
        self
    }
}

impl RenderOnce for Divider {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        // bg-zinc-400/30 dark:bg-zinc-700/50
        let color = if tokens.dark {
            rgba(63, 63, 70, 0.50)
        } else {
            rgba(161, 161, 170, 0.30)
        };

        match self.orientation {
            DividerOrientation::Horizontal => {
                let mut el = div().h(px(1.0)).flex_shrink_0().bg(color);
                if let Some(len) = self.length {
                    el = el.w(px(len));
                } else {
                    el = el.w_full();
                }
                el
            }
            DividerOrientation::Vertical => {
                let mut el = div().w(px(1.0)).flex_shrink_0().bg(color);
                if let Some(len) = self.length {
                    el = el.h(px(len));
                } else {
                    el = el.h_full();
                }
                el
            }
        }
    }
}

//! CompressO Card (`src/components/Card/index.tsx` + HeroUI `Card`).
//!
//! Supports:
//! - Elevated HeroUI `Card` (default): `rounded-[14px]`, white / `zinc-900` surface, soft drop shadow
//! - Flat settings `Card` (`.flat()`): shadow-none, `1px` light border (`zinc-200`), borderless in dark
//! - `CardBody` (`p(12px)`) and `CardFooter` (`px(12px) py(8px)`) helpers

use gpui_kit::{
    div, px, AnyElement, BoxShadow, IntoElement, ParentElement, RenderOnce, Styled, Window,
};

use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_900};

#[derive(IntoElement)]
pub struct Card {
    flat: bool,
    children: Vec<AnyElement>,
}

impl Card {
    pub fn new() -> Self {
        Self {
            flat: false,
            children: Vec::new(),
        }
    }

    /// Flat settings-panel style: `shadow-none border-1 dark:border-none`.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        for c in children {
            self.children.push(c.into_any_element());
        }
        self
    }
}

impl RenderOnce for Card {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let bg = if tokens.dark {
            rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
        } else {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        };

        let mut el = div()
            .w_full()
            .rounded(px(14.0))
            .bg(bg)
            .overflow_hidden()
            .flex()
            .flex_col()
            .font_family("Poppins")
            .text_color(tokens.foreground());

        if self.flat {
            if !tokens.dark {
                el = el
                    .border_1()
                    .border_color(rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2));
            }
        } else if tokens.dark {
            el = el
                .border_1()
                .border_color(rgba(255, 255, 255, 0.06))
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.35)).blur_radius(px(14.0)),
                ]);
        } else {
            el = el
                .border_1()
                .border_color(rgba(0, 0, 0, 0.04))
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.08)).blur_radius(px(14.0)),
                    BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.04)).blur_radius(px(3.0)),
                ]);
        }

        el.children(self.children)
    }
}

#[derive(IntoElement)]
pub struct CardBody {
    children: Vec<AnyElement>,
}

impl CardBody {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for CardBody {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        div()
            .w_full()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(self.children)
    }
}

#[derive(IntoElement)]
pub struct CardFooter {
    children: Vec<AnyElement>,
}

impl CardFooter {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for CardFooter {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        div()
            .w_full()
            .px(px(12.0))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .children(self.children)
    }
}

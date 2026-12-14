//! CompressO ScrollShadow (`src/components/ScrollShadow/index.tsx`).
//!
//! Vertical scroll container with a smooth bottom fade edge mask matching the canvas color.

use gpui_kit::{
    div, linear_color_stop, linear_gradient, px, AnyElement, ElementId, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, StatefulInteractiveElement, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(IntoElement)]
pub struct ScrollShadow {
    id: ElementId,
    height: Option<f32>,
    fade_height: f32,
    children: Vec<AnyElement>,
}

impl ScrollShadow {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            height: None,
            fade_height: 28.0,
            children: Vec::new(),
        }
    }

    pub fn height(mut self, px_h: f32) -> Self {
        self.height = Some(px_h);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for ScrollShadow {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (fade_0, fade_1) = if tokens.dark {
            (rgba(0, 0, 0, 0.0), rgba(0, 0, 0, 0.92))
        } else {
            (rgba(255, 255, 255, 0.0), rgba(255, 255, 255, 0.92))
        };

        let mut scroller = div()
            .id(self.id)
            .w_full()
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(self.children);

        if let Some(h) = self.height {
            scroller = scroller.h(px(h));
        }

        let mut wrapper = div()
            .relative()
            .w_full()
            .overflow_hidden()
            .child(scroller)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(self.fade_height))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(fade_0, 0.0),
                        linear_color_stop(fade_1, 1.0),
                    )),
            );

        if let Some(h) = self.height {
            wrapper = wrapper.h(px(h));
        }

        wrapper
    }
}

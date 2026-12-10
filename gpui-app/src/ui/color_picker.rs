//! CompressO ColorPicker (`src/components/ColorPicker/index.tsx`).
//!
//! 32×32px `rounded-[12px]` swatch button (`border-2 border-zinc-200 dark:border-zinc-700`)
//! opening a `Popover` with curated accent presets, RGB readout, and Reset button.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    div, px, BoxShadow, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    StatefulInteractiveElement, Styled, Window,
};

use super::button::{Button, ButtonColor, ButtonSize, ButtonVariant};
use super::popover::Popover;
use super::tokens::{rgb, rgba, ThemeTokens, DEFAULT_PRIMARY_RGB, ZINC_200, ZINC_700};

const PRESET_SWATCHES: &[(u8, u8, u8)] = &[
    (255, 132, 0),   // CompressO Orange (default)
    (127, 70, 226),  // Purple
    (0, 111, 238),   // Blue
    (23, 201, 100),  // Green
    (243, 18, 96),   // Rose
    (245, 165, 36),  // Amber
    (6, 182, 212),   // Cyan
    (236, 72, 153),  // Pink
];

#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    color: (u8, u8, u8),
    default_color: (u8, u8, u8),
    on_change: Option<Rc<dyn Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App)>>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, color: (u8, u8, u8)) -> Self {
        Self {
            id: id.into(),
            color,
            default_color: DEFAULT_PRIMARY_RGB,
            on_change: None,
        }
    }

    #[allow(dead_code)]
    pub fn default_color(mut self, color: (u8, u8, u8)) -> Self {
        self.default_color = color;
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ColorPicker {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (r, g, b) = self.color;
        let border = if tokens.dark {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };

        let swatch = div()
            .w(px(32.0))
            .h(px(32.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(border)
            .bg(rgb(r, g, b))
            .shadow(vec![BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08)).blur_radius(px(3.0))])
            .cursor_default();

        let mut grid = div().w_full().grid().grid_cols(4).gap(px(8.0));
        for (idx, &(sr, sg, sb)) in PRESET_SWATCHES.iter().enumerate() {
            let selected = (sr, sg, sb) == self.color;
            let cb = self.on_change.clone();
            let mut dot = div()
                .id(ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("sw-{idx}").into(),
                ))
                .w(px(32.0))
                .h(px(32.0))
                .rounded(px(10.0))
                .bg(rgb(sr, sg, sb))
                .cursor_default();
            if selected {
                dot = dot.border_2().border_color(tokens.foreground());
            }
            if let Some(f) = cb {
                dot = dot.on_click(move |_ev, w, cx| f((sr, sg, sb), w, cx));
            }
            grid = grid.child(dot);
        }

        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(grid)
            .child(
                div()
                    .w_full()
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(border)
                    .text_size(px(12.0))
                    .text_color(tokens.foreground())
                    .text_center()
                    .child(format!("rgb({r}, {g}, {b})")),
            );

        if self.color != self.default_color {
            let def = self.default_color;
            let cb = self.on_change.clone();
            let mut reset = Button::new(ElementId::NamedChild(
                Arc::new(self.id.clone()),
                "reset".into(),
            ))
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Solid)
            .color(ButtonColor::Danger)
            .full_width()
            .label("Reset");
            if let Some(f) = cb {
                reset = reset.on_click(move |_ev, w, cx| f(def, w, cx));
            }
            panel = panel.child(reset);
        }

        Popover::new(self.id, swatch, panel).width(184.0)
    }
}

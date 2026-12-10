//! GPUI `Slider` gallery section — exact 1:1 match to `src/dev/sections/SliderSection.tsx`.

use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, FontWeight};

use crate::gallery::{section_card, ComponentGalleryView};
use crate::ui::tokens::ThemeTokens;
use crate::ui::{Slider, SliderMark};

pub struct SliderGalleryState {
    pub quality: f64,
    pub speed: f64,
    pub rotation_pos: f64,
    pub rotation_neg: f64,
}

impl Default for SliderGalleryState {
    fn default() -> Self {
        Self {
            quality: 50.0,
            speed: 1.5,
            rotation_pos: 20.0,
            rotation_neg: -15.0,
        }
    }
}

pub fn render_section(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let theme_label = if tokens.dark { "dark" } else { "light" };
    let st = &view.slider_state;

    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.0))
                        .child(format!("CompressO Slider — GPUI ({theme_label})")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(tokens.muted_foreground())
                        .child("GPUI ui::Slider + glass"),
                ),
        )
        // Row 1: Quality Slider
        .child(
            section_card(
                tokens,
                "1. Quality Slider (marks + primary value + double-click reset)",
            )
            .child(
                div().w(px(340.0)).child(
                    Slider::new("sl-quality")
                        .label("Quality")
                        .value(st.quality)
                        .min(0.0)
                        .max(100.0)
                        .reset_value(50.0)
                        .value_text(format!("{}%", st.quality.round() as i64))
                        .value_color(tokens.primary())
                        .marks(vec![
                            SliderMark::new(0.0, "Low"),
                            SliderMark::new(50.0, "Medium"),
                            SliderMark::new(100.0, "High"),
                        ])
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.slider_state.quality = val;
                                    cx.notify();
                                });
                            }
                        }),
                ),
            ),
        )
        // Row 2: Stepped Slider with Ticks
        .child(
            section_card(tokens, "2. Stepped Slider with Ticks (Speed 0.25x–4.0x)").child(
                div().w(px(340.0)).child(
                    Slider::new("sl-speed")
                        .label("Speed")
                        .value(st.speed)
                        .min(0.25)
                        .max(4.0)
                        .step(0.25)
                        .reset_value(1.0)
                        .value_text(format!("{}x", st.speed))
                        .marks(vec![
                            SliderMark::new(0.25, "0.25x"),
                            SliderMark::new(1.0, "1x"),
                            SliderMark::new(2.0, "2x"),
                            SliderMark::new(4.0, "4x"),
                        ])
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.slider_state.speed = val;
                                    cx.notify();
                                });
                            }
                        }),
                ),
            ),
        )
        // Row 3: Bipolar Origin Sliders
        .child(
            section_card(tokens, "3. Bipolar Origin Sliders (origin = 0)").child(
                div()
                    .w(px(340.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        Slider::new("sl-rot-pos")
                            .label("Straighten")
                            .value(st.rotation_pos)
                            .min(-45.0)
                            .max(45.0)
                            .step(5.0)
                            .origin(0.0)
                            .reset_value(0.0)
                            .value_text(format!("{}°", st.rotation_pos.round() as i64))
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.slider_state.rotation_pos = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Slider::new("sl-rot-neg")
                            .label("Balance")
                            .value(st.rotation_neg)
                            .min(-45.0)
                            .max(45.0)
                            .step(5.0)
                            .origin(0.0)
                            .reset_value(0.0)
                            .value_text(format!("{}°", st.rotation_neg.round() as i64))
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.slider_state.rotation_neg = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    ),
            ),
        )
        // Row 4: Edge Values & Disabled
        .child(
            section_card(tokens, "4. Edge Values (0%, 100%) & Disabled").child(
                div()
                    .w(px(340.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        Slider::new("sl-edge-min")
                            .label("Minimum")
                            .value(0.0)
                            .min(0.0)
                            .max(100.0)
                            .value_text("0%"),
                    )
                    .child(
                        Slider::new("sl-edge-max")
                            .label("Maximum")
                            .value(100.0)
                            .min(0.0)
                            .max(100.0)
                            .value_text("100%"),
                    )
                    .child(
                        Slider::new("sl-disabled")
                            .label("Disabled")
                            .value(65.0)
                            .min(0.0)
                            .max(100.0)
                            .value_text("65%")
                            .disabled(true),
                    ),
            ),
        )
        .into_any_element()
}

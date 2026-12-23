//! GPUI `Switch` gallery section — exact 1:1 match to `src/dev/sections/SwitchSection.tsx`.

use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, FontWeight};

use crate::gallery::{section_card, ComponentGalleryView};
use crate::ui::tokens::ThemeTokens;
use crate::ui::Switch;

pub struct SwitchGalleryState {
    pub lossless: bool,
    pub codec: bool,
    pub hdr: bool,
    pub auto_compress: bool,
    pub watch_clip: bool,
    pub hw_accel: bool,
    pub replace_orig: bool,
}

impl Default for SwitchGalleryState {
    fn default() -> Self {
        Self {
            lossless: false,
            codec: true,
            hdr: false,
            auto_compress: true,
            watch_clip: false,
            hw_accel: true,
            replace_orig: false,
        }
    }
}

pub fn render_section(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let theme_label = if tokens.dark { "dark" } else { "light" };
    let st = &view.switch_state;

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
                        .child(format!("CompressO Switch — GPUI ({theme_label})")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(tokens.muted_foreground())
                        .child("GPUI ui::Switch + glass"),
                ),
        )
        // Row 1: sm (44x24) standalone
        .child(
            section_card(tokens, "1. Size sm (44×24px default) — Off, On, Disabled").child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(24.0))
                    .flex_wrap()
                    .child(Switch::new("sw-sm-off").sm().checked(false))
                    .child(Switch::new("sw-sm-on").sm().checked(true))
                    .child(Switch::new("sw-sm-dis-off").sm().checked(false).disabled(true))
                    .child(Switch::new("sw-sm-dis-on").sm().checked(true).disabled(true)),
            ),
        )
        // Row 2: xs (36x18) compact
        .child(
            section_card(
                tokens,
                "2. Size xs (36×18px compact) — Off, On, With Labels, Disabled",
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(24.0))
                    .flex_wrap()
                    .child(Switch::new("sw-xs-off").xs().checked(false))
                    .child(Switch::new("sw-xs-on").xs().checked(true))
                    .child(
                        Switch::new("sw-xs-auto")
                            .xs()
                            .checked(st.auto_compress)
                            .label("Auto-compress")
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.switch_state.auto_compress = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Switch::new("sw-xs-clip")
                            .xs()
                            .checked(st.watch_clip)
                            .label("Watch clipboard")
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.switch_state.watch_clip = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Switch::new("sw-xs-dis")
                            .xs()
                            .checked(true)
                            .disabled(true)
                            .label("Disabled"),
                    ),
            ),
        )
        // Row 3: Output Settings labeled rows
        .child(
            section_card(tokens, "3. Output Settings Rows (interactive)").child(
                div()
                    .w(px(320.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        Switch::new("sw-out-lossless")
                            .sm()
                            .checked(st.lossless)
                            .label("Lossless Compression")
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.switch_state.lossless = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Switch::new("sw-out-codec")
                            .sm()
                            .checked(st.codec)
                            .label("Codec")
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.switch_state.codec = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Switch::new("sw-out-hdr")
                            .sm()
                            .checked(st.hdr)
                            .label("HDR Boost")
                            .on_change({
                                let entity = cx.entity().downgrade();
                                move |val, _w, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.switch_state.hdr = val;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        Switch::new("sw-out-dis")
                            .sm()
                            .checked(false)
                            .disabled(true)
                            .label("Unavailable Option"),
                    ),
            ),
        )
        // Row 4: App Settings right-aligned rows
        .child(
            section_card(tokens, "4. Settings Row Layout (right-aligned switch)").child(
                div()
                    .w(px(520.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .py(px(12.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(14.0)).child("Use hardware acceleration"))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.muted_foreground())
                                            .child("Compress videos faster with hardware acceleration."),
                                    ),
                            )
                            .child(
                                Switch::new("sw-set-hw")
                                    .sm()
                                    .checked(st.hw_accel)
                                    .on_change({
                                        let entity = cx.entity().downgrade();
                                        move |val, _w, cx| {
                                            let _ = entity.update(cx, |this, cx| {
                                                this.switch_state.hw_accel = val;
                                                cx.notify();
                                            });
                                        }
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .py(px(12.0))
                            .border_t_1()
                            .border_color(tokens.border())
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(14.0)).child("Replace original files"))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(tokens.muted_foreground())
                                            .child(
                                                "Move the original file to Trash when saving in the same folder.",
                                            ),
                                    ),
                            )
                            .child(
                                Switch::new("sw-set-replace")
                                    .sm()
                                    .checked(st.replace_orig)
                                    .on_change({
                                        let entity = cx.entity().downgrade();
                                        move |val, _w, cx| {
                                            let _ = entity.update(cx, |this, cx| {
                                                this.switch_state.replace_orig = val;
                                                cx.notify();
                                            });
                                        }
                                    }),
                            ),
                    ),
            ),
        )
        .into_any_element()
}

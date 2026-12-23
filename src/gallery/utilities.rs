//! Settings & Display Utilities Gallery section — mirrors `src/dev/sections/UtilitiesSection.tsx` 1:1.

use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Styled, Window,
};

use crate::ui::tokens::{rgb, ThemeTokens, DEFAULT_PRIMARY_RGB, ZINC_200, ZINC_400, ZINC_600, ZINC_800};
use crate::ui::{
    AnimatedLabel, AnimatedNumber, Button, ButtonColor, ButtonSize, ButtonVariant, ColorPicker,
    CompressoIcon, CompressoIconName, DashedBorder, ScrollShadow, SettingLink, ThemePreference,
    ThemeSwitcher,
};

use super::section_card;

#[derive(Clone)]
struct UtilitiesDemoState {
    theme_pref: ThemePreference,
    accent: (u8, u8, u8),
    saved_mb: f64,
    confirm_clear: bool,
}

pub fn render_utilities_section(
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();
    let primary = tokens.primary();
    let body_muted = if tokens.dark {
        rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
    } else {
        rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
    };
    let box_border = if tokens.dark {
        rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
    } else {
        rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
    };

    let demo = window.use_keyed_state(
        ElementId::Name("util-demo-state".into()),
        cx,
        |_w, _cx| UtilitiesDemoState {
            theme_pref: ThemePreference::Dark,
            accent: DEFAULT_PRIMARY_RGB,
            saved_mb: 142.8,
            confirm_clear: false,
        },
    );
    let st = demo.read(cx).clone();

    // 1. DashedBorder (Idle & Active Dropzone states)
    let drop_idle = div()
        .relative()
        .w_full()
        .h(px(96.0))
        .rounded(px(16.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(DashedBorder::new(16.0))
        .child(CompressoIcon::new(CompressoIconName::DragAndDrop).size(24.0).color(muted))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(muted)
                .child("Drop video, image, or audio files"),
        );

    let drop_active = div()
        .relative()
        .w_full()
        .h(px(96.0))
        .rounded(px(16.0))
        .bg(tokens.primary_alpha(0.05))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(DashedBorder::new(16.0).active(true))
        .child(CompressoIcon::new(CompressoIconName::DragAndDrop).size(24.0).color(primary))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(primary)
                .child("Release to add 4 files"),
        );

    let row1 = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .child(drop_idle)
        .child(drop_active);

    // 2. ThemeSwitcher, ColorPicker & SettingLink
    let d_theme = demo.clone();
    let d_color = demo.clone();
    let row2 = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(24.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(div().text_size(px(12.0)).text_color(muted).child("Theme"))
                .child(
                    ThemeSwitcher::new("util-theme-sw", st.theme_pref).on_change(
                        move |pref, _w, cx| {
                            d_theme.update(cx, |s, cx| {
                                s.theme_pref = pref;
                                cx.notify();
                            });
                        },
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(div().text_size(px(12.0)).text_color(muted).child("Accent"))
                .child(
                    ColorPicker::new("util-color-pk", st.accent).on_change(move |c, _w, cx| {
                        d_color.update(cx, |s, cx| {
                            s.accent = c;
                            cx.notify();
                        });
                    }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .text_color(body_muted)
                .child("Auto-save is off.")
                .child(SettingLink::new("util-set-link", "Open Output Settings")),
        );

    // 3. AnimatedNumber, AnimatedLabel & ScrollShadow
    let d_num = demo.clone();
    let d_lbl = demo.clone();
    let anim_col = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    AnimatedNumber::new("util-anim-num", st.saved_mb, |v| {
                        format!("{v:.1} MB")
                    })
                    .color(primary),
                )
                .child(
                    Button::new("util-anim-btn")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label("Animate Value")
                        .on_click(move |_ev, _w, cx| {
                            d_num.update(cx, |s, cx| {
                                s.saved_mb = if s.saved_mb > 200.0 {
                                    64.2
                                } else {
                                    s.saved_mb + 48.5
                                };
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(
            div().flex().child(
                Button::new("util-clear-btn")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .color(if st.confirm_clear {
                        ButtonColor::Danger
                    } else {
                        ButtonColor::Default
                    })
                    .start_content(AnimatedLabel::new(
                        "util-anim-lbl",
                        if st.confirm_clear {
                            "Confirm Clear Cache"
                        } else {
                            "Clear Cache"
                        },
                    ))
                    .on_click(move |_ev, _w, cx| {
                        d_lbl.update(cx, |s, cx| {
                            s.confirm_clear = !s.confirm_clear;
                            cx.notify();
                        });
                    }),
            ),
        );

    let scroll_list = div()
        .w_full()
        .rounded(px(8.0))
        .border_1()
        .border_color(box_border)
        .overflow_hidden()
        .child(
            ScrollShadow::new("util-scroll").height(96.0).child(
                div()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(body_muted)
                    .child("vacation_4k_hdr.mov — 81% saved")
                    .child("product_demo.mp4 — 74% saved")
                    .child("hero_banner.png — 62% saved")
                    .child("podcast_ep12.wav — 88% saved")
                    .child("screen_capture.mp4 — 69% saved")
                    .child("thumbnail_raw.jpg — 54% saved"),
            ),
        );

    let row3 = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .items_center()
        .child(anim_col)
        .child(scroll_list);

    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child("Settings & Display Utilities"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(
                            "DashedBorder, ThemeSwitcher, ColorPicker, SettingLink, ScrollShadow, AnimatedNumber, and AnimatedLabel",
                        ),
                ),
        )
        .child(section_card(tokens, "DashedBorder (Dropzone Idle & Active)").child(row1))
        .child(section_card(tokens, "ThemeSwitcher, ColorPicker & SettingLink").child(row2))
        .child(section_card(tokens, "AnimatedNumber, AnimatedLabel & ScrollShadow").child(row3))
        .into_any_element()
}

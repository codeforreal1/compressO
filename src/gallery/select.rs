//! GPUI `Select` gallery section — exact 1:1 match to `src/dev/sections/SelectSection.tsx`.

use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, FontWeight, SharedString};

use crate::gallery::{section_card, ComponentGalleryView};
use crate::ui::tokens::ThemeTokens;
use crate::ui::{Select, SelectOption};

pub struct SelectGalleryState {
    pub preset: SharedString,
    pub ext: SharedString,
    pub codec: SharedString,
    pub fps: SharedString,
    pub language: Option<SharedString>,
}

impl Default for SelectGalleryState {
    fn default() -> Self {
        Self {
            preset: "standard".into(),
            ext: "mp4".into(),
            codec: "h264".into(),
            fps: "same".into(),
            language: None,
        }
    }
}

pub fn render_section(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let theme_label = if tokens.dark { "dark" } else { "light" };
    let st = &view.select_state;

    let mut lang_select = Select::new(
        "sel-lang",
        vec![
            SelectOption::new("en", "English"),
            SelectOption::new("es", "Español"),
            SelectOption::new("ja", "日本語"),
        ],
    )
    .label("Language")
    .placeholder("Choose language")
    .on_change({
        let entity = cx.entity().downgrade();
        move |val, _w, cx| {
            let _ = entity.update(cx, |this, cx| {
                this.select_state.language = Some(val);
                cx.notify();
            });
        }
    });
    if let Some(ref lang) = st.language {
        lang_select = lang_select.selected_value(lang.clone());
    }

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
                        .child(format!("CompressO Select — GPUI ({theme_label})")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(tokens.muted_foreground())
                        .child("GPUI ui::Select + glass popover"),
                ),
        )
        // Row 1: Preset & Extension
        .child(
            section_card(tokens, "1. Output Settings Selectors (Preset & Extension)").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        Select::new(
                            "sel-preset",
                            vec![
                                SelectOption::new("standard", "Standard"),
                                SelectOption::new("small", "Small (chat apps)"),
                                SelectOption::new("high", "High quality"),
                            ],
                        )
                        .label("Preset:")
                        .selected_value(st.preset.clone())
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.select_state.preset = val;
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        Select::new(
                            "sel-ext",
                            vec![
                                SelectOption::new("mp4", "mp4").section("Video"),
                                SelectOption::new("mov", "mov").section("Video"),
                                SelectOption::new("mkv", "mkv").section("Video"),
                                SelectOption::new("webm", "webm").section("Video"),
                                SelectOption::new("gif", "gif").section("Video"),
                                SelectOption::new("mp3", "mp3").section("Audio Only"),
                                SelectOption::new("m4a", "m4a").section("Audio Only"),
                            ],
                        )
                        .label("Extension:")
                        .selected_value(st.ext.clone())
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.select_state.ext = val;
                                    cx.notify();
                                });
                            }
                        }),
                    ),
            ),
        )
        // Row 2: Codec & FPS
        .child(
            section_card(tokens, "2. Codec & FPS Selectors").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        Select::new(
                            "sel-codec",
                            vec![
                                SelectOption::new("h264", "H.264 (AVC)"),
                                SelectOption::new("h265", "H.265 (HEVC)"),
                                SelectOption::new("av1", "AV1"),
                            ],
                        )
                        .label("Video Codec")
                        .selected_value(st.codec.clone())
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.select_state.codec = val;
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        Select::new(
                            "sel-fps",
                            vec![
                                SelectOption::new("same", "Same as input"),
                                SelectOption::new("60", "60 fps"),
                                SelectOption::new("30", "30 fps"),
                                SelectOption::new("24", "24 fps"),
                            ],
                        )
                        .label("FPS")
                        .selected_value(st.fps.clone())
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.select_state.fps = val;
                                    cx.notify();
                                });
                            }
                        }),
                    ),
            ),
        )
        // Row 3: Placeholder & Disabled
        .child(
            section_card(tokens, "3. Placeholder & Disabled States").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(lang_select)
                    .child(
                        Select::new(
                            "sel-disabled",
                            vec![SelectOption::new("same", "Same folder as original")],
                        )
                        .label("Save Location")
                        .selected_value("same")
                        .disabled(true),
                    ),
            ),
        )
        .into_any_element()
}

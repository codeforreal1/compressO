//! GPUI `Tabs` & `GlidingToggle` gallery section — exact 1:1 match to
//! `src/dev/sections/TabsSection.tsx`.

use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, FontWeight, SharedString};

use crate::gallery::{section_card, ComponentGalleryView};
use crate::ui::tokens::ThemeTokens;
use crate::ui::{CompressoIconName, GlidingToggle, GlidingToggleOption, TabItem, Tabs};

pub struct TabsGalleryState {
    pub output_tab: SharedString,
    pub batch_tab: SharedString,
    pub mode: SharedString,
    pub theme_pref: SharedString,
}

impl Default for TabsGalleryState {
    fn default() -> Self {
        Self {
            output_tab: "video".into(),
            batch_tab: "all".into(),
            mode: "quality".into(),
            theme_pref: "system".into(),
        }
    }
}

pub fn render_section(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let theme_label = if tokens.dark { "dark" } else { "light" };
    let st = &view.tabs_state;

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
                        .child(format!(
                            "CompressO Tabs & GlidingToggle — GPUI ({theme_label})"
                        )),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(tokens.muted_foreground())
                        .child("GPUI ui::Tabs + ui::GlidingToggle"),
                ),
        )
        // Row 1: Output Settings Full-Width Tabs
        .child(
            section_card(tokens, "1. Output Settings Tabs (fullWidth, h-6, 11px)").child(
                div().w(px(320.0)).child(
                    Tabs::new(
                        "tabs-output",
                        vec![
                            TabItem::new("video", "Video"),
                            TabItem::new("audio", "Audio"),
                            TabItem::new("others", "Others"),
                        ],
                    )
                    .full_width()
                    .tab_height(24.0)
                    .font_size(11.0)
                    .selected_key(st.output_tab.clone())
                    .on_change({
                        let entity = cx.entity().downgrade();
                        move |key, _w, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                this.tabs_state.output_tab = key;
                                cx.notify();
                            });
                        }
                    }),
                ),
            ),
        )
        // Row 2: Batch Filter Tabs
        .child(
            section_card(tokens, "2. Batch Filter Tabs (compact h-5, 11px)").child(
                div().flex().flex_row().child(
                    Tabs::new(
                        "tabs-batch",
                        vec![
                            TabItem::new("all", "All"),
                            TabItem::new("videos", "Videos"),
                            TabItem::new("images", "Images"),
                            TabItem::new("audio", "Audio"),
                        ],
                    )
                    .tab_height(20.0)
                    .font_size(11.0)
                    .selected_key(st.batch_tab.clone())
                    .on_change({
                        let entity = cx.entity().downgrade();
                        move |key, _w, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                this.tabs_state.batch_tab = key;
                                cx.notify();
                            });
                        }
                    }),
                ),
            ),
        )
        // Row 3: GlidingToggle Text Pill
        .child(
            section_card(
                tokens,
                "3. GlidingToggle — Text Pill (Interactive & Disabled)",
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(24.0))
                    .flex_wrap()
                    .child(
                        GlidingToggle::new(
                            "glide-mode",
                            vec![
                                GlidingToggleOption::text("quality", "Quality"),
                                GlidingToggleOption::text("targetSize", "Target Size"),
                            ],
                        )
                        .value(st.mode.clone())
                        .on_change({
                            let entity = cx.entity().downgrade();
                            move |val, _w, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.tabs_state.mode = val;
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        GlidingToggle::new(
                            "glide-disabled",
                            vec![
                                GlidingToggleOption::text("quality", "Quality"),
                                GlidingToggleOption::text("targetSize", "Target Size"),
                            ],
                        )
                        .value("targetSize")
                        .disabled(true),
                    ),
            ),
        )
        // Row 4: GlidingToggle Icon Mode (ThemeSwitcher)
        .child(
            section_card(
                tokens,
                "4. GlidingToggle — Icon Pill (ThemeSwitcher: System / Light / Dark)",
            )
            .child(
                div().flex().flex_row().items_center().gap(px(24.0)).child(
                    GlidingToggle::new(
                        "glide-theme",
                        vec![
                            GlidingToggleOption::icon("system", CompressoIconName::ThemeSystem, 16.0),
                            GlidingToggleOption::icon("light", CompressoIconName::ThemeLight, 16.0),
                            GlidingToggleOption::icon("dark", CompressoIconName::ThemeDark, 16.0),
                        ],
                    )
                    .value(st.theme_pref.clone())
                    .on_change({
                        let entity = cx.entity().downgrade();
                        move |val, _w, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                this.tabs_state.theme_pref = val;
                                cx.notify();
                            });
                        }
                    }),
                ),
            ),
        )
        .into_any_element()
}

//! GPUI `TextInput` & `NumberInput` gallery section — exact 1:1 match to
//! `src/dev/sections/InputSection.tsx`.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Entity, FontWeight, Window};

use crate::gallery::{section_card, ComponentGalleryView};
use crate::ui::tokens::ThemeTokens;
use crate::ui::{CompressoIcon, CompressoIconName, NumberInput, TextInput};

pub struct InputGalleryState {
    pub preset_name: Entity<InputState>,
    pub prefix: Entity<InputState>,
    pub search: Entity<InputState>,
    pub target_size: Entity<InputState>,
    pub width: Entity<InputState>,
    pub height: Entity<InputState>,
    pub invalid: Entity<InputState>,
    pub disabled: Entity<InputState>,
}

impl InputGalleryState {
    pub fn new(window: &mut Window, cx: &mut Context<ComponentGalleryView>) -> Self {
        let preset_name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Enter preset name")
                .default_value("Web Optimized")
        });
        let prefix = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. compressed_"));
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search settings")
                .default_value("hardware")
        });
        let target_size = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("10")
                .default_value("25")
        });
        let width = cx.new(|cx| InputState::new(window, cx).default_value("1920"));
        let height = cx.new(|cx| InputState::new(window, cx).default_value("1080"));
        let invalid = cx.new(|cx| InputState::new(window, cx).default_value("invalid/name"));
        let disabled =
            cx.new(|cx| InputState::new(window, cx).default_value("~/Movies/CompressO"));
        Self {
            preset_name,
            prefix,
            search,
            target_size,
            width,
            height,
            invalid,
            disabled,
        }
    }
}

pub fn render_section(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    _cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let theme_label = if tokens.dark { "dark" } else { "light" };
    let st = &view.input_state;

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
                            "CompressO TextInput & NumberInput — GPUI ({theme_label})"
                        )),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(tokens.muted_foreground())
                        .child("GPUI ui::TextInput + ui::NumberInput"),
                ),
        )
        // Row 1: Standard TextInput
        .child(
            section_card(tokens, "1. TextInput (outside label, value & placeholder)").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        TextInput::new("in-preset", st.preset_name.clone()).label("Preset Name"),
                    )
                    .child(TextInput::new("in-prefix", st.prefix.clone()).label("File Prefix")),
            ),
        )
        // Row 2: Search + Clearable & Suffix
        .child(
            section_card(tokens, "2. Start Icon, Clearable & Suffix Content").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        TextInput::new("in-search", st.search.clone())
                            .clearable(true)
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Search)
                                    .size(16.0)
                                    .color(tokens.muted_foreground()),
                            ),
                    )
                    .child(
                        TextInput::new("in-target", st.target_size.clone()).end_content(
                            div()
                                .text_size(px(12.0))
                                .text_color(tokens.muted_foreground())
                                .child("MB"),
                        ),
                    ),
            ),
        )
        // Row 3: NumberInput
        .child(
            section_card(tokens, "3. NumberInput (Dimensions: Width × Height)").child(
                div()
                    .max_w(px(400.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        NumberInput::new("in-width", st.width.clone())
                            .label("Width")
                            .min(16.0)
                            .max(7680.0)
                            .step(10.0)
                            .unit("px"),
                    )
                    .child(
                        NumberInput::new("in-height", st.height.clone())
                            .label("Height")
                            .min(16.0)
                            .max(4320.0)
                            .step(10.0)
                            .unit("px"),
                    ),
            ),
        )
        // Row 4: Error & Disabled
        .child(
            section_card(tokens, "4. Validation Error & Disabled States").child(
                div()
                    .max_w(px(600.0))
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(
                        TextInput::new("in-invalid", st.invalid.clone())
                            .label("Custom Name")
                            .error_message("Filename cannot contain slashes."),
                    )
                    .child(
                        TextInput::new("in-disabled", st.disabled.clone())
                            .label("Output Folder")
                            .disabled(true),
                    ),
            ),
        )
        .into_any_element()
}

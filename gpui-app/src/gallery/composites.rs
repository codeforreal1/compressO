//! Output Settings Composites Gallery section — mirrors `src/dev/sections/CompositesSection.tsx` 1:1.

use gpui_kit::component::input::TextareaState;
use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Window,
};

use crate::ui::tokens::{rgb, ThemeTokens, WHITE1};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, Checkbox, Code, CodeColor, ShortcutHint,
    Slider, StepperInput, TextArea, ToggleSection, ToggleSectionOption, UnitSwitch,
};

use super::section_card;

#[derive(Clone)]
struct CompositesDemoState {
    strip_meta: bool,
    keep_chapters: bool,
    fast_start: bool,
    target_size: f64,
    is_gb: bool,
    mode: SharedString,
    quality: f64,
}

pub fn render_composites_section(
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();
    let white = rgb(WHITE1.0, WHITE1.1, WHITE1.2);

    let demo = window.use_keyed_state(
        ElementId::Name("comp-demo-state".into()),
        cx,
        |_w, _cx| CompositesDemoState {
            strip_meta: true,
            keep_chapters: true,
            fast_start: false,
            target_size: 25.0,
            is_gb: false,
            mode: "quality".into(),
            quality: 75.0,
        },
    );

    let notes_input = window.use_keyed_state(
        ElementId::Name("comp-notes-input".into()),
        cx,
        |window, cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder("Optional comment tag...")
                .default_value("Converted for web upload")
        },
    );

    let st = demo.read(cx).clone();

    // 1. ToggleSection + SlidingPanels & StepperInput + UnitSwitch
    let d_mode = demo.clone();
    let d_qual = demo.clone();
    let d_size1 = demo.clone();
    let d_unit1 = demo.clone();
    let toggle_section = ToggleSection::new(
        "comp-toggle-sec",
        [
            ToggleSectionOption::new(
                "quality",
                "Quality",
                Slider::new("comp-qual-slider")
                    .value(st.quality)
                    .label("Quality")
                    .min(10.0)
                    .max(100.0)
                    .step(5.0)
                    .on_change(move |v, _w, cx| {
                        d_qual.update(cx, |s, cx| {
                            s.quality = v;
                            cx.notify();
                        });
                    }),
            ),
            ToggleSectionOption::new(
                "size",
                "Target Size",
                StepperInput::new("comp-inner-step", st.target_size)
                    .label("Target File Size")
                    .min_value(1.0)
                    .max_value(500.0)
                    .step(1.0)
                    .unit(
                        UnitSwitch::new("comp-inner-unit", "MB", "GB", st.is_gb).on_toggle(
                            move |_w, cx| {
                                d_unit1.update(cx, |s, cx| {
                                    s.is_gb = !s.is_gb;
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .on_change(move |v, _w, cx| {
                        d_size1.update(cx, |s, cx| {
                            s.target_size = v;
                            cx.notify();
                        });
                    }),
            ),
        ],
        st.mode.clone(),
    )
    .on_change(move |next, _w, cx| {
        d_mode.update(cx, |s, cx| {
            s.mode = next;
            cx.notify();
        });
    });

    let d_size2 = demo.clone();
    let d_unit2 = demo.clone();
    let standalone_stepper = StepperInput::new("comp-step-main", st.target_size)
        .label("Target Size (with UnitSwitch)")
        .min_value(1.0)
        .max_value(500.0)
        .step(1.0)
        .unit(
            UnitSwitch::new("comp-unit-main", "MB", "GB", st.is_gb).on_toggle(move |_w, cx| {
                d_unit2.update(cx, |s, cx| {
                    s.is_gb = !s.is_gb;
                    cx.notify();
                });
            }),
        )
        .on_change(move |v, _w, cx| {
            d_size2.update(cx, |s, cx| {
                s.target_size = v;
                cx.notify();
            });
        });

    let row1 = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .items_start()
        .child(toggle_section)
        .child(standalone_stepper);

    // 2. Checkbox & TextArea
    let d_cb1 = demo.clone();
    let d_cb2 = demo.clone();
    let d_cb3 = demo.clone();
    let checkboxes = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .pt(px(4.0))
        .child(
            Checkbox::new("comp-cb-1", st.strip_meta)
                .label("Strip GPS & device metadata")
                .on_change(move |v, _w, cx| {
                    d_cb1.update(cx, |s, cx| {
                        s.strip_meta = v;
                        cx.notify();
                    });
                }),
        )
        .child(
            Checkbox::new("comp-cb-2", st.keep_chapters)
                .label("Preserve chapter markers")
                .on_change(move |v, _w, cx| {
                    d_cb2.update(cx, |s, cx| {
                        s.keep_chapters = v;
                        cx.notify();
                    });
                }),
        )
        .child(
            Checkbox::new("comp-cb-3", st.fast_start)
                .label("Enable web fast-start (moov atom)")
                .on_change(move |v, _w, cx| {
                    d_cb3.update(cx, |s, cx| {
                        s.fast_start = v;
                        cx.notify();
                    });
                }),
        )
        .child(
            Checkbox::new("comp-cb-4", true)
                .label("Skip attached cover art (V:0)")
                .disabled(true),
        );

    let textarea = TextArea::new(notes_input).label("Custom Comment Metadata");

    let row2 = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .items_start()
        .child(checkboxes)
        .child(textarea);

    // 3. ShortcutHint & Code
    let row3 = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(14.0))
        .child(
            Button::new("comp-sc-1")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .label("Compress")
                .end_content(ShortcutHint::new("⌘ ⇧ ↵").text_color(white)),
        )
        .child(
            Button::new("comp-sc-2")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .label("Settings")
                .end_content(ShortcutHint::new("⌘ ,").text_color(fg)),
        )
        .child(Code::new("-select_streams V:0"))
        .child(Code::new("hevc_videotoolbox").color(CodeColor::Primary))
        .child(Code::new("-crf 24").color(CodeColor::Success))
        .child(Code::new("exit 1").color(CodeColor::Danger));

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
                        .child("Output Settings Composites"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(
                            "Checkbox, TextArea, StepperInput, UnitSwitch, ToggleSection, SlidingPanels, ShortcutHint, and Code",
                        ),
                ),
        )
        .child(
            section_card(
                tokens,
                "ToggleSection, SlidingPanels, StepperInput & UnitSwitch",
            )
            .child(row1),
        )
        .child(section_card(tokens, "Checkbox & TextArea").child(row2))
        .child(section_card(tokens, "ShortcutHint & Inline Code").child(row3))
        .into_any_element()
}

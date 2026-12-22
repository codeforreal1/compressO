//! Overlays & Dialogs Gallery section — mirrors `src/dev/sections/OverlaysSection.tsx` 1:1.

use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};

use crate::ui::tokens::{rgb, ThemeTokens, ZINC_400, ZINC_600};
use crate::ui::{
    render_dropdown_menu_card, Accordion, AccordionItem, AlertDialogCard, AlertType, Button,
    ButtonColor, ButtonSize, ButtonVariant, ColorPicker, CompressoIcon, CompressoIconName,
    Dropdown, DropdownItem, Modal, ModalBody, ModalFooter, ModalHeader, Popover, Select,
    SelectOption, Tooltip,
};

use super::section_card;
use crate::ui::components::backdrop_blur::FrostedOverlays;
use crate::i18n::t;

pub(super) struct NativePopupPreview(pub bool);
impl gpui_kit::Global for NativePopupPreview {}

pub fn render_overlays_section(
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();
    let body_muted = if tokens.dark {
        rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
    } else {
        rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
    };

    let modal_open_state =
        window.use_keyed_state(ElementId::Name("ov-modal-open".into()), cx, |_w, _cx| false);
    let modal_open = *modal_open_state.read(cx);

    let blur = cx.global::<FrostedOverlays>().0;

    // 1. Interactive Triggers (Dropdown, Popover, Modal)
    let st_open = modal_open_state.clone();
    let triggers_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(
            Dropdown::new(
                "ov-dd",
                Button::new("ov-dd-btn")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .label("Actions Menu")
                    .end_content(
                        CompressoIcon::new(CompressoIconName::Chevron)
                            .size(14.0)
                            .color(fg),
                    ),
            )
            .blur(blur)
            .items(vec![
                DropdownItem::new("save", "Save Copy")
                    .icon(CompressoIconName::Download)
                    .shortcut("⌘S"),
                DropdownItem::new("reveal", "Reveal in Finder")
                    .icon(CompressoIconName::FileExplorer),
                DropdownItem::new("delete", "Remove from Queue")
                    .icon(CompressoIconName::Trash)
                    .divider_before()
                    .danger(),
            ]),
        )
        .child(
            Popover::new(
                "ov-pop",
                Button::new("ov-pop-btn")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .label("Open Popover"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child("Compression Preset"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child("H.265 CRF 26 · Hardware accelerated · Keep metadata"),
                    ),
            )
            .width(240.0),
        )
        .child(
            Button::new("ov-modal-btn")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .label(if modal_open {
                    "Close Modal"
                } else {
                    "Preview Modal"
                })
                .on_click(move |_ev, _w, cx| {
                    st_open.update(cx, |open, cx| {
                        *open = !*open;
                        cx.notify();
                    });
                }),
        );

    let triggers_row = triggers_row
        .child(ColorPicker::new("ov-color", (255, 132, 0)))
        .child(div().w(px(140.)).child(
            Select::new("ov-format", vec![
                SelectOption::new("mp4", "MP4 (H.264)"),
                SelectOption::new("mov", "MOV (HEVC)"),
                SelectOption::new("webm", "WebM (VP9)"),
            ]).selected_value("mp4"),
        ))
        .child(Tooltip::new(
            "ov-tip",
            t("nativeUi.compressionProgress.title"),
            Button::new("ov-tip-btn")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .label("Hover Tooltip"),
        ).placement(crate::ui::TooltipPlacement::Bottom))
        .child(Button::new("ov-toast")
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Flat)
            .label(t("queue.summary.complete"))
            .on_click(|_, _, cx| crate::ui::toast::success(cx, t("queue.summary.complete"))));

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let triggers_row = triggers_row.child(
        crate::ui::Switch::new("ov-blur-toggle")
            .sm()
            .label(crate::i18n::t("nativeUi.compressionProgress.blur"))
            .checked(blur)
            .on_change(move |enabled, window, cx| {
                cx.set_global(FrostedOverlays(enabled));
                window.refresh();
            }),
    );

    // Keep artwork behind the menu and centered dialog for the finish comparison.
    let triggers = section_card(tokens, "Interactive Triggers (Dropdown, Popover, Modal)")
        .child(triggers_row);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let triggers = triggers.child(
        div()
            .w_full()
            .h(px((f32::from(window.viewport_size().height) * 0.5 - 140.).clamp(150., 520.)))
            .flex()
            .gap(px(8.))
            .relative()
            .children([0, 1, 3, 4].into_iter().map(|index| {
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .child(super::batch::thumbnail(index))
            }))
            .child(
                div().absolute().bottom(px(20.)).w_full().flex().justify_center()
                    .child(crate::ui::Toast::success(t("queue.summary.complete")).blur(blur)),
            ),
    );

    // 2. AlertDialog & Floating Menu Surfaces
    let alert_card = AlertDialogCard::new(
        "Replace original files?",
        "Original media will be moved to the Trash after compression succeeds.",
    )
    .alert_type(AlertType::Warning)
    .action(
        Button::new("ov-alert-cancel")
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Flat)
            .full_width()
            .label("Cancel"),
    )
    .action(
        Button::new("ov-alert-replace")
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Solid)
            .color(ButtonColor::Danger)
            .full_width()
            .label("Replace"),
    );

    let static_menu = render_dropdown_menu_card(
        &ElementId::Name("ov-static-dd".into()),
        vec![
            DropdownItem::new("save", "Save Copy")
                .icon(CompressoIconName::Download)
                .shortcut("⌘S")
                .highlighted(),
            DropdownItem::new("reveal", "Reveal in Finder")
                .icon(CompressoIconName::FileExplorer),
            DropdownItem::new("delete", "Remove from Queue")
                .icon(CompressoIconName::Trash)
                .divider_before()
                .danger(),
        ],
        None,
        tokens,
        None,
    );

    let surfaces_row = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .items_start()
        .child(alert_card)
        .child(static_menu);

    // 3. Accordion
    let accordion = Accordion::new("ov-acc")
        .default_expanded(["encoding"])
        .item(
            AccordionItem::new(
                "encoding",
                "Encoding Details",
                div()
                    .text_size(px(12.0))
                    .text_color(body_muted)
                    .child("Uses Apple Silicon hardware encoding with automatic CPU fallback when target-size retries require tighter bitrate control."),
            )
            .subtitle("H.265 · Main10 · VideoToolbox"),
        )
        .item(
            AccordionItem::new(
                "metadata",
                "Metadata & Chapters",
                div()
                    .text_size(px(12.0))
                    .text_color(body_muted)
                    .child("Preserves container timestamps and chapter markers while stripping sensitive location metadata."),
            )
            .subtitle("Keep creation time, strip GPS tags"),
        );

    // Live interactive Modal overlay (shown when Preview Modal is clicked)
    let st_close_bg = modal_open_state.clone();
    let st_close_btn = modal_open_state.clone();
    let live_modal = Modal::new("ov-live-modal", modal_open)
        .blur(blur)
        .max_width(400.0)
        .on_close(move |_w, cx| {
            st_close_bg.update(cx, |open, cx| {
                *open = false;
                cx.notify();
            });
        })
        .child(
            ModalHeader::new().child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Save Compression Preset"),
            ),
        )
        .child(
            ModalBody::new().child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("This preset will save your current Video, Audio, and Output settings for one-click reuse across batches."),
            ),
        )
        .child(
            ModalFooter::new()
                .child(
                    Button::new("ov-modal-close")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label("Cancel")
                        .on_click(move |_ev, _w, cx| {
                            st_close_btn.update(cx, |open, cx| {
                                *open = false;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("ov-modal-save")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Solid)
                        .color(ButtonColor::Primary)
                        .label("Save Preset")
                        .on_click(move |_ev, _w, cx| {
                            modal_open_state.update(cx, |open, cx| {
                                *open = false;
                                cx.notify();
                            });
                        }),
                ),
        );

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
                        .child("Overlays & Dialogs"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("Modal, AlertDialog, Dropdown, Popover, and Accordion"),
                ),
        )
        .child(triggers)
        .child(
            section_card(tokens, "Beyond Window (Native Floating Popups — Right Edge Test)").child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child("Open these right-aligned popups (or narrow the window) — gpui-fast renders them on a native OS popup surface that extends beyond the window border."),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(10.0))
                            .child(
                                Tooltip::new(
                                    "ov-bw-tip",
                                    "This tooltip floats beyond the window border using gpui-fast beyond_window().",
                                    Button::new("ov-bw-tip-btn")
                                        .size(ButtonSize::Sm)
                                        .variant(ButtonVariant::Flat)
                                        .label("Hover Tooltip"),
                                ),
                            )
                            .child(
                                div().w(px(140.0)).child(
                                    Select::new(
                                        "ov-bw-select",
                                        vec![
                                            SelectOption::new("mp4", "MP4 (H.264)"),
                                            SelectOption::new("mov", "MOV (ProRes / HEVC)"),
                                            SelectOption::new("mkv", "MKV (Matroska)"),
                                            SelectOption::new("webm", "WebM (VP9 / AV1)"),
                                            SelectOption::new("gif", "GIF (Animated)"),
                                        ],
                                    )
                                    .selected_value("mp4"),
                                ),
                            )
                            .child(ColorPicker::new("ov-bw-color", (255, 132, 0)))
                            .child(
                                Popover::new(
                                    "ov-bw-popover",
                                    Button::new("ov-bw-pop-btn")
                                        .size(ButtonSize::Sm)
                                        .variant(ButtonVariant::Solid)
                                        .color(ButtonColor::Primary)
                                        .label("Edge Popover"),
                                    div()
                                        .w(px(280.0))
                                        .p(px(14.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(fg)
                                                .child("Native Beyond-Window Surface"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(fg)
                                                .child("This 280px popover extends cleanly outside the right edge of the window onto the desktop. Click anywhere outside the app to dismiss."),
                                        ),
                                )
                                .initially_open(cx.global::<NativePopupPreview>().0)
                                .above()
                                .width(280.0),
                            ),
                    ),
            ),
        )
        .child(section_card(tokens, "AlertDialog & Floating Menu Surfaces").child(surfaces_row))
        .child(section_card(tokens, "Accordion").child(accordion))
        .child(live_modal)
        .into_any_element()
}

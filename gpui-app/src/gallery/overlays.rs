//! Overlays & Dialogs Gallery section — mirrors `src/dev/sections/OverlaysSection.tsx` 1:1.

use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Styled, Window,
};

use crate::ui::tokens::{rgb, ThemeTokens, ZINC_400, ZINC_600};
use crate::ui::{
    render_dropdown_menu_card, Accordion, AccordionItem, AlertDialogCard, AlertType, Button,
    ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Dropdown,
    DropdownItem, Modal, ModalBody, ModalFooter, ModalHeader, Popover,
};

use super::section_card;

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
        .child(section_card(tokens, "Interactive Triggers (Dropdown, Popover, Modal)").child(triggers_row))
        .child(section_card(tokens, "AlertDialog & Floating Menu Surfaces").child(surfaces_row))
        .child(section_card(tokens, "Accordion").child(accordion))
        .child(live_modal)
        .into_any_element()
}

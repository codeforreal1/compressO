//! Feedback & Display Gallery section — mirrors `src/dev/sections/FeedbackSection.tsx` 1:1.

use gpui_kit::{div, px, AnyElement, FontWeight, IntoElement, ParentElement, Styled, Window};

use crate::ui::tokens::ThemeTokens;
use crate::ui::{
    Badge, BadgeColor, BadgePlacement, BadgeShape, Button, ButtonColor, ButtonSize, ButtonVariant,
    Card,
    CardBody, CardFooter, CircularProgress, CircularProgressSize, CompressoIconName, Divider,
    InfoTooltip, InfoTooltipVariant, Progress, ProgressColor, ProgressSize, Spinner, SpinnerSize,
    Toast, Tooltip,
};

use super::section_card;

pub fn render_feedback_section(
    tokens: &ThemeTokens,
    _window: &mut Window,
    _cx: &mut gpui_kit::App,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();
    let primary = tokens.primary();

    // 1. Card & Divider
    let elevated_card = Card::new()
        .child(
            CardBody::new()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child("Output Summary"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("128.4 MB → 24.1 MB (81% saved)"),
                ),
        )
        .child(Divider::horizontal())
        .child(
            CardFooter::new()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("H.265 · 1080p"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(primary)
                        .child("Ready"),
                ),
        );

    let flat_card = Card::new().flat().child(
        div()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child("Flat Settings Card + Vertical Divider"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child("Compressed"),
                            )
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .child("8 / 12"),
                            ),
                    )
                    .child(Divider::vertical().length(32.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child("Size Saved"),
                            )
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(primary)
                                    .child("312 MB (64%)"),
                            ),
                    ),
            ),
    );

    let cards_row = div()
        .w_full()
        .grid()
        .grid_cols(2)
        .gap(px(16.0))
        .items_start()
        .child(elevated_card)
        .child(flat_card);

    // 2. Progress, CircularProgress & Spinner
    let progress_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    Progress::new("fb-prog-1")
                        .size(ProgressSize::Sm)
                        .value(68.0),
                )
                .child(
                    Progress::new("fb-prog-2")
                        .size(ProgressSize::Md)
                        .label("Compressing video...")
                        .show_value_label(true)
                        .value(42.0),
                )
                .child(
                    Progress::new("fb-prog-3")
                        .size(ProgressSize::Sm)
                        .color(ProgressColor::Success)
                        .value(100.0),
                ),
        )
        .child(Divider::vertical().length(64.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(
                    CircularProgress::new("fb-cprog-sm")
                        .size(CircularProgressSize::Sm)
                        .value(35.0)
                        .stroke_width(3.0),
                )
                .child(
                    CircularProgress::new("fb-cprog-md")
                        .size(CircularProgressSize::Md)
                        .value(68.0)
                        .stroke_width(3.0)
                        .show_value_label(true),
                )
                .child(
                    CircularProgress::new("fb-cprog-lg")
                        .size(CircularProgressSize::Lg)
                        .value(84.0)
                        .stroke_width(3.0)
                        .show_value_label(true),
                ),
        )
        .child(Divider::vertical().length(64.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(Spinner::new("fb-spin-sm").size(SpinnerSize::Sm))
                .child(Spinner::new("fb-spin-md").size(SpinnerSize::Md))
                .child(Spinner::new("fb-spin-lg").size(SpinnerSize::Lg)),
        );

    // 3. Badge, Tooltip & InfoTooltip
    let badge_tooltip_row = div()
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
                .gap(px(16.0))
                .child(
                    Badge::new(
                        Button::new("fb-badge-set")
                            .icon_only()
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .icon(CompressoIconName::Setting, 20.0),
                    )
                    .color(BadgeColor::Primary)
                    .placement(BadgePlacement::BottomRight)
                    .shape(BadgeShape::Circle),
                )
                .child(
                    Badge::new(
                        Button::new("fb-badge-vid")
                            .icon_only()
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .icon(CompressoIconName::Video, 20.0),
                    )
                    .color(BadgeColor::Danger)
                    .content("3")
                    .shape(BadgeShape::Circle),
                )
                .child(
                    Badge::new(
                        Button::new("fb-badge-img")
                            .icon_only()
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .icon(CompressoIconName::Image, 20.0),
                    )
                    .color(BadgeColor::Success)
                    .content("12")
                    .shape(BadgeShape::Rectangle),
                ),
        )
        .child(Divider::vertical().length(32.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .text_color(fg)
                        .child("Hardware Acceleration")
                        .child(InfoTooltip::new("fb-info-1").content(
                            "Uses Apple VideoToolbox for faster H.264/HEVC encoding.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .text_color(fg)
                        .child("HDR Tone Mapping")
                        .child(
                            InfoTooltip::new("fb-info-2")
                                .variant(InfoTooltipVariant::Warning)
                                .content(
                                    "Target container does not preserve 10-bit HDR metadata.",
                                ),
                        ),
                ),
        )
        .child(Divider::vertical().length(32.0))
        .child(Tooltip::new(
            "fb-tip-btn",
            "Open Settings (⌘ ,)",
            Button::new("fb-tip-trigger")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .label("Hover for Tooltip"),
        ));

    // 4. Toast Pills + Live Toaster Triggers
    let toast_row = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(12.0))
                .child(Toast::new("Copied to clipboard"))
                .child(Toast::success("Saved 3 compressed files"))
                .child(Toast::error("FFmpeg exited with code 1"))
                .child(Toast::warning("Output is larger than original"))
                .child(Toast::info("Checking for updates...")),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    Button::new("gal-toast-default")
                        .label("Show Default")
                        .on_click(|_ev, _w, cx| {
                            crate::ui::toast::default(cx, "Copied to clipboard");
                        }),
                )
                .child(
                    Button::new("gal-toast-success")
                        .color(ButtonColor::Success)
                        .label("Show Success")
                        .on_click(|_ev, _w, cx| {
                            crate::ui::toast::success(cx, "Saved 3 compressed files");
                        }),
                )
                .child(
                    Button::new("gal-toast-error")
                        .color(ButtonColor::Danger)
                        .label("Show Error")
                        .on_click(|_ev, _w, cx| {
                            crate::ui::toast::error(cx, "FFmpeg exited with code 1");
                        }),
                )
                .child(
                    Button::new("gal-toast-warning")
                        .color(ButtonColor::Primary)
                        .label("Show Warning")
                        .on_click(|_ev, _w, cx| {
                            crate::ui::toast::warning(cx, "Output is larger than original");
                        }),
                )
                .child(
                    Button::new("gal-toast-info")
                        .variant(ButtonVariant::Bordered)
                        .label("Show Info")
                        .on_click(|_ev, _w, cx| {
                            crate::ui::toast::info(cx, "Checking for updates...");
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
                        .child("Feedback & Display"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(
                            "Card, Divider, Progress, CircularProgress, Spinner, Badge, Tooltip, InfoTooltip, and Toast pills",
                        ),
                ),
        )
        .child(section_card(tokens, "Card & Divider").child(cards_row))
        .child(section_card(tokens, "Progress, CircularProgress & Spinner").child(progress_row))
        .child(section_card(tokens, "Badge, Tooltip & InfoTooltip").child(badge_tooltip_row))
        .child(
            section_card(
                tokens,
                "Toast Pills (Default, Success, Error, Warning, Info)",
            )
            .child(toast_row),
        )
        .into_any_element()
}

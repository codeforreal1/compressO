//! Feedback & Display Gallery section — mirrors `src/dev/sections/FeedbackSection.tsx` 1:1.

use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};
use crate::ui::{
    Badge, BadgeColor, BadgePlacement, BadgeShape, Button, ButtonColor, ButtonSize, ButtonVariant,
    Card, CardBody, CardFooter, CircularProgress, CircularProgressSize, CompressoIconName, Divider,
    HeroSpinner, HeroSpinnerColor, HeroSpinnerSize, InfoTooltip,
    InfoTooltipVariant, Progress, ProgressColor, ProgressSize, Toast, Tooltip,
};

use super::section_card;

pub fn render_feedback_section(
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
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
                .child(HeroSpinner::new("fb-spin-sm").size_px(20.0))
                .child(HeroSpinner::new("fb-spin-md").size_px(28.0))
                .child(HeroSpinner::new("fb-spin-lg").size_px(36.0)),
        );

    // 2b. Spinners — every spinner/progress usage in the app, in one place.
    // Params mirror production call sites (see captions); tiles on dark
    // veils reproduce the compressing-veil contexts they appear in.
    let tile = |caption: &'static str, body: AnyElement| -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .h(px(116.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(tokens.border())
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(body),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(caption),
            )
            .into_any_element()
    };
    let veil = |body: AnyElement| -> AnyElement {
        div()
            .w_full()
            .h_full()
            .bg(rgba(0, 0, 0, 0.70))
            .flex()
            .items_center()
            .justify_center()
            .child(body)
            .into_any_element()
    };
    let spinners_grid = div()
        .w_full()
        .grid()
        .grid_cols(4)
        .gap(px(12.0))
        .child(tile(
            "HeroSpinner · default variant, 56px",
            HeroSpinner::new("fb-hero-spin56").size_px(56.0).into_any_element(),
        ))
        .child(tile(
            "CircularProgress Lg · tool preparation ring",
            CircularProgress::new("fb-cp-toolprep")
                .value(68.0)
                .size(CircularProgressSize::Lg)
                .stroke_width(5.0)
                .show_value_label(true)
                .into_any_element(),
        ))
        .child(tile(
            "CircularProgress Lg · drop-zone tile, unknown progress (tool-prep style)",
            veil(
                CircularProgress::new("fb-cp-island")
                    .size(CircularProgressSize::Lg)
                    .color(ProgressColor::Primary)
                    .stroke_width(5.0)
                    .indeterminate(true)
                    .show_value_label(false)
                    .on_dark(true)
                    .into_any_element(),
            ),
        ))
        .child(tile(
            "CircularProgress Md · batch footer overall (73%)",
            CircularProgress::new("fb-cp-footer")
                .value(73.0)
                .size(CircularProgressSize::Md)
                .stroke_width(3.0)
                .show_value_label(true)
                .into_any_element(),
        ))
        .child(tile(
            "HeroSpinner Xs · Button loading state",
            Button::new("fb-btn-loading")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .loading(true)
                .label("Processing")
                .into_any_element(),
        ))
        .child(tile(
            "HeroSpinner Sm · Media Info modal loading",
            HeroSpinner::new("fb-spin-info")
                .size_px(20.0)
                .into_any_element(),
        ))
        .child(tile(
            "HeroSpinner · 28px default-size loader",
            HeroSpinner::new("fb-spin-md2")
                .size_px(28.0)
                .into_any_element(),
        ))
        .child(tile(
            "HeroSpinner · 36px media loading / image preview",
            HeroSpinner::new("fb-spin-lg2")
                .size_px(36.0)
                .into_any_element(),
        ))
        .child(tile(
            "HeroSpinner colors · Primary / Muted / White / Danger",
            veil(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        HeroSpinner::new("fb-spin-c-primary")
                            .size_px(28.0)
                            .custom_color(primary),
                    )
                    .child(
                        HeroSpinner::new("fb-spin-c-muted")
                            .size_px(28.0)
                            .custom_color(muted),
                    )
                    .child(
                        HeroSpinner::new("fb-spin-c-white")
                            .size_px(28.0)
                            .custom_color(rgba(255, 255, 255, 1.0)),
                    )
                    .child(
                        HeroSpinner::new("fb-spin-c-danger")
                            .size_px(28.0)
                            .custom_color(tokens.danger()),
                    )
                    .into_any_element(),
            ),
        ))
        .child(tile(
            "Progress Sm · batch import loading line (indeterminate)",
            div()
                .w(px(120.0))
                .child(
                    Progress::new("fb-prog-loading")
                        .size(ProgressSize::Sm)
                        .indeterminate(true),
                )
                .into_any_element(),
        ))
        .child(tile(
            "CircularProgress · spinner<->ring transition demo",
            {
                let trans_state = window.use_keyed_state(
                    ElementId::Name("fb-cp-trans".into()),
                    cx,
                    |_w, _cx| false,
                );
                let trans_ind = *trans_state.read(cx);
                let st_toggle = trans_state.clone();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        CircularProgress::new("fb-cp-trans-ring")
                            .value(68.0)
                            .size(CircularProgressSize::Lg)
                            .stroke_width(5.0)
                            .show_value_label(!trans_ind)
                            .indeterminate(trans_ind),
                    )
                    .child(
                        Button::new("fb-cp-trans-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(if trans_ind {
                                "Switch to determinate"
                            } else {
                                "Switch to indeterminate"
                            })
                            .on_click(move |_ev, _w, cx| {
                                st_toggle.update(cx, |v, cx| {
                                    *v = !*v;
                                    cx.notify();
                                });
                            }),
                    )
                    .into_any_element()
            },
        ))
        .child(tile(
            "HeroSpinner XL · 96px single-media loaders",
            HeroSpinner::new("fb-spin-xl").size_px(96.0).into_any_element(),
        ))
        .child(tile(
            "CircularProgress Xl · determinate 68%",
            CircularProgress::new("fb-cp-xl-det")
                .value(68.0)
                .size(CircularProgressSize::Xl)
                .stroke_width(5.0)
                .show_value_label(true)
                .into_any_element(),
        ))
        .child(tile(
            "CircularProgress Xl · indeterminate (HeroUI spinner face)",
            veil(
                CircularProgress::new("fb-cp-xl-ind")
                    .size(CircularProgressSize::Xl)
                    .stroke_width(5.0)
                    .indeterminate(true)
                    .on_dark(true)
                    .into_any_element(),
            ),
        ))
        .child(tile(
            "Progress Sm · tray queue item (determinate 60%)",
            div()
                .w(px(160.0))
                .child(
                    Progress::new("fb-prog-tray")
                        .size(ProgressSize::Sm)
                        .value(60.0),
                )
                .into_any_element(),
        ));

    // 2c. HeroSpinner — HeroUI port, all variants/sizes/colors.
    let hero_grid = div()
        .w_full()
        .grid()
        .grid_cols(4)
        .gap(px(12.0))
        .child(tile(
            "HeroUI Spinner · default (solid + dotted arcs), Lg",
            HeroSpinner::new("fb-hero-def-lg")
                .size(HeroSpinnerSize::Lg)
                .into_any_element(),
        ))
        .child(tile(
            "HeroUI Spinner · sizes sm / md / lg",
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(HeroSpinner::new("fb-hero-def-sm").size(HeroSpinnerSize::Sm))
                .child(HeroSpinner::new("fb-hero-def-md").size(HeroSpinnerSize::Md))
                .child(HeroSpinner::new("fb-hero-def-lg2").size(HeroSpinnerSize::Lg))
                .into_any_element(),
        ))
        .child(tile(
            "HeroUI Spinner · colors (Sm)",
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    HeroSpinner::new("fb-hero-col-primary").size(HeroSpinnerSize::Sm),
                )
                .child(
                    HeroSpinner::new("fb-hero-col-secondary")
                        .size(HeroSpinnerSize::Sm)
                        .color(HeroSpinnerColor::Secondary),
                )
                .child(
                    HeroSpinner::new("fb-hero-col-success")
                        .size(HeroSpinnerSize::Sm)
                        .color(HeroSpinnerColor::Success),
                )
                .child(
                    HeroSpinner::new("fb-hero-col-warning")
                        .size(HeroSpinnerSize::Sm)
                        .color(HeroSpinnerColor::Warning),
                )
                .child(
                    HeroSpinner::new("fb-hero-col-danger")
                        .size(HeroSpinnerSize::Sm)
                        .color(HeroSpinnerColor::Danger),
                )
                .child(
                    HeroSpinner::new("fb-hero-col-current")
                        .size(HeroSpinnerSize::Sm)
                        .color(HeroSpinnerColor::Current),
                )
                .into_any_element(),
        ))
        .child(tile(
            "HeroUI Spinner · with label (Md)",
            HeroSpinner::new("fb-hero-label")
                .size(HeroSpinnerSize::Md)
                .label("Loading...")
                .into_any_element(),
        ))
        .child(tile(
            "HeroUI Spinner · white on veil (Lg)",
            veil(
                HeroSpinner::new("fb-hero-white")
                    .size(HeroSpinnerSize::Lg)
                    .color(HeroSpinnerColor::White)
                    .into_any_element(),
            ),
        ));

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
                            "Card, Divider, Progress, CircularProgress, HeroSpinner, Badge, Tooltip, InfoTooltip, and Toast pills",
                        ),
                ),
        )
        .child(section_card(tokens, "Card & Divider").child(cards_row))
        .child(section_card(tokens, "Progress, CircularProgress & HeroSpinner").child(progress_row))
        .child(
            section_card(tokens, "Spinners — every usage in the app").child(spinners_grid),
        )
        .child(
            section_card(tokens, "HeroSpinner — HeroUI port (all variants)").child(hero_grid),
        )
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

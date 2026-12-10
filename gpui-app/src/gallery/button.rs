//! GPUI `Button` Parity Gallery — exact 1:1 layout match to `src/dev/ButtonGallery.tsx`.

use std::path::PathBuf;

use gpui_kit::component::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, Context, FontWeight, IntoElement, Render, Window};

use crate::ui::tokens::{
    rgb, rgba, ThemeTokens, DEFAULT_PRIMARY_RGB, WHITE1, ZINC_50, ZINC_900,
};
use crate::ui::{Button, CompressoIcon, CompressoIconName, UiAccent};

pub struct ButtonGalleryView {
    dark: bool,
    accent: (u8, u8, u8),
    clicks: usize,
    snapshot_path: Option<PathBuf>,
    snapshot_frames: u8,
}

impl ButtonGalleryView {
    pub fn new(dark: bool, accent: (u8, u8, u8), snapshot_path: Option<PathBuf>) -> Self {
        Self {
            dark,
            accent,
            clicks: 0,
            snapshot_path,
            snapshot_frames: 0,
        }
    }
}

fn section_card(tokens: &ThemeTokens, title: &'static str) -> gpui_kit::Div {
    let surface_bg = if tokens.dark {
        rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, 0.60)
    } else {
        rgba(ZINC_50.0, ZINC_50.1, ZINC_50.2, 0.60)
    };
    div()
        .w_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(tokens.border())
        .bg(surface_bg)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .font_family("Poppins")
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .text_color(tokens.muted_foreground())
                .child(title),
        )
}

impl Render for ButtonGalleryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = (&self.snapshot_path, self.snapshot_frames);
        let tokens = ThemeTokens::new(self.dark, self.accent);
        let theme_label = if self.dark { "dark" } else { "light" };
        let fg = tokens.foreground();

        div()
            .w_full()
            .h_full()
            .bg(tokens.canvas())
            .child(
                div()
                    .w(px(880.0))
                    .p(px(24.0))
                    .text_color(fg)
                    .font_family("Poppins")
                    .flex()
                    .flex_col()
                    .gap(px(20.0))
            // Header row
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
                            .child(format!("CompressO Button — GPUI ({theme_label})")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(tokens.muted_foreground())
                                    .child(if self.clicks > 0 {
                                        format!("GPUI ui::Button + glass.rs · clicks: {}", self.clicks)
                                    } else {
                                        "GPUI ui::Button + glass.rs".to_string()
                                    }),
                            )
                            .child(
                                Button::new("gal-toggle-theme")
                                    .sm()
                                    .flat()
                                    .label(if self.dark { "Light" } else { "Dark" })
                                    .on_click(cx.listener(|this, _e, _w, cx| {
                                        this.dark = !this.dark;
                                        crate::theme::apply_mode(
                                            cx,
                                            if this.dark {
                                                ThemeMode::Dark
                                            } else {
                                                ThemeMode::Light
                                            },
                                        );
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("gal-toggle-accent")
                                    .sm()
                                    .flat()
                                    .label("Accent")
                                    .on_click(cx.listener(|this, _e, _w, cx| {
                                        this.accent = if this.accent == DEFAULT_PRIMARY_RGB {
                                            (127, 70, 226)
                                        } else {
                                            DEFAULT_PRIMARY_RGB
                                        };
                                        UiAccent::set(cx, this.accent);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Row 1: Flat
            .child(
                section_card(
                    &tokens,
                    "1. Flat (default = glassSurface; colored = translucent 20%)",
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(
                            Button::new("b-flat-sm")
                                .sm()
                                .flat()
                                .label("Add more")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.clicks += 1;
                                    cx.notify();
                                })),
                        )
                        .child(Button::new("b-flat-md").md().flat().label("View Full Info"))
                        .child(Button::new("b-flat-pri").sm().flat().primary().label("Primary"))
                        .child(Button::new("b-flat-dan").sm().flat().danger().label("Delete"))
                        .child(Button::new("b-flat-suc").sm().flat().success().label("Saved")),
                ),
            )
            // Row 2: Solid + Full-Width Process CTA
            .child(
                section_card(&tokens, "2. Solid (colored = glassTint) & Primary CTA")
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .flex_wrap()
                            .child(Button::new("b-sol-def").sm().solid().label("Default"))
                            .child(Button::new("b-sol-pri-sm").sm().solid().primary().label("Apply"))
                            .child(Button::new("b-sol-pri-md").md().solid().primary().label("Process"))
                            .child(
                                Button::new("b-sol-dan")
                                    .sm()
                                    .solid()
                                    .danger()
                                    .label("Confirm Delete"),
                            )
                            .child(Button::new("b-sol-suc").sm().solid().success().label("Done")),
                    )
                    .child(
                        div().w(px(320.0)).child(
                            Button::new("b-sol-cta")
                                .full_width()
                                .md()
                                .solid()
                                .primary()
                                .label("Process")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.clicks += 1;
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            // Row 3: Light & Bordered
            .child(
                section_card(&tokens, "3. Light & Bordered").child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(Button::new("b-lit-def").sm().light().label("Cancel"))
                        .child(Button::new("b-lit-dan").sm().light().danger().label("Remove"))
                        .child(Button::new("b-brd-def").sm().bordered().label("Open App"))
                        .child(
                            Button::new("b-brd-pri")
                                .sm()
                                .bordered()
                                .primary()
                                .label("Outline Primary"),
                        )
                        .child(
                            Button::new("b-brd-dan")
                                .sm()
                                .bordered()
                                .danger()
                                .label("Outline Danger"),
                        ),
                ),
            )
            // Row 4: Icons, Radii & Custom BG Override
            .child(
                section_card(&tokens, "4. Icons, Radii & Custom BG Override").child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(
                            Button::new("b-ico-start")
                                .sm()
                                .flat()
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::AddMedia)
                                        .size(18.0)
                                        .color(fg),
                                )
                                .label("Add more"),
                        )
                        .child(
                            Button::new("b-ico-exp")
                                .sm()
                                .flat()
                                .icon(CompressoIconName::FileExplorer, 18.0),
                        )
                        .child(
                            Button::new("b-ico-cross")
                                .sm()
                                .flat()
                                .radius_full()
                                .icon(CompressoIconName::Cross, 18.0),
                        )
                        .child(
                            Button::new("b-ico-set")
                                .sm()
                                .light()
                                .icon(CompressoIconName::Setting, 20.0),
                        )
                        .child(
                            Button::new("b-ico-redo")
                                .sm()
                                .light()
                                .radius_full()
                                .icon(CompressoIconName::Redo, 18.0),
                        )
                        .child(
                            Button::new("b-ico-custom")
                                .sm()
                                .radius_full()
                                .custom_bg(rgba(0, 0, 0, 0.70))
                                .custom_text_color(rgb(WHITE1.0, WHITE1.1, WHITE1.2))
                                .icon(CompressoIconName::Pencil, 16.0),
                        )
                        .child(
                            Button::new("b-rad-lg")
                                .md()
                                .flat()
                                .radius_lg()
                                .label("Radius LG"),
                        ),
                ),
            )
            // Row 5: Disabled & Loading
            .child(
                section_card(&tokens, "5. States (Disabled & Loading)").child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .flex_wrap()
                        .child(
                            Button::new("b-dis-glass")
                                .sm()
                                .flat()
                                .disabled(true)
                                .label("Disabled Glass"),
                        )
                        .child(
                            Button::new("b-dis-pri")
                                .md()
                                .solid()
                                .primary()
                                .disabled(true)
                                .label("Disabled Primary"),
                        )
                        .child(
                            Button::new("b-load-glass")
                                .sm()
                                .flat()
                                .loading(true)
                                .label("Loading"),
                        )
                        .child(
                            Button::new("b-load-pri")
                                .md()
                                .solid()
                                .primary()
                                .loading(true)
                                .label("Processing"),
                        ),
                ),
            ),
            )
    }
}

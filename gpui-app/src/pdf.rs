//! PdfViewer spike (v7 gs pixmap + v8 hayro step + v9 sidebar/zoom
//! + v10 real page list).
//!
//! - Page list (v10): derived from the actual spike PDF
//!   (`/Type /Page` object markers in sample3.pdf — spike-grade
//!   counting, documented; production uses backend metadata).
//!   Pages 1–3 were rendered offline with system Ghostscript
//!   (the bundled tool set has no PDF renderer) and are shown
//!   via gpui `img()` at the persisted zoom width.
//! - Hayro button (v8): asks the REAL backend (additive
//!   `renderPdfPage` CLI message → core hayro renderer) over
//!   the bridge socket; when the app isn't running it reports
//!   the exact connect error and the spike render stays.
//! - State lives in AppView (`pdf_page`, per-page `pdf_zoom[]`), so it
//!   persists across tab switches (v10 gate).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::AppView;

pub const PDF_SRC: &str = "/tmp/opencode/vf/sample3.pdf";
const GS_PAGE_FMT: &str = "/tmp/opencode/vf/pdf3-page{}.png";

/// Page count from the spike PDF's page-object markers
/// (`/Type /Page ` excludes the `/Type /Pages` root). Spike-grade.
fn page_count() -> usize {
    match std::fs::read(PDF_SRC) {
        Ok(bytes) => {
            let hay = String::from_utf8_lossy(&bytes);
            let n = hay.matches("/Type /Page ").count();
            if n == 0 { 1 } else { n }
        }
        Err(_) => 1,
    }
}

fn gs_page_path(page: usize) -> String {
    GS_PAGE_FMT.replace("{}", &page.to_string())
}

pub fn pdf_screen(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let pages = page_count();
    if view.pdf_page > pages {
        view.pdf_page = 1;
    }

    let mut sidebar = div().flex().flex_col().gap_1().w(px(170.0)).flex_none();
    for page in 1..=pages {
        let selected = view.pdf_page == page;
        let rendered = std::path::Path::new(&gs_page_path(page)).exists() || page == 1;
        sidebar = sidebar.child(
            div()
                .id(("pdf-page-row", page))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .when(selected, |d| d.bg(gpui_kit::hsla(0.0, 0.0, 0.18, 1.0)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                        this.pdf_focus.focus(window, cx);
                        this.pdf_page = page;
                        // Multipage hayro (v36): render this page live.
                        this.pdf_hayro_pending = (page - 1) as u32;
                        crate::bridge::spawn_bridge_op(
                            this,
                            crate::bridge::BridgeOpKind::PdfHayro,
                            move || {
                                crate::bridge::render_page_via_bridge_page(PDF_SRC, (page - 1) as u32)
                                    .map(|p| serde_json::json!({ "path": p.to_string_lossy() }))
                            },
                        );
                        this.pdf_status =
                            format!("hayro: rendering page {page} via bridge… (background)");
                        cx.notify();
                    }),
                )
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .when(std::path::Path::new(&gs_page_path(page)).exists(), |d| {
                            d.child(img(std::path::PathBuf::from(gs_page_path(page))).w(px(34.0)))
                        })
                        .child(Label::new(if rendered {
                            format!("Page {page} (rendered)")
                        } else {
                            format!("Page {page} (not rendered)")
                        })),
                ),
        );
    }

    let zoom_w = view
        .pdf_zoom
        .get(view.pdf_page)
        .copied()
        .unwrap_or(360.0);
    let mut main_col = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div().flex().flex_row().gap_2().items_center()
                .child(
                    Button::new("pdf-hayro")
                        .primary()
                        .label("Render via hayro (bridge)")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            // Background bridge op (v10): result applied
                            // by the render poll (pdf_status/path).
                            let page0 = (this.pdf_page.max(1) - 1) as u32;
                            this.pdf_hayro_pending = page0;
                            this.pdf_status =
                                format!("hayro: rendering page {} via bridge… (background)", this.pdf_page);
                            crate::bridge::spawn_bridge_op(
                                this,
                                crate::bridge::BridgeOpKind::PdfHayro,
                                move || {
                                    crate::bridge::render_page_via_bridge_page(PDF_SRC, page0).map(|p| {
                                        serde_json::json!({ "path": p.to_string_lossy() })
                                    })
                                },
                            );
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("pdf-gs-toggle")
                        .label(if view.pdf_show_gs { "GS fallback: ON" } else { "GS fallback: off" })
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            this.pdf_show_gs = !this.pdf_show_gs;
                            cx.notify();
                        })),
                )
                .child(Label::new(view.pdf_status.clone()))
                .child(Button::new("pdf-zoom-out").label("Zoom −").on_click(cx.listener(|this, _e, _w, cx| {
                    if this.pdf_page < this.pdf_zoom.len() {
                        this.pdf_zoom[this.pdf_page] =
                            (this.pdf_zoom[this.pdf_page] - 60.0).clamp(180.0, 720.0);
                    }
                    cx.notify();
                })))
                .child(Label::new(format!("{zoom_w:.0}px")))
                .child(Button::new("pdf-zoom-in").label("Zoom +").on_click(cx.listener(|this, _e, _w, cx| {
                    if this.pdf_page < this.pdf_zoom.len() {
                        this.pdf_zoom[this.pdf_page] =
                            (this.pdf_zoom[this.pdf_page] + 60.0).clamp(180.0, 720.0);
                    }
                    cx.notify();
                }))),
        );

    // Document settings (v36 DPI; v45 grayscale/modify-pages):
    // all bind to the document contract (imageDpi, grayscale,
    // selectedPages) — additive backend keys, absent = unchanged.
    main_col = main_col.child(
        div().flex().flex_row().gap_2().items_center()
            .child(Button::new("pdf-dpi").label(format!("Image Resolution: {} DPI ▾", view.pdf_dpi)).on_click(cx.listener(|this, _e, _w, cx| {
                const DPIS: [u32; 5] = [72, 100, 150, 200, 300];
                let cur = DPIS.iter().position(|d| *d == this.pdf_dpi).unwrap_or(2);
                this.pdf_dpi = DPIS[(cur + 1) % DPIS.len()];
                cx.notify();
            })))
            .child(Button::new("pdf-grayscale").label(if view.pdf_grayscale { "Grayscale: on" } else { "Grayscale: off" }).on_click(cx.listener(|this, _e, _w, cx| {
                this.pdf_grayscale = !this.pdf_grayscale;
                this.pdf_status = format!("grayscale: {} (sent via document.grayscale on compress)", if this.pdf_grayscale { "on" } else { "off" });
                cx.notify();
            })))
            .child(Button::new("pdf-modify").label(if view.pdf_modify { format!("Modify Pages: on (keep page {} only)", view.pdf_page) } else { "Modify Pages: off".to_string() }).on_click(cx.listener(|this, _e, _w, cx| {
                this.pdf_modify = !this.pdf_modify;
                this.pdf_status = if this.pdf_modify {
                    format!("modify pages: on — compress keeps page {} only (document.selectedPages)", this.pdf_page)
                } else {
                    "modify pages: off (all pages)".into()
                };
                cx.notify();
            })))
            .child(Button::new("pdf-compress").primary().label("Compress PDF via bridge").on_click(cx.listener(|this, _e, _w, cx| {
                let dpi = this.pdf_dpi;
                let grayscale = this.pdf_grayscale;
                let selected_pages = if this.pdf_modify {
                    Some(vec![this.pdf_page.max(1) as u32])
                } else {
                    None
                };
                let out_dir = std::env::var("COMPRESSO_OUT_DIR").unwrap_or_else(|_| "/tmp/opencode/out".into());
                this.pdf_status = format!("compressing PDF via bridge (DPI {dpi}, grayscale {grayscale}, selectedPages {selected_pages:?})…");
                crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::PdfCompress, move || {
                    crate::bridge::compress_document_via_bridge(PDF_SRC, &out_dir, dpi, true, grayscale, selected_pages)
                });
                cx.notify();
            }))),
    );

    let page_file = gs_page_path(view.pdf_page);
    // v43 item 2: backend hayro is the default view — request it
    // once automatically instead of defaulting to the GS spike.
    if !view.pdf_hayro_auto && view.pdf_hayro_path.is_none() && !view.pdf_show_gs {
        view.pdf_hayro_auto = true;
        let page0 = (view.pdf_page.max(1) - 1) as u32;
        view.pdf_hayro_pending = page0;
        view.pdf_status =
            format!("hayro: rendering page {} via bridge… (default, background)", view.pdf_page);
        crate::bridge::spawn_bridge_op(
            view,
            crate::bridge::BridgeOpKind::PdfHayro,
            move || {
                crate::bridge::render_page_via_bridge_page(PDF_SRC, page0).map(|p| {
                    serde_json::json!({ "path": p.to_string_lossy() })
                })
            },
        );
    }
    let hayro_matches = view.pdf_hayro_path.is_some()
        && view.pdf_hayro_page + 1 == view.pdf_page as u32;
    if hayro_matches && !view.pdf_show_gs {
        if let Some(hayro_path) = &view.pdf_hayro_path {
            main_col = main_col.child(Label::new(format!(
                "Hayro render page {} (backend core via bridge):",
                view.pdf_page
            )));
            main_col = main_col.child(img(hayro_path.clone()).w(px(zoom_w)));
        }
    } else if view.pdf_page == 1 && !view.pdf_show_gs {
        if let Some(hayro_path) = &view.pdf_hayro_path {
            main_col = main_col.child(Label::new("Hayro render (backend core via bridge):"));
            main_col = main_col.child(img(hayro_path.clone()).w(px(zoom_w)));
        } else if std::path::Path::new(&page_file).exists() {
            main_col = main_col
                .child(Label::new("GS spike render (fallback only — default is backend hayro)."));
            main_col = main_col.child(img(std::path::PathBuf::from(&page_file)).w(px(zoom_w)));
        } else {
            main_col = main_col.child(Label::new(format!(
                "No rendered page at {page_file} yet — see progress.md PDF plan."
            )));
        }
    } else if std::path::Path::new(&page_file).exists() {
        main_col = main_col
            .child(Label::new("GS spike render (fallback only — default is backend hayro)."));
        main_col = main_col.child(img(std::path::PathBuf::from(&page_file)).w(px(zoom_w)));
    } else {
        main_col = main_col.child(Label::new(format!(
            "Page {} not rendered in this spike (production: hayro per page).",
            view.pdf_page
        )));
    }

    let page = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(Label::new(
            "PdfViewer spike — real page list (3pp sample) + zoom; page via gpui img()",
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap_4()
                .child(sidebar)
                .child(main_col),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .mt(px(16.0))
                .border_1()
                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                .rounded(px(8.0))
                .p(px(12.0))
                .w(px(560.0))
                .child(Label::new("OfficeViewer — spike converter prototype (v39), no native renderer"))
                .child(Label::new(
                    "Spike converter: system LibreOffice headless converts the /tmp sample DOCX to PDF, then backend hayro renders page 1. LibreOffice is NOT bundled (production decision pending). Native-light: DOCX text extraction below — text only, no layout fidelity.",
                ))
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(
                            Button::new("office-open-external")
                                .label("Open externally (spike: no-op)")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.office_status =
                                        "open-externally would launch the system handler for office documents (spike no-op, muted)".into();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("office-convert")
                                .primary()
                                .label("Convert via LibreOffice (spike)")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.office_status =
                                        "converting via LibreOffice headless… (background)".into();
                                    crate::bridge::spawn_bridge_op(
                                        this,
                                        crate::bridge::BridgeOpKind::OfficeConvert,
                                        crate::bridge::office_convert_via_bridge,
                                    );
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("office-extract-text")
                                .label("Extract text (native-light)")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    // v40: synchronous spike (5KB sample);
                                    // production would page/chunk large docs.
                                    match crate::bridge::extract_docx_paragraphs(
                                        "/tmp/opencode/office-sample.docx",
                                    ) {
                                        Ok(paras) => {
                                            this.office_status = format!(
                                                "extracted {} paragraphs from DOCX (text only, no layout fidelity)",
                                                paras.len()
                                            );
                                            this.office_paras = paras;
                                        }
                                        Err(e) => {
                                            this.office_paras.clear();
                                            this.office_status =
                                                format!("text extraction unavailable: {e}");
                                        }
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(Label::new(view.office_status.clone())),
                )
                .when(!view.office_paras.is_empty(), |d| {
                    let mut d = d.child(Label::new(
                        "Extracted paragraphs (text only, no layout fidelity):",
                    ));
                    for p in view.office_paras.iter().take(12) {
                        d = d.child(Label::new(p.clone()));
                    }
                    d
                })
                .when_some(view.office_img_path.clone(), |d, p| {
                    d.child(Label::new(
                        "Converted DOCX page 1 (LibreOffice -> PDF -> backend hayro):",
                    ))
                    .child(img(p).w(px(360.0)))
                }),
        );

    // Scroll container (v14, same pattern as the Components fix in
    // build62): at default zoom the Office panel sat below the fold;
    // now it is reachable by scrolling, zoom stays a free choice.
    div()
        .h(px(620.0))
        .overflow_y_scrollbar()
        .track_focus(&view.pdf_focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
            // v22 keyboard zoom: +/- adjust current page (retained
            // per-page), 0 resets current page to 360px.
            let idx = this.pdf_page;
            if idx >= this.pdf_zoom.len() {
                return;
            }
            // v52: React PdfViewer zoom is Ctrl/Cmd+=/-/0 — accept
            // modified variants too (plain +/-/0 kept as superset,
            // documented divergence). Left/Right page like React
            // (GPUI previously only had PageUp/Down + Up/Down).
            match ev.keystroke.key.as_str() {
                "+" | "plus" | "=" | "equals" => {
                    this.pdf_zoom[idx] = (this.pdf_zoom[idx] + 60.0).clamp(180.0, 720.0);
                    cx.notify();
                }
                "-" | "minus" | "_" => {
                    this.pdf_zoom[idx] = (this.pdf_zoom[idx] - 60.0).clamp(180.0, 720.0);
                    cx.notify();
                }
                "0" => {
                    this.pdf_zoom[idx] = 360.0;
                    cx.notify();
                }
                "pagedown" | "arrowdown" | "down" | "arrowright" | "right" => {
                    let pages = page_count();
                    if this.pdf_page < pages {
                        this.pdf_page += 1;
                    }
                    cx.notify();
                }
                "pageup" | "arrowup" | "up" | "arrowleft" | "left" => {
                    this.pdf_page = this.pdf_page.saturating_sub(1).max(1);
                    cx.notify();
                }
                _ => {}
            }
        }))
        .child(page)
        .into_any_element()
}

//! Shared Office layout for previews and explicit PDF export.
use std::{fs, io::Cursor, path::Path};
use tinyoffice::{docx, pptx, render, sheet};

// A preview expands the archive and lays out every page before the viewer can
// virtualize it. Decline oversized previews without limiting compression.
const MIB: u64 = 1024 * 1024;
const MAX_SOURCE: u64 = 64 * MIB;
const MAX_EXPANDED: u64 = 192 * MIB;
const MAX_CELLS: u64 = 500_000;

pub fn load(path: &Path) -> Result<Vec<u8>, String> {
    load_cancellable(path, &|| false)
}

pub(super) fn load_cancellable(path: &Path, cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > MAX_SOURCE {
        return Err("Office preview input too large".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert_checked(&ext, &bytes, cancelled)))
        .map_err(|_| "Office preview renderer failed".to_string())?
        .map_err(|e| e.to_string())
}

fn font_dirs() -> Vec<String> {
    #[cfg(target_os = "macos")]
    let dirs = [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ];
    #[cfg(target_os = "windows")]
    let dirs = [format!(
        "{}/Fonts",
        std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into())
    )];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dirs = [
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/truetype/noto",
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/noto",
        "/usr/share/fonts/truetype/liberation2",
    ];
    dirs.into_iter().map(String::from).collect()
}

#[cfg(test)]
fn convert(ext: &str, bytes: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    convert_checked(ext, bytes, &|| false)
}

fn convert_checked(ext: &str, bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let check = || if cancelled() { Err("CANCELLED") } else { Ok(()) };
    check()?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut remaining = MAX_EXPANDED;
    for i in 0..archive.len() {
        check()?;
        remaining = remaining
            .checked_sub(archive.by_index_raw(i)?.size())
            .ok_or("Office preview exceeds expanded size budget")?;
    }
    drop(archive);
    let fonts = render::font::FontSet::new(font_dirs(), vec![], &|p| fs::read(p).ok(), &|p| {
        Path::new(p).is_file()
    });
    check()?;
    let mut out = render::Output::new(fonts);
    match ext {
        "docx" => {
            let doc = docx::read(bytes)?;
            check()?;
            render::doc::render(&doc, &mut out)
        }
        "pptx" => {
            let doc = pptx::read(bytes)?;
            check()?;
            pptx::render::render(&doc, &mut out)
        }
        "xlsx" => {
            let mut book = sheet::xlsx::read(bytes)?;
            // Sparse sheets can have enormous print areas despite tiny archives.
            let mut cells = MAX_CELLS;
            for (i, sheet) in book.sheets.iter().enumerate() {
                if let Some(area) = book.print_area(i).or_else(|| sheet.data_range()) {
                    let rows = u64::from(area.r1.abs_diff(area.r0)) + 1;
                    let cols = u64::from(area.c1.abs_diff(area.c0)) + 1;
                    cells = cells
                        .checked_sub(rows.saturating_mul(cols))
                        .ok_or("Workbook preview too large")?;
                }
            }
            check()?;
            prepare_sheet_preview(&mut book);
            check()?;
            render::sheet::render(&book, None, None, &mut out)?;
        }
        _ => return Err("Unsupported Office preview".into()),
    }
    check()?;
    if out.pages.is_empty() || out.pages.iter().all(|p| p.items.is_empty()) {
        return Err("Empty Office preview".into());
    }
    Ok(render::pdf::write(&mut out)?)
}

// Use the author's saved results. A workbook created without a calculation
// engine may store only the formula, which would otherwise look like an empty cell.
fn prepare_sheet_preview(book: &mut sheet::Workbook) {
    for sheet in &mut book.sheets {
        let mut longest = 0;
        for row in sheet.rows.values_mut() {
            for cell in row.cells.values_mut() {
                if cell.value.is_empty() {
                    if let Some(formula) = &cell.formula {
                        cell.value = sheet::Value::Text(format!("={formula}"));
                    }
                }
                if let sheet::Value::Text(text) = &cell.value {
                    longest = longest.max(text.chars().take(30).count());
                }
            }
        }
        // Narrow tables can use spare printable width. Explicit column widths
        // and hidden columns take precedence over the default.
        if let Some(area) = sheet.data_range() {
            let columns = f64::from(area.c1.abs_diff(area.c0)) + 1.;
            let fit = ((longest + 2) as f64).min(80. / columns);
            sheet.default_col_width = sheet.default_col_width.max(fit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn office_previews_and_pdf_exports_load_in_the_native_viewer() {
        let input = docx::md_parse::MdInput {
            load_image: &|_| None,
            page: docx::Page::a4(),
        };
        let word = docx::md_parse::parse("# Sample\n\nReport", &input);
        let slides = pptx::from_markdown("# First\n\n---\n\n# Second", &|_| None).unwrap();
        let book = sheet::csv::read("Item,Count\nA,3", "Items", &Default::default());
        for (ext, bytes, count) in [
            ("docx", docx::write(&word).unwrap(), 1),
            ("pptx", pptx::write(&slides).unwrap(), 2),
            ("xlsx", sheet::xlsx::write(&book).unwrap(), 1),
        ] {
            let pdf = convert(ext, &bytes).unwrap();
            let parsed = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(pdf)).unwrap();
            assert_eq!(parsed.pages().len(), count, "{ext}");

            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join(format!("source.{ext}"));
            let output = dir.path().join("result.pdf");
            fs::write(&source, &bytes).unwrap();
            let result = crate::core::document::DocumentCompressor::for_test(dir.path())
                .compress_document(
                    &crate::core::domain::DocumentCompressionConfig {
                        document_id: "result".into(),
                        document_path: source.to_string_lossy().into_owned(),
                        convert_to_extension: "pdf".into(),
                        quality: 80,
                        ..Default::default()
                    },
                    None,
                    |_| {},
                )
                .await
                .unwrap();
            assert_eq!(result.file_name, "result.pdf");
            assert!(result.page_outputs.is_none());
            let saved = fs::read(&output).unwrap();
            let parsed = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(saved)).unwrap();
            assert_eq!(parsed.pages().len(), count, "{ext}");
            assert_eq!(fs::read(source).unwrap(), bytes);
        }
    }

    #[tokio::test]
    async fn merge_combines_rendered_office_and_pdf_inputs_in_order() {
        use crate::core::{document::DocumentCompressor, domain::DocumentCompressionConfig};
        let dir = tempfile::tempdir().unwrap();
        let deck = pptx::from_markdown("# First\n\n---\n\n# Second", &|_| None).unwrap();
        let input = docx::md_parse::MdInput {
            load_image: &|_| None,
            page: docx::Page::a4(),
        };
        let word = docx::md_parse::parse("# Last", &input);
        let pdf = convert("docx", &docx::write(&word).unwrap()).unwrap();
        let first = dir.path().join("first.pptx");
        let last = dir.path().join("last.pdf");
        fs::write(&first, pptx::write(&deck).unwrap()).unwrap();
        fs::write(&last, &pdf).unwrap();
        let config = DocumentCompressionConfig {
            document_id: "merged".into(),
            document_path: first.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".into(),
            quality: 75,
            merge_inputs: vec![first.display().to_string(), last.display().to_string()],
            ..Default::default()
        };
        let result = DocumentCompressor::for_test(dir.path())
            .compress_document(&config, None, |_| {}).await.unwrap();
        let bytes = fs::read(result.file_path).unwrap();
        let rendered = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes)).unwrap();
        let pages = rendered.pages();
        assert_eq!(pages.len(), 3);
        let (first_w, first_h) = pages[0].render_dimensions();
        let (last_w, last_h) = pages[2].render_dimensions();
        assert!(first_w > first_h);
        assert!(last_w < last_h);
        assert_eq!(fs::read(last).unwrap(), pdf);
    }

    #[tokio::test]
    async fn office_pages_reorder_rotate_split_and_export_as_images() {
        use crate::core::{document::DocumentCompressor, domain::DocumentCompressionConfig};

        let input = docx::md_parse::MdInput {
            load_image: &|_| None,
            page: docx::Page::a4(),
        };
        let word = docx::md_parse::parse(
            "First\n\n<!-- pagebreak -->\n\nSecond\n\n<!-- pagebreak -->\n\nThird",
            &input,
        );
        let slides =
            pptx::from_markdown("# First\n\n---\n\n# Second\n\n---\n\n# Third", &|_| None).unwrap();
        let mut book = sheet::csv::read("First", "First", &Default::default());
        for name in ["Second", "Third"] {
            let idx = book.add_sheet(name);
            book.sheets[idx].set_value(0, 0, sheet::Value::Text(name.into()));
        }
        let merge_dir = tempfile::tempdir().unwrap();
        let mut merge_inputs = Vec::new();
        for (ext, bytes) in [
            ("docx", docx::write(&word).unwrap()),
            ("pptx", pptx::write(&slides).unwrap()),
            ("xlsx", sheet::xlsx::write(&book).unwrap()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join(format!("source.{ext}"));
            fs::write(&source, &bytes).unwrap();
            let compressor = DocumentCompressor::for_test(dir.path());
            let mut media = crate::core::probe::probe_media(source.clone(), None).unwrap();
            let rendered = load(&source).unwrap();
            let layout = hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(rendered)).unwrap();
            let count = layout.pages().len() as u32;
            assert_eq!(count, 3, "{ext}");
            media.document_info.as_mut().unwrap().page_count = count;
            let mut ui = crate::app::document_ui_config::DocumentUiConfig {
                image_dpi: Some(36),
                quality: 80,
                ..Default::default()
            };
            ui.set_output("pdf", ext);
            ui.should_select_pages = true;
            ui.selected_pages = Some(vec![1, 3]);
            assert!(ui.reorder_pages(count, 3, 1, false));
            ui.rotate_page(3, 90);
            let run = |config: DocumentCompressionConfig| {
                let compressor = &compressor;
                Box::pin(async move {
                    compressor
                        .compress_document(&config, None, |_| {})
                        .await
                        .unwrap()
                })
            };
            let result = run(ui.to_domain_config(&media, false)).await;
            let merge_path = merge_dir.path().join(format!("{ext}.pdf"));
            fs::copy(&result.file_path, &merge_path).unwrap();
            merge_inputs.push(merge_path);
            let pdf = lopdf::Document::load(result.file_path).unwrap();
            let pages = pdf.get_pages();
            assert_eq!(pages.len(), 2, "{ext}");
            assert_eq!(
                pdf.get_dictionary(pages[&1])
                    .unwrap()
                    .get(b"Rotate")
                    .unwrap()
                    .as_i64()
                    .unwrap(),
                90
            );

            ui.split_pages = true;
            let split = run(ui.to_domain_config(&media, false))
                .await
                .page_outputs
                .unwrap();
            assert_eq!(
                split.iter().map(|p| p.original_page).collect::<Vec<_>>(),
                [3, 1]
            );
            for p in split {
                assert_eq!(
                    lopdf::Document::load(p.file_path)
                        .unwrap()
                        .get_pages()
                        .len(),
                    1
                );
            }

            for format in ["webp", "png", "jpg", "jpeg", "avif"] {
                ui.set_output(format, ext);
                assert!(!ui.should_select_pages);
                // Image contracts can still specify edits explicitly.
                ui.restore_history_edits(
                    &serde_json::json!({"modify": {"pages": [3, 1], "rotate": {"3": 90}}}),
                    count,
                );
                let images = run(ui.to_domain_config(&media, false))
                    .await
                    .page_outputs
                    .unwrap();
                assert_eq!(
                    images.iter().map(|p| p.original_page).collect::<Vec<_>>(),
                    [3, 1]
                );
                let mut dimensions = vec![];
                for p in images {
                    let decoded = dir.path().join(format!("decoded-{}.png", p.index));
                    let path = if format == "avif" {
                        let preview = p.thumbnail_path.as_ref().unwrap();
                        assert!(image::image_dimensions(preview).is_ok());
                        let mut decoder =
                            crate::core::tool_bundle::command_plain("ffmpeg").unwrap();
                        let output = decoder
                            .args(["-v", "error", "-i", &p.file_path, "-frames:v", "1"])
                            .arg(&decoded)
                            .output()
                            .unwrap();
                        assert!(
                            output.status.success(),
                            "{}",
                            String::from_utf8_lossy(&output.stderr)
                        );
                        decoded
                    } else {
                        p.file_path.clone().into()
                    };
                    dimensions.push(image::image_dimensions(path).unwrap());
                    fs::remove_file(&p.file_path).unwrap();
                }
                assert_eq!(
                    dimensions[0],
                    (dimensions[1].1, dimensions[1].0),
                    "{ext} {format}"
                );
            }
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }
        let merged = merge_dir.path().join("merged.pdf");
        crate::core::document::merge_pdf_files(&merge_inputs, &merged).unwrap();
        assert_eq!(lopdf::Document::load(merged).unwrap().get_pages().len(), 6);
    }

    #[test]
    fn formula_fallback_keeps_cached_values() {
        let mut book = sheet::csv::read("3,4", "Data", &Default::default());
        book.sheets[0].set_col_width(0, 9.);
        let cells = &mut book.sheets[0].rows.get_mut(&0).unwrap().cells;
        for cell in cells.values_mut() {
            cell.formula = Some("SUM(1,2,0)".into());
        }
        cells.get_mut(&1).unwrap().value = sheet::Value::Empty;
        prepare_sheet_preview(&mut book);
        assert_eq!(book.sheets[0].col_width(0), 9.);
        assert!(book.sheets[0].col_width(1) >= 13.);
        let cells = &book.sheets[0].rows[&0].cells;
        assert!(matches!(cells[&0].value, sheet::Value::Number(3.0)));
        assert!(matches!(&cells[&1].value, sheet::Value::Text(s) if s == "=SUM(1,2,0)"));
    }

    #[test]
    fn invalid_packages_return_an_error_for_the_icon_fallback() {
        for ext in ["docx", "pptx", "xlsx"] {
            assert!(convert(ext, b"invalid").is_err());
        }
    }
}

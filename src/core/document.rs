use super::document_progress::{quality_steps, weight, SearchProgress, Work};
use crate::core::domain::{
    CancelInProgressCompressionPayload, CustomEvents, DocumentBasicInfo,
    DocumentCompressionConfig, DocumentCompressionResult, DocumentMetadataConfig,
    DocumentPageOutput, DocumentTargetSize, ImageCompressionConfig,
};
use crate::core::image::ImageCompressor;
use crate::sys::fs::{get_file_metadata};
use flate2::{Compression, write::ZlibEncoder};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, ImageFormat, RgbImage, RgbaImage};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::core::host::AppHandle;

#[allow(dead_code)]
pub const EXTENSIONS: [&str; 4] = ["pdf", "docx", "pptx", "xlsx"];
#[allow(dead_code)]
pub const INPUT_ONLY_EXTENSIONS: [&str; 0] = [];

const MAX_DECOMPRESSED_STREAM_BYTES: usize = 256 * 1024 * 1024;
const MAX_FORM_RECURSION_DEPTH: usize = 16;
const MIN_JPEG_RECOMPRESS_PIXELS: u32 = 32 * 32;
const TARGET_SIZE_DPI_STEPS: [u32; 8] = [300, 150, 110, 72, 50, 36, 24, 16];
const TARGET_SIZE_MIN_QUALITY: u8 = 5;
const TARGET_SIZE_MAX_QUALITY: u8 = 95;
const TARGET_SIZE_CLOSE_ENOUGH_RATIO: f64 = 0.94;

const CANCELLED_ERROR: &str = "CANCELLED";
const ENCRYPTED_PDF_ERROR: &str = "Encrypted or password-protected PDF files cannot be compressed.";

#[derive(Clone, Copy, Debug)]
struct PdfOptimizeOptions {
    quality: u8,
    image_dpi: Option<u32>,
    is_lossless: bool,
    grayscale: bool,
    strip_metadata: bool,
    strip_annotations: bool,
    strip_bookmarks: bool,
    strip_thumbnails: bool,
}

#[derive(Clone, Copy, Debug)]
struct ImagePlacement {
    max_width_pt: f64,
    max_height_pt: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SupportedColorSpace {
    Rgb,
    Gray,
    Cmyk,
}

#[derive(Default)]
struct OptimizeOutcome {
    bytes: Vec<u8>,
}

/// Reads PDF `/Info` metadata dictionary entries (Title, Author, Subject, Keywords, Creator, etc.).
pub fn read_pdf_metadata(input_path: &Path) -> Result<BTreeMap<String, String>, String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read PDF file: {e}"))?;
    let doc = Document::load_mem(&bytes).map_err(|e| format!("Failed to parse PDF file: {e}"))?;
    let mut out = BTreeMap::new();
    let Ok(info_id) = doc.trailer.get(b"Info").and_then(Object::as_reference) else {
        return Ok(out);
    };
    let Ok(info_dict) = doc.get_dictionary(info_id) else {
        return Ok(out);
    };
    for (key, value) in info_dict.iter() {
        let key_str = String::from_utf8_lossy(key).into_owned();
        if let Ok(raw) = value.as_str() {
            let text = String::from_utf8_lossy(raw).trim().to_string();
            if !text.is_empty() {
                out.insert(key_str, text);
            }
        }
    }
    Ok(out)
}

/// Reads PDF structure, page count, page 1 dimensions, embedded image count, and encryption status.
pub fn inspect_pdf(input_path: &Path) -> Result<DocumentBasicInfo, String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read PDF file: {e}"))?;
    let doc = Document::load_mem(&bytes).map_err(|e| format!("Failed to parse PDF file: {e}"))?;

    if doc.is_encrypted() {
        return Err(ENCRYPTED_PDF_ERROR.to_string());
    }

    let pages = doc.get_pages();
    let page_count = pages.len() as u32;
    let (width_pt, height_pt) = pages
        .values()
        .next()
        .and_then(|&first_page_id| resolve_page_box_dimensions(&doc, first_page_id))
        .unwrap_or((612.0, 792.0));

    let image_count = doc
        .objects
        .values()
        .filter(|obj| match obj {
            Object::Stream(stream) => stream_has_name(&stream.dict, b"Subtype", b"Image"),
            _ => false,
        })
        .count() as u32;

    Ok(DocumentBasicInfo {
        page_count,
        width_pt,
        height_pt,
        image_count,
        pdf_version: doc.version.clone(),
        is_encrypted: false,
    })
}

/// Fast single-pass PDF import: reads the file once, parses lazily via `hayro` (avoiding eager
/// full-document `lopdf` parsing on 60+ MB PDFs), extracts basic info, and renders page 1 to a PNG.
pub fn inspect_and_render_pdf_for_import(
    input_path: &Path,
    output_png_path: &Path,
    max_long_side: u32,
) -> Result<(DocumentBasicInfo, Option<(u32, u32)>), String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read PDF file: {e}"))?;
    let pdf_version = parse_pdf_header_version(&bytes).unwrap_or_else(|| "1.4".to_string());

    let pdf = match Pdf::new(Arc::new(bytes)) {
        Ok(pdf) => pdf,
        Err(hayro::hayro_syntax::LoadPdfError::Decryption(_)) => {
            return Err(ENCRYPTED_PDF_ERROR.to_string());
        }
        Err(_) => {
            // Fall back to lopdf inspection if hayro cannot parse an unusual PDF
            let info = inspect_pdf(input_path)?;
            return Ok((info, None));
        }
    };

    let pages = pdf.pages();
    let page_count = pages.len() as u32;
    let Some(first_page) = pages.first() else {
        return Ok((
            DocumentBasicInfo {
                page_count: 0,
                width_pt: 612.0,
                height_pt: 792.0,
                image_count: 0,
                pdf_version,
                is_encrypted: false,
            },
            None,
        ));
    };

    let (page_w, page_h) = first_page.render_dimensions();
    let info = DocumentBasicInfo {
        page_count,
        width_pt: f64::from(page_w),
        height_pt: f64::from(page_h),
        image_count: 0,
        pdf_version,
        is_encrypted: false,
    };

    let rendered = render_hayro_page_to_png(first_page, output_png_path, max_long_side)?;
    Ok((info, rendered))
}

fn parse_pdf_header_version(bytes: &[u8]) -> Option<String> {
    let head = bytes.get(..bytes.len().min(64))?;
    let idx = head.windows(5).position(|w| w == b"%PDF-")?;
    let ver_bytes = head.get(idx + 5..)?;
    let ver: String = ver_bytes
        .iter()
        .take(6)
        .copied()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .map(char::from)
        .collect();
    (!ver.is_empty()).then_some(ver)
}

fn render_hayro_page_to_png(
    page: &hayro::hayro_syntax::page::Page<'_>,
    output_png_path: &Path,
    max_long_side: u32,
) -> Result<Option<(u32, u32)>, String> {
    let (page_w, page_h) = page.render_dimensions();
    let long_side = page_w.max(page_h).max(1.0);
    let scale = (max_long_side.max(64) as f32 / long_side).clamp(0.2, 4.0);

    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );

    let width = u32::from(pixmap.width());
    let height = u32::from(pixmap.height());
    if width == 0 || height == 0 {
        return Ok(None);
    }

    let mut raw = Vec::with_capacity(pixmap.data().len() * 4);
    for px in pixmap.data() {
        if px.a == 255 || px.a == 0 {
            raw.extend_from_slice(&[px.r, px.g, px.b, px.a]);
        } else {
            let alpha = 255.0 / f32::from(px.a);
            let unpremul = |c: u8| -> u8 { (f32::from(c) * alpha + 0.5).clamp(0.0, 255.0) as u8 };
            raw.extend_from_slice(&[unpremul(px.r), unpremul(px.g), unpremul(px.b), px.a]);
        }
    }
    let Some(img) = RgbaImage::from_raw(width, height, raw) else {
        return Ok(None);
    };
    if let Some(parent) = output_png_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create thumbnail directory: {e}"))?;
    }
    img.save_with_format(output_png_path, ImageFormat::Png)
        .map_err(|e| format!("Failed to save PDF thumbnail: {e}"))?;

    Ok(Some((width, height)))
}

/// Renders page 1 of a PDF into a PNG thumbnail bounded to `max_long_side` pixels.
/// Returns `Ok(None)` if the rasterizer cannot decode the file cleanly (without failing import).
#[allow(dead_code)]
pub fn render_pdf_thumbnail(
    input_path: &Path,
    output_png_path: &Path,
    max_long_side: u32,
) -> Result<Option<(u32, u32)>, String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read PDF for thumbnail: {e}"))?;
    let Ok(pdf) = Pdf::new(Arc::new(bytes)) else {
        return Ok(None);
    };
    let pages = pdf.pages();
    let Some(first_page) = pages.first() else {
        return Ok(None);
    };
    render_hayro_page_to_png(first_page, output_png_path, max_long_side)
}

/// Additive page-addressed variant (v36 audit): renders the page
/// at `page_index` (0-based) with the same hayro path; out of
/// range yields Ok(None) like an unreadable/empty document.
pub fn render_pdf_page_at(
    input_path: &Path,
    page_index: u32,
    output_png_path: &Path,
    max_long_side: u32,
) -> Result<Option<(u32, u32)>, String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read PDF for page render: {e}"))?;
    let Ok(pdf) = Pdf::new(Arc::new(bytes)) else {
        return Ok(None);
    };
    let pages = pdf.pages();
    let Some(page) = pages.get(page_index as usize) else {
        return Ok(None);
    };
    render_hayro_page_to_png(page, output_png_path, max_long_side)
}

fn check_cancelled(is_cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if is_cancelled() {
        return Err(CANCELLED_ERROR.to_string());
    }
    Ok(())
}

/// Applies per-page clockwise rotation deltas (in degrees, e.g. 90, 180, 270) to the
/// original 1-based page numbers of `doc`, preserving any existing `/Rotate` value.
fn apply_pdf_page_rotations(doc: &mut Document, page_rotations: &HashMap<u32, i32>) {
    let pages = doc.get_pages();
    for (&page_num, &delta) in page_rotations {
        let norm_delta = delta.rem_euclid(360);
        if norm_delta == 0 {
            continue;
        }
        let Some(&page_id) = pages.get(&page_num) else {
            continue;
        };
        let existing_rotate = read_inherited_page_rotate(doc, page_id);
        let next_rotate = (existing_rotate + norm_delta).rem_euclid(360);
        if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(page_id) {
            dict.set("Rotate", Object::Integer(i64::from(next_rotate)));
        }
    }
}

fn read_inherited_page_rotate(doc: &Document, page_id: ObjectId) -> i32 {
    let mut current = Some(page_id);
    let mut depth = 0;
    while let Some(id) = current {
        if depth > 32 {
            break;
        }
        depth += 1;
        let Ok(Object::Dictionary(dict)) = doc.get_object(id) else {
            break;
        };
        if let Ok(obj) = dict.get(b"Rotate") {
            if let Ok(val) = obj.as_i64() {
                return (val as i32).rem_euclid(360);
            }
        }
        current = dict
            .get(b"Parent")
            .ok()
            .and_then(|parent| parent.as_reference().ok());
    }
    0
}

fn dedup_pages_in_order(pages: &[u32], total_pages: u32) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut ordered = Vec::with_capacity(pages.len());
    for &p in pages {
        if p >= 1 && p <= total_pages && seen.insert(p) {
            ordered.push(p);
        }
    }
    ordered
}

/// The requested pages in order; a page the PDF does not have is an error, not a silent drop
fn checked_pages(pages: &[u32], total_pages: u32) -> Result<Vec<u32>, String> {
    if let Some(&missing) = pages.iter().find(|p| **p == 0 || **p > total_pages) {
        return Err(format!(
            "Page {missing} does not exist: the PDF has {total_pages} page{}.",
            if total_pages == 1 { "" } else { "s" }
        ));
    }
    let ordered = dedup_pages_in_order(pages, total_pages);
    if ordered.is_empty() {
        return Err("At least one page must be selected.".to_string());
    }
    Ok(ordered)
}

/// Filters and reorders the PDF's `/Pages` tree to match `keep_pages` (1-based original page
/// numbers) in the exact order given.
fn reorder_and_filter_pdf_pages(doc: &mut Document, keep_pages: &[u32]) -> Result<(), String> {
    let page_map = doc.get_pages();
    let total_pages = page_map.len() as u32;
    let ordered = checked_pages(keep_pages, total_pages)?;

    let is_identity = ordered.len() == total_pages as usize
        && ordered
            .iter()
            .enumerate()
            .all(|(i, &p)| p == (i as u32) + 1);
    if is_identity {
        return Ok(());
    }

    let catalog = doc
        .catalog()
        .map_err(|e| format!("Failed to read PDF catalog: {e}"))?;
    let pages_root_id = catalog
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|e| format!("Failed to locate PDF /Pages root: {e}"))?;

    let mut new_kids: Vec<Object> = Vec::with_capacity(ordered.len());
    for page_num in &ordered {
        if let Some(&page_id) = page_map.get(page_num) {
            // Preserve inherited /MediaBox and /Resources before reparenting to the root /Pages node
            if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                page_dict.set("Parent", Object::Reference(pages_root_id));
            }
            new_kids.push(Object::Reference(page_id));
        }
    }

    let new_count = new_kids.len() as i64;
    if let Ok(Object::Dictionary(pages_dict)) = doc.get_object_mut(pages_root_id) {
        pages_dict.set("Kids", Object::Array(new_kids));
        pages_dict.set("Count", Object::Integer(new_count));
    }

    doc.prune_objects();
    Ok(())
}

/// Core pure-Rust PDF optimization pass.
fn optimize_pdf_from_doc(
    base_doc: &Document,
    options: PdfOptimizeOptions,
    metadata: Option<&DocumentMetadataConfig>,
    selected_pages: Option<&[u32]>,
    page_rotations: Option<&HashMap<u32, i32>>,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &dyn Fn(f32),
) -> Result<OptimizeOutcome, String> {
    check_cancelled(is_cancelled)?;
    on_progress(1.0);

    let mut doc = base_doc.clone();
    if doc.is_encrypted() {
        return Err(ENCRYPTED_PDF_ERROR.to_string());
    }

    // Apply rotations before deleting pages so 1-based page numbers match the original PDF.
    if let Some(rotations) = page_rotations {
        if !rotations.is_empty() {
            apply_pdf_page_rotations(&mut doc, rotations);
        }
    }

    if let Some(keep_pages) = selected_pages {
        reorder_and_filter_pdf_pages(&mut doc, keep_pages)?;
    }

    if options.strip_metadata {
        strip_pdf_metadata(&mut doc);
    }
    if let Some(meta) = metadata {
        apply_pdf_metadata(&mut doc, meta);
    }

    if options.strip_annotations || options.strip_bookmarks || options.strip_thumbnails {
        strip_pdf_extras(
            &mut doc,
            options.strip_annotations,
            options.strip_bookmarks,
            options.strip_thumbnails,
        );
    }

    let smask_ids = collect_smask_object_ids(&doc);
    check_cancelled(is_cancelled)?;
    let placements = if options.image_dpi.is_some() {
        collect_image_placements(&doc)
    } else {
        HashMap::new()
    };

    on_progress(4.0);
    check_cancelled(is_cancelled)?;

    let streams: Vec<_> = doc.objects.iter().filter_map(|(&id, obj)| {
        let Object::Stream(stream) = obj else { return None };
        let image = stream_has_name(&stream.dict, b"Subtype", b"Image");
        let dimension = |key: &[u8]| {
            u32::try_from(stream.dict.get(key).ok()?.as_i64().ok()?).ok()
        };
        let pixels = if image {
            dimension(b"Width").zip(dimension(b"Height"))
                .map(|(w, h)| u64::from(w) * u64::from(h))
        } else {
            None
        };
        Some((id, image, weight(stream.content.len() as u64, image, pixels)))
    }).collect();
    let mut work = Work::new(streams.iter().map(|s| s.2).sum(), 4., 84., on_progress);
    for (id, image, cost) in streams {
        check_cancelled(is_cancelled)?;
        let progress = work.item(cost);
        if image {
            let placement = placements.get(&id).copied();
            let is_smask = smask_ids.contains(&id);
            optimize_image_object(&mut doc, id, options, placement, is_smask, &|fraction| {
                progress(fraction);
                !is_cancelled()
            });
            check_cancelled(is_cancelled)?;
        } else {
            optimize_non_image_stream(&mut doc, id);
        }
        progress(1.);
    }

    check_cancelled(is_cancelled)?;
    deduplicate_streams(&mut doc);
    check_cancelled(is_cancelled)?;
    doc.prune_objects();
    doc.renumber_objects();
    check_cancelled(is_cancelled)?;
    doc.compress();

    if parse_pdf_version(&doc.version) < (1, 5) {
        doc.version = "1.5".to_string();
    }

    on_progress(90.0);
    check_cancelled(is_cancelled)?;

    let save_options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(9)
        .build();
    let mut bytes = Vec::new();
    doc.save_with_options(&mut bytes, save_options)
        .map_err(|e| format!("Failed to serialize compressed PDF: {e}"))?;

    check_cancelled(is_cancelled)?;
    on_progress(100.0);
    Ok(OptimizeOutcome { bytes })
}

/// All page operations use the same layout as the preview, once per export.
fn load_pdf_source(input_path: &Path, is_cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    check_cancelled(is_cancelled)?;
    let bytes = if input_path.extension().and_then(|s| s.to_str())
        .is_some_and(crate::core::ooxml::is_ooxml_extension)
    {
        crate::core::office_preview::load_cancellable(input_path, is_cancelled)?
    } else {
        fs::read(input_path).map_err(|e| format!("Failed to read PDF file: {e}"))?
    };
    check_cancelled(is_cancelled)?;
    Ok(bytes)
}

/// Compresses a PDF file in-memory (either directly or iteratively targeting a byte budget).
pub fn compress_pdf_file(
    input_path: &Path,
    output_path: &Path,
    config: &DocumentCompressionConfig,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &dyn Fn(f32),
) -> Result<Option<bool>, String> {
    let source_bytes = load_pdf_source(input_path, is_cancelled)?;
    check_cancelled(is_cancelled)?;
    let base_doc =
        Document::load_mem(&source_bytes).map_err(|e| format!("Failed to parse PDF file: {e}"))?;
    if base_doc.is_encrypted() {
        return Err(ENCRYPTED_PDF_ERROR.to_string());
    }

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create PDF output directory: {e}"))?;
    }

    let is_lossless = config.is_lossless.unwrap_or(false);
    let grayscale = config.grayscale.unwrap_or(false);
    let strip_metadata = config.strip_metadata.unwrap_or(true);
    let strip_annotations = config.strip_annotations.unwrap_or(false);
    let strip_bookmarks = config.strip_bookmarks.unwrap_or(false);
    let strip_thumbnails = config.strip_thumbnails.unwrap_or(false);
    let base_options = PdfOptimizeOptions {
        quality: config.quality.clamp(1, 100),
        image_dpi: config.image_dpi,
        is_lossless,
        grayscale,
        strip_metadata,
        strip_annotations,
        strip_bookmarks,
        strip_thumbnails,
    };

    if let Some(ref target) = config.target_size {
        if is_lossless {
            return Err("Target size is not supported with lossless PDF compression.".to_string());
        }
        let target_bytes = target.size_in_bytes;
        let (best_bytes, reached) = compress_pdf_to_size(
            &base_doc,
            &source_bytes,
            target_bytes,
            base_options,
            config.metadata.as_ref(),
            config.selected_pages.as_deref(),
            config.page_rotations.as_ref(),
            is_cancelled,
            on_progress,
        )?;
        check_cancelled(is_cancelled)?;
        fs::write(output_path, best_bytes)
            .map_err(|e| format!("Failed to write compressed PDF: {e}"))?;
        on_progress(100.);
        return Ok(Some(reached));
    }

    let outcome = optimize_pdf_from_doc(
        &base_doc,
        base_options,
        config.metadata.as_ref(),
        config.selected_pages.as_deref(),
        config.page_rotations.as_ref(),
        is_cancelled,
        &|p| on_progress(p * 0.98),
    )?;

    let has_rotations = config
        .page_rotations
        .as_ref()
        .is_some_and(|r| r.values().any(|&deg| deg.rem_euclid(360) != 0));
    let has_structural_edits = strip_metadata
        || grayscale
        || strip_annotations
        || strip_bookmarks
        || strip_thumbnails
        || config.metadata.is_some()
        || config.selected_pages.is_some()
        || has_rotations;

    // In lossless mode with no edits requested, never emit a larger re-serialized copy.
    let final_bytes = if is_lossless && !has_structural_edits && outcome.bytes.len() > source_bytes.len() {
        source_bytes
    } else {
        outcome.bytes
    };

    check_cancelled(is_cancelled)?;
    fs::write(output_path, final_bytes)
        .map_err(|e| format!("Failed to write compressed PDF: {e}"))?;
    on_progress(100.);
    Ok(None)
}

fn compress_pdf_to_size(
    base_doc: &Document,
    _source_bytes: &[u8],
    target_bytes: u64,
    base_options: PdfOptimizeOptions,
    metadata: Option<&DocumentMetadataConfig>,
    selected_pages: Option<&[u32]>,
    page_rotations: Option<&HashMap<u32, i32>>,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &dyn Fn(f32),
) -> Result<(Vec<u8>, bool), String> {
    let initial_dpi = base_options.image_dpi;
    let mut dpi_candidates: Vec<Option<u32>> = vec![initial_dpi];
    for step_dpi in TARGET_SIZE_DPI_STEPS {
        if initial_dpi.is_none_or(|start| step_dpi < start) {
            dpi_candidates.push(Some(step_dpi));
        }
    }

    let mut best_fitting: Option<Vec<u8>> = None;
    let mut smallest_overall: Option<Vec<u8>> = None;
    let tiers = dpi_candidates.len();
    let steps = quality_steps(TARGET_SIZE_MIN_QUALITY + 1, TARGET_SIZE_MAX_QUALITY);
    let mut search = SearchProgress::default();

    for (tier_idx, dpi) in dpi_candidates.into_iter().enumerate() {
        check_cancelled(is_cancelled)?;

        // First probe minimum quality for this DPI tier so we don't waste binary-search steps when
        // only a lower DPI can possibly bring embedded images under `target_bytes`.
        let low_probe = optimize_pdf_from_doc(
            base_doc,
            PdfOptimizeOptions {
                quality: TARGET_SIZE_MIN_QUALITY,
                image_dpi: dpi,
                is_lossless: false,
                ..base_options
            },
            metadata,
            selected_pages,
            page_rotations,
            is_cancelled,
            &search.probe(tiers - tier_idx + steps, on_progress),
        )?;

        update_smallest(&mut smallest_overall, &low_probe.bytes);

        if low_probe.bytes.len() as u64 > target_bytes {
            // Even lowest quality at this DPI is too big; advance to next lower DPI tier.
            continue;
        }

        // At this DPI, lowest quality fits! Binary search highest quality `<= target_bytes`.
        update_best_fitting(&mut best_fitting, low_probe.bytes, target_bytes);

        let mut low = TARGET_SIZE_MIN_QUALITY.saturating_add(1);
        let mut high = TARGET_SIZE_MAX_QUALITY;
        while low <= high {
            check_cancelled(is_cancelled)?;
            let mid = low + (high - low) / 2;
            let probe = optimize_pdf_from_doc(
                base_doc,
                PdfOptimizeOptions {
                    quality: mid,
                    image_dpi: dpi,
                    is_lossless: false,
                    ..base_options
                },
                metadata,
                selected_pages,
                page_rotations,
                is_cancelled,
                &search.probe(quality_steps(low, high), on_progress),
            )?;
            let probe_size = probe.bytes.len() as u64;
            update_smallest(&mut smallest_overall, &probe.bytes);

            if probe_size <= target_bytes {
                let ratio = probe_size as f64 / target_bytes.max(1) as f64;
                update_best_fitting(&mut best_fitting, probe.bytes, target_bytes);
                if ratio >= TARGET_SIZE_CLOSE_ENOUGH_RATIO {
                    break;
                }
                low = mid.saturating_add(1);
            } else {
                if mid == 0 {
                    break;
                }
                high = mid - 1;
            }
        }

        if let Some(fitting) = best_fitting {
            return Ok((fitting, true));
        }
    }

    let fallback = smallest_overall.ok_or_else(|| "Failed to produce PDF output.".to_string())?;
    let reached = fallback.len() as u64 <= target_bytes;
    Ok((fallback, reached))
}

fn update_smallest(slot: &mut Option<Vec<u8>>, candidate: &[u8]) {
    if slot.as_ref().is_none_or(|cur| candidate.len() < cur.len()) {
        *slot = Some(candidate.to_vec());
    }
}

fn update_best_fitting(slot: &mut Option<Vec<u8>>, candidate: Vec<u8>, target_bytes: u64) {
    let candidate_len = candidate.len() as u64;
    if candidate_len <= target_bytes
        && slot
            .as_ref()
            .is_none_or(|cur| candidate_len >= cur.len() as u64)
    {
        *slot = Some(candidate);
    }
}

fn resolve_page_box_dimensions(doc: &Document, page_id: ObjectId) -> Option<(f64, f64)> {
    let mut current_id = Some(page_id);
    for _ in 0..16 {
        let id = current_id?;
        let dict = doc.get_dictionary(id).ok()?;
        let box_obj = dict.get(b"CropBox").or_else(|_| dict.get(b"MediaBox"));
        if let Ok(arr) = box_obj.and_then(Object::as_array) {
            if arr.len() == 4 {
                if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                    obj_to_f64(&arr[0]),
                    obj_to_f64(&arr[1]),
                    obj_to_f64(&arr[2]),
                    obj_to_f64(&arr[3]),
                ) {
                    let mut w = (x1 - x0).abs();
                    let mut h = (y1 - y0).abs();
                    let rotate = resolve_page_rotate(doc, page_id).unwrap_or(0);
                    if rotate % 180 == 90 {
                        std::mem::swap(&mut w, &mut h);
                    }
                    if w > 0.0 && h > 0.0 {
                        return Some((w, h));
                    }
                }
            }
        }
        current_id = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    None
}

fn resolve_page_rotate(doc: &Document, page_id: ObjectId) -> Option<i64> {
    let mut current_id = Some(page_id);
    for _ in 0..16 {
        let id = current_id?;
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(rot) = dict.get(b"Rotate").and_then(Object::as_i64) {
            return Some(rot.rem_euclid(360));
        }
        current_id = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    None
}

fn obj_to_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Real(v) => Some(f64::from(*v)),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn stream_has_name(dict: &Dictionary, key: &[u8], expected: &[u8]) -> bool {
    dict.get(key)
        .and_then(Object::as_name)
        .is_ok_and(|name| name == expected)
}

fn strip_pdf_metadata(doc: &mut Document) {
    doc.trailer.remove(b"Info");
    if let Ok(root_id) = doc.trailer.get(b"Root").and_then(Object::as_reference) {
        if let Ok(root_dict) = doc.get_dictionary_mut(root_id) {
            root_dict.remove(b"Metadata");
            root_dict.remove(b"PieceInfo");
        }
    }

    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    for page_id in page_ids {
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.remove(b"Metadata");
            page_dict.remove(b"PieceInfo");
        }
    }
}

fn strip_pdf_extras(
    doc: &mut Document,
    strip_annotations: bool,
    strip_bookmarks: bool,
    strip_thumbnails: bool,
) {
    if strip_bookmarks {
        if let Ok(root_id) = doc.trailer.get(b"Root").and_then(Object::as_reference) {
            if let Ok(root_dict) = doc.get_dictionary_mut(root_id) {
                root_dict.remove(b"Outlines");
            }
        }
    }

    if strip_annotations || strip_thumbnails {
        let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
        for page_id in page_ids {
            if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
                if strip_annotations {
                    page_dict.remove(b"Annots");
                }
                if strip_thumbnails {
                    page_dict.remove(b"Thumb");
                }
            }
        }
    }
}

fn apply_pdf_metadata(doc: &mut Document, meta: &DocumentMetadataConfig) {
    let pairs = [
        ("Title", meta.title.as_deref()),
        ("Author", meta.author.as_deref()),
        ("Subject", meta.subject.as_deref()),
        ("Keywords", meta.keywords.as_deref()),
    ];
    let has_any = pairs.iter().any(|(_, v)| v.is_some_and(|s| !s.is_empty()));
    if !has_any {
        return;
    }

    let info_id = if let Ok(id) = doc.trailer.get(b"Info").and_then(Object::as_reference) {
        Some(id)
    } else if pairs
        .iter()
        .any(|(_, v)| v.is_some_and(|s| !s.trim().is_empty()))
    {
        let new_id = doc.add_object(Object::Dictionary(Dictionary::new()));
        doc.trailer.set("Info", Object::Reference(new_id));
        Some(new_id)
    } else {
        None
    };

    if let Some(info_id) = info_id {
        if let Ok(info_dict) = doc.get_dictionary_mut(info_id) {
            for (key, value) in pairs {
                let Some(raw) = value.filter(|s| !s.is_empty()) else {
                    continue;
                };
                if raw.trim().is_empty() {
                    // Whitespace-only clears the field (matches video/audio `metadata.removeHint`)
                    info_dict.remove(key.as_bytes());
                } else {
                    info_dict.set(key, Object::string_literal(raw.trim()));
                }
            }
        }
    }
}

fn collect_smask_object_ids(doc: &Document) -> HashSet<ObjectId> {
    let mut smasks = HashSet::new();
    for obj in doc.objects.values() {
        if let Object::Stream(stream) = obj {
            if stream_has_name(&stream.dict, b"Subtype", b"Image") {
                if let Ok(smask_id) = stream.dict.get(b"SMask").and_then(Object::as_reference) {
                    smasks.insert(smask_id);
                }
            }
        }
    }
    smasks
}

fn collect_image_placements(doc: &Document) -> HashMap<ObjectId, ImagePlacement> {
    let mut placements = HashMap::new();
    let pages = doc.get_pages();

    for page_id in pages.into_values() {
        let content_bytes = doc.get_page_content(page_id);
        if content_bytes.is_empty() {
            continue;
        }
        let Ok(content) = Content::decode(&content_bytes) else {
            continue;
        };
        let xobjects = collect_page_xobjects(doc, page_id);
        let mut visited_forms = HashSet::new();
        walk_operations(
            doc,
            &content.operations,
            &xobjects,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            &mut placements,
            &mut visited_forms,
            0,
        );
    }

    placements
}

fn collect_page_xobjects(doc: &Document, page_id: ObjectId) -> HashMap<Vec<u8>, ObjectId> {
    let mut map = HashMap::new();
    let Ok((direct_res, inherited_ids)) = doc.get_page_resources(page_id) else {
        return map;
    };

    for res_id in inherited_ids.into_iter().rev() {
        if let Ok(res_dict) = doc.get_dictionary(res_id) {
            extract_xobjects_from_resources_dict(doc, res_dict, &mut map);
        }
    }
    if let Some(res_dict) = direct_res {
        extract_xobjects_from_resources_dict(doc, res_dict, &mut map);
    }

    map
}

fn extract_xobjects_from_resources_dict(
    doc: &Document,
    resources_dict: &Dictionary,
    out: &mut HashMap<Vec<u8>, ObjectId>,
) {
    let Ok(xobj_entry) = resources_dict.get(b"XObject") else {
        return;
    };
    let xobj_dict = match xobj_entry {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    };
    let Some(xobj_dict) = xobj_dict else {
        return;
    };
    for (name, val) in xobj_dict.iter() {
        if let Ok(target_id) = val.as_reference() {
            out.insert(name.clone(), target_id);
        }
    }
}

fn mul_row_matrix(m: [f64; 6], ctm: [f64; 6]) -> [f64; 6] {
    [
        m[0] * ctm[0] + m[1] * ctm[2],
        m[0] * ctm[1] + m[1] * ctm[3],
        m[2] * ctm[0] + m[3] * ctm[2],
        m[2] * ctm[1] + m[3] * ctm[3],
        m[4] * ctm[0] + m[5] * ctm[2] + ctm[4],
        m[4] * ctm[1] + m[5] * ctm[3] + ctm[5],
    ]
}

fn walk_operations(
    doc: &Document,
    operations: &[lopdf::content::Operation],
    xobjects: &HashMap<Vec<u8>, ObjectId>,
    initial_ctm: [f64; 6],
    placements: &mut HashMap<ObjectId, ImagePlacement>,
    visited_forms: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth > MAX_FORM_RECURSION_DEPTH {
        return;
    }

    let mut stack: Vec<[f64; 6]> = Vec::new();
    let mut ctm = initial_ctm;

    for op in operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => {
                if let Some(prev) = stack.pop() {
                    ctm = prev;
                }
            }
            "cm" if op.operands.len() == 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_to_f64(&op.operands[0]),
                    obj_to_f64(&op.operands[1]),
                    obj_to_f64(&op.operands[2]),
                    obj_to_f64(&op.operands[3]),
                    obj_to_f64(&op.operands[4]),
                    obj_to_f64(&op.operands[5]),
                ) {
                    ctm = mul_row_matrix([a, b, c, d, e, f], ctm);
                }
            }
            "Do" if !op.operands.is_empty() => {
                let Ok(name) = op.operands[0].as_name() else {
                    continue;
                };
                let Some(&target_id) = xobjects.get(name) else {
                    continue;
                };
                let Ok(Object::Stream(stream)) = doc.get_object(target_id) else {
                    continue;
                };

                if stream_has_name(&stream.dict, b"Subtype", b"Image") {
                    let width_pt = ctm[0].hypot(ctm[1]);
                    let height_pt = ctm[2].hypot(ctm[3]);
                    if width_pt > 0.0 && height_pt > 0.0 {
                        placements
                            .entry(target_id)
                            .and_modify(|entry| {
                                entry.max_width_pt = entry.max_width_pt.max(width_pt);
                                entry.max_height_pt = entry.max_height_pt.max(height_pt);
                            })
                            .or_insert(ImagePlacement {
                                max_width_pt: width_pt,
                                max_height_pt: height_pt,
                            });
                    }
                } else if stream_has_name(&stream.dict, b"Subtype", b"Form")
                    && visited_forms.insert(target_id)
                {
                    let form_matrix = resolve_form_matrix(&stream.dict);
                    let form_ctm = mul_row_matrix(form_matrix, ctm);
                    let mut form_xobjects = xobjects.clone();
                    if let Ok(res_entry) = stream.dict.get(b"Resources") {
                        let res_dict = match res_entry {
                            Object::Dictionary(d) => Some(d),
                            Object::Reference(id) => doc.get_dictionary(*id).ok(),
                            _ => None,
                        };
                        if let Some(d) = res_dict {
                            extract_xobjects_from_resources_dict(doc, d, &mut form_xobjects);
                        }
                    }
                    if let Ok(form_bytes) =
                        stream.decompressed_content_with_limit(MAX_DECOMPRESSED_STREAM_BYTES)
                    {
                        if let Ok(form_content) = Content::decode(&form_bytes) {
                            walk_operations(
                                doc,
                                &form_content.operations,
                                &form_xobjects,
                                form_ctm,
                                placements,
                                visited_forms,
                                depth + 1,
                            );
                        }
                    }
                    visited_forms.remove(&target_id);
                }
            }
            _ => {}
        }
    }
}

fn resolve_form_matrix(dict: &Dictionary) -> [f64; 6] {
    if let Ok(arr) = dict.get(b"Matrix").and_then(Object::as_array) {
        if arr.len() == 6 {
            if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                obj_to_f64(&arr[0]),
                obj_to_f64(&arr[1]),
                obj_to_f64(&arr[2]),
                obj_to_f64(&arr[3]),
                obj_to_f64(&arr[4]),
                obj_to_f64(&arr[5]),
            ) {
                return [a, b, c, d, e, f];
            }
        }
    }
    [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
}

fn resolve_supported_color_space(doc: &Document, dict: &Dictionary) -> Option<SupportedColorSpace> {
    let cs_obj = dict.get(b"ColorSpace").ok()?;
    resolve_color_space_object(doc, cs_obj, 0)
}

fn resolve_color_space_object(
    doc: &Document,
    obj: &Object,
    depth: usize,
) -> Option<SupportedColorSpace> {
    if depth > 4 {
        return None;
    }
    match obj {
        Object::Name(name) => match name.as_slice() {
            b"DeviceRGB" | b"RGB" => Some(SupportedColorSpace::Rgb),
            b"DeviceGray" | b"G" => Some(SupportedColorSpace::Gray),
            b"DeviceCMYK" | b"CMYK" => Some(SupportedColorSpace::Cmyk),
            _ => None,
        },
        Object::Reference(id) => doc
            .get_object(*id)
            .ok()
            .and_then(|inner| resolve_color_space_object(doc, inner, depth + 1)),
        Object::Array(arr) => {
            let first = arr.first().and_then(|o| o.as_name().ok())?;
            if first == b"ICCBased" {
                let profile_obj = arr.get(1)?;
                let profile_id = profile_obj.as_reference().ok()?;
                let Object::Stream(icc_stream) = doc.get_object(profile_id).ok()? else {
                    return None;
                };
                return match icc_stream.dict.get(b"N").and_then(Object::as_i64).ok() {
                    Some(3) => Some(SupportedColorSpace::Rgb),
                    Some(1) => Some(SupportedColorSpace::Gray),
                    Some(4) => Some(SupportedColorSpace::Cmyk),
                    _ => None,
                };
            }
            None
        }
        _ => None,
    }
}

fn optimize_non_image_stream(doc: &mut Document, id: ObjectId) {
    let Some(Object::Stream(stream)) = doc.objects.get(&id) else {
        return;
    };

    // Never touch streams already using binary media codecs or object/xref internal streams.
    if let Ok(filters) = stream.filters() {
        for filter in &filters {
            if matches!(
                *filter,
                b"DCTDecode" | b"DCT" | b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF"
            ) {
                return;
            }
        }
        // Keep predictor-filtered streams intact unless Flate recompression without predictor beats them.
    }

    let orig_len = stream.content.len();
    let is_plain = stream.dict.get(b"Filter").is_err();
    let Ok(raw) = stream.decompressed_content_with_limit(MAX_DECOMPRESSED_STREAM_BYTES) else {
        return;
    };
    if raw.is_empty() {
        return;
    }

    let Ok(compressed) = zlib_compress_best(&raw) else {
        return;
    };

    if (is_plain && compressed.len() < raw.len()) || (!is_plain && compressed.len() < orig_len) {
        if let Some(Object::Stream(mut_stream)) = doc.objects.get_mut(&id) {
            mut_stream.dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            mut_stream.dict.remove(b"DecodeParms");
            mut_stream.set_content(compressed);
            mut_stream.allows_compression = false;
        }
    }
}

fn optimize_image_object(
    doc: &mut Document,
    id: ObjectId,
    options: PdfOptimizeOptions,
    placement: Option<ImagePlacement>,
    is_smask: bool,
    progress: &dyn Fn(f32) -> bool,
) {
    let color_space = {
        let Some(Object::Stream(stream)) = doc.objects.get(&id) else {
            return;
        };
        // Leave special masks and unusual bit depths lossless / untouched.
        if stream.dict.get(b"ImageMask").and_then(Object::as_bool).unwrap_or(false)
            || stream.dict.get(b"Mask").is_ok()
            || stream.dict.get(b"Decode").is_ok()
        {
            optimize_non_image_stream(doc, id);
            return;
        }
        let bpc = stream
            .dict
            .get(b"BitsPerComponent")
            .and_then(Object::as_i64)
            .unwrap_or(8);
        if bpc != 8 {
            optimize_non_image_stream(doc, id);
            return;
        }
        match resolve_supported_color_space(doc, &stream.dict) {
            Some(cs) => cs,
            None => {
                optimize_non_image_stream(doc, id);
                return;
            }
        }
    };

    let Some(Object::Stream(stream)) = doc.objects.get(&id) else {
        return;
    };

    let Ok(width_i64) = stream.dict.get(b"Width").and_then(Object::as_i64) else {
        return;
    };
    let Ok(height_i64) = stream.dict.get(b"Height").and_then(Object::as_i64) else {
        return;
    };
    if width_i64 <= 0 || height_i64 <= 0 {
        return;
    }
    let orig_w = width_i64 as u32;
    let orig_h = height_i64 as u32;

    let filters = stream.filters().unwrap_or_default();
    let is_dct = filters.len() == 1 && matches!(filters[0], b"DCTDecode" | b"DCT");
    let has_specialized_codec = filters
        .iter()
        .any(|f| matches!(*f, b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF"));

    if has_specialized_codec {
        return;
    }

    let (target_w, target_h) = compute_target_image_dimensions(orig_w, orig_h, options.image_dpi, placement);
    let will_downsample = target_w < orig_w || target_h < orig_h;
    let convert_to_gray =
        options.grayscale && !is_smask && color_space != SupportedColorSpace::Gray;
    let target_color_space = if convert_to_gray {
        SupportedColorSpace::Gray
    } else if color_space == SupportedColorSpace::Cmyk {
        SupportedColorSpace::Rgb
    } else {
        color_space
    };
    let needs_color_space_update =
        convert_to_gray || color_space == SupportedColorSpace::Cmyk;
    let orig_stream_len = stream.content.len();

    // Soft masks (alpha channels) stay crisp as lossless Flate; only downsample when DPI demands it.
    if is_smask || options.is_lossless {
        if is_dct && !will_downsample && !convert_to_gray {
            return;
        }
        if !will_downsample && !convert_to_gray {
            optimize_non_image_stream(doc, id);
            return;
        }
        let Ok(dyn_img) = decode_pdf_image_to_dynamic(stream, orig_w, orig_h, color_space, is_dct) else {
            optimize_non_image_stream(doc, id);
            return;
        };
        if !progress(0.2) { return; }
        let resized = if will_downsample {
            dyn_img.resize_exact(target_w, target_h, FilterType::Lanczos3)
        } else {
            dyn_img
        };
        if !progress(0.6) { return; }
        let raw_samples = dynamic_to_raw_samples(&resized, target_color_space);
        let Ok(flate_bytes) = zlib_compress_best(&raw_samples) else {
            return;
        };
        if convert_to_gray || flate_bytes.len() < orig_stream_len {
            if let Some(Object::Stream(mut_stream)) = doc.objects.get_mut(&id) {
                mut_stream.dict.set("Width", target_w as i64);
                mut_stream.dict.set("Height", target_h as i64);
                mut_stream.dict.set("BitsPerComponent", 8i64);
                if needs_color_space_update {
                    let cs_name = match target_color_space {
                        SupportedColorSpace::Gray => b"DeviceGray".to_vec(),
                        _ => b"DeviceRGB".to_vec(),
                    };
                    mut_stream.dict.set("ColorSpace", Object::Name(cs_name));
                }
                mut_stream
                    .dict
                    .set("Filter", Object::Name(b"FlateDecode".to_vec()));
                mut_stream.dict.remove(b"DecodeParms");
                mut_stream.set_content(flate_bytes);
                mut_stream.allows_compression = false;
            }
        }
        return;
    }

    // Tiny images (spacers, 1px gradients, small icons) look better & pack tighter as Flate than JPEG.
    if u64::from(orig_w) * u64::from(orig_h) < u64::from(MIN_JPEG_RECOMPRESS_PIXELS)
        && !will_downsample
        && !convert_to_gray
    {
        optimize_non_image_stream(doc, id);
        return;
    }

    let Ok(dyn_img) = decode_pdf_image_to_dynamic(stream, orig_w, orig_h, color_space, is_dct) else {
        optimize_non_image_stream(doc, id);
        return;
    };

    if !progress(0.2) { return; }
    let candidate_img = if will_downsample {
        dyn_img.resize_exact(target_w, target_h, FilterType::Lanczos3)
    } else {
        dyn_img
    };

    if !progress(0.5) { return; }
    let Ok(jpeg_bytes) = encode_dynamic_to_jpeg(&candidate_img, target_color_space, options.quality) else {
        optimize_non_image_stream(doc, id);
        return;
    };

    // Also try lossless Flate at the candidate dimensions so vector-like screenshots don't accidentally
    // swell when JPEG isn't optimal.
    let raw_samples = dynamic_to_raw_samples(&candidate_img, target_color_space);
    if !progress(0.7) { return; }
    let flate_candidate = zlib_compress_best(&raw_samples).ok();

    let (best_bytes, best_filter) = match flate_candidate {
        Some(ref flate) if flate.len() < jpeg_bytes.len() => (flate.as_slice(), b"FlateDecode".as_slice()),
        _ => (jpeg_bytes.as_slice(), b"DCTDecode".as_slice()),
    };

    if convert_to_gray || best_bytes.len() < orig_stream_len {
        if let Some(Object::Stream(mut_stream)) = doc.objects.get_mut(&id) {
            mut_stream.dict.set("Width", target_w as i64);
            mut_stream.dict.set("Height", target_h as i64);
            mut_stream.dict.set("BitsPerComponent", 8i64);
            if convert_to_gray {
                mut_stream
                    .dict
                    .set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
            }
            mut_stream.dict.set("Filter", Object::Name(best_filter.to_vec()));
            mut_stream.dict.remove(b"DecodeParms");
            mut_stream.set_content(best_bytes.to_vec());
            mut_stream.allows_compression = false;
        }
    }
}

fn compute_target_image_dimensions(
    orig_w: u32,
    orig_h: u32,
    image_dpi: Option<u32>,
    placement: Option<ImagePlacement>,
) -> (u32, u32) {
    let (Some(dpi), Some(place)) = (image_dpi, placement) else {
        return (orig_w, orig_h);
    };
    if dpi == 0 || place.max_width_pt <= 0.0 || place.max_height_pt <= 0.0 {
        return (orig_w, orig_h);
    }

    let req_w = ((place.max_width_pt / 72.0) * f64::from(dpi)).ceil().max(1.0) as u32;
    let req_h = ((place.max_height_pt / 72.0) * f64::from(dpi)).ceil().max(1.0) as u32;

    // Avoid resampling images that are already within ~10% of the target DPI.
    let exceeds_w = u64::from(orig_w) * 10 > u64::from(req_w) * 11;
    let exceeds_h = u64::from(orig_h) * 10 > u64::from(req_h) * 11;
    if !exceeds_w && !exceeds_h {
        return (orig_w, orig_h);
    }

    (req_w.clamp(1, orig_w), req_h.clamp(1, orig_h))
}

fn has_adobe_app14_marker(jpeg: &[u8]) -> bool {
    let head = &jpeg[..jpeg.len().min(8192)];
    head.windows(6).any(|w| w == b"Adobe\0")
}

fn decode_pdf_image_to_dynamic(
    stream: &Stream,
    width: u32,
    height: u32,
    color_space: SupportedColorSpace,
    is_dct: bool,
) -> Result<DynamicImage, String> {
    if is_dct {
        if color_space == SupportedColorSpace::Cmyk {
            use zune_jpeg::zune_core::colorspace::ColorSpace;
            use zune_jpeg::zune_core::options::DecoderOptions;

            let mut header_decoder = zune_jpeg::JpegDecoder::new(&stream.content);
            header_decoder
                .decode_headers()
                .map_err(|e| format!("Failed to read CMYK JPEG headers: {e:?}"))?;
            let input_cs = header_decoder
                .get_input_colorspace()
                .unwrap_or(ColorSpace::CMYK);
            let out_cs = if input_cs == ColorSpace::YCCK {
                ColorSpace::YCCK
            } else {
                ColorSpace::CMYK
            };

            let opts = DecoderOptions::default().jpeg_set_out_colorspace(out_cs);
            let mut decoder = zune_jpeg::JpegDecoder::new_with_options(&stream.content, opts);
            let raw = decoder
                .decode()
                .map_err(|e| format!("Failed to decode CMYK/YCCK JPEG PDF XObject: {e:?}"))?;
            let (dec_w, dec_h) = decoder
                .dimensions()
                .ok_or_else(|| "Missing CMYK JPEG dimensions".to_string())?;
            let adobe_inverted = has_adobe_app14_marker(&stream.content);
            let mut rgb = Vec::with_capacity(dec_w * dec_h * 3);

            for chunk in raw.chunks_exact(4) {
                let (c, m, y, k) = if out_cs == ColorSpace::YCCK {
                    // Convert YCbCr -> RGB first; in Adobe YCCK, those RGB values ARE inverted (C, M, Y)
                    let y_val = f32::from(chunk[0]);
                    let cb = f32::from(chunk[1]) - 128.0;
                    let cr = f32::from(chunk[2]) - 128.0;
                    let r_ycc = (y_val + 1.402 * cr).clamp(0.0, 255.0) as u32;
                    let g_ycc = (y_val - 0.344136 * cb - 0.714136 * cr).clamp(0.0, 255.0) as u32;
                    let b_ycc = (y_val + 1.772 * cb).clamp(0.0, 255.0) as u32;
                    let k_raw = u32::from(chunk[3]);
                    if adobe_inverted {
                        (r_ycc, g_ycc, b_ycc, 255 - k_raw)
                    } else {
                        (255 - r_ycc, 255 - g_ycc, 255 - b_ycc, 255 - k_raw)
                    }
                } else if adobe_inverted {
                    // Adobe APP14 CMYK: 255 = no ink, 0 = full ink
                    (
                        u32::from(chunk[0]),
                        u32::from(chunk[1]),
                        u32::from(chunk[2]),
                        u32::from(chunk[3]),
                    )
                } else {
                    // Standard PDF DeviceCMYK: 0 = no ink, 255 = full ink
                    (
                        255u32 - u32::from(chunk[0]),
                        255u32 - u32::from(chunk[1]),
                        255u32 - u32::from(chunk[2]),
                        255u32 - u32::from(chunk[3]),
                    )
                };
                rgb.push(((c * k) / 255) as u8);
                rgb.push(((m * k) / 255) as u8);
                rgb.push(((y * k) / 255) as u8);
            }
            return RgbImage::from_raw(dec_w as u32, dec_h as u32, rgb)
                .map(DynamicImage::ImageRgb8)
                .ok_or_else(|| "Invalid CMYK JPEG RGB buffer".to_string());
        }
        return image::load_from_memory_with_format(&stream.content, ImageFormat::Jpeg)
            .map_err(|e| format!("Failed to decode JPEG PDF XObject: {e}"));
    }

    let decoded = stream
        .decompressed_content_with_limit(MAX_DECOMPRESSED_STREAM_BYTES)
        .map_err(|e| format!("Failed to decompress PDF image stream: {e}"))?;

    let channels = match color_space {
        SupportedColorSpace::Rgb => 3usize,
        SupportedColorSpace::Gray => 1usize,
        SupportedColorSpace::Cmyk => 4usize,
    };
    let expected_len = width as usize * height as usize * channels;
    if decoded.len() < expected_len {
        return Err(format!(
            "PDF image buffer shorter than expected ({} < {})",
            decoded.len(),
            expected_len
        ));
    }

    match color_space {
        SupportedColorSpace::Rgb => RgbImage::from_raw(width, height, decoded[..expected_len].to_vec())
            .map(DynamicImage::ImageRgb8)
            .ok_or_else(|| "Invalid RGB dimensions".to_string()),
        SupportedColorSpace::Gray => {
            GrayImage::from_raw(width, height, decoded[..expected_len].to_vec())
                .map(DynamicImage::ImageLuma8)
                .ok_or_else(|| "Invalid Grayscale dimensions".to_string())
        }
        SupportedColorSpace::Cmyk => {
            let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
            for chunk in decoded[..expected_len].chunks_exact(4) {
                let c = 255u32 - u32::from(chunk[0]);
                let m = 255u32 - u32::from(chunk[1]);
                let y = 255u32 - u32::from(chunk[2]);
                let k = 255u32 - u32::from(chunk[3]);
                rgb.push(((c * k) / 255) as u8);
                rgb.push(((m * k) / 255) as u8);
                rgb.push(((y * k) / 255) as u8);
            }
            RgbImage::from_raw(width, height, rgb)
                .map(DynamicImage::ImageRgb8)
                .ok_or_else(|| "Invalid CMYK dimensions".to_string())
        }
    }
}

fn dynamic_to_raw_samples(img: &DynamicImage, color_space: SupportedColorSpace) -> Vec<u8> {
    match color_space {
        SupportedColorSpace::Rgb | SupportedColorSpace::Cmyk => img.to_rgb8().into_raw(),
        SupportedColorSpace::Gray => img.to_luma8().into_raw(),
    }
}

fn encode_dynamic_to_jpeg(
    img: &DynamicImage,
    color_space: SupportedColorSpace,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
    match color_space {
        SupportedColorSpace::Rgb | SupportedColorSpace::Cmyk => {
            let rgb = img.to_rgb8();
            encoder
                .encode_image(&rgb)
                .map_err(|e| format!("Failed to encode RGB JPEG: {e}"))?;
        }
        SupportedColorSpace::Gray => {
            let gray = img.to_luma8();
            encoder
                .encode_image(&gray)
                .map_err(|e| format!("Failed to encode Grayscale JPEG: {e}"))?;
        }
    }
    Ok(out)
}

fn zlib_compress_best(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(raw)
        .map_err(|e| format!("Flate compression failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("Flate finish failed: {e}"))
}

fn parse_pdf_version(version: &str) -> (u32, u32) {
    let mut parts = version.split('.');
    let major = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(1);
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(4);
    (major, minor)
}

fn deduplicate_streams(doc: &mut Document) {
    let mut seen: HashMap<[u8; 32], ObjectId> = HashMap::new();
    let mut remap: HashMap<ObjectId, ObjectId> = HashMap::new();

    let ordered_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in ordered_ids {
        let Some(Object::Stream(stream)) = doc.objects.get(&id) else {
            continue;
        };
        let digest = hash_stream_signature(stream);
        if let Some(&canonical_id) = seen.get(&digest) {
            if canonical_id != id {
                remap.insert(id, canonical_id);
            }
        } else {
            seen.insert(digest, id);
        }
    }

    if remap.is_empty() {
        return;
    }

    for object in doc.objects.values_mut() {
        rewrite_references(object, &remap);
    }
    rewrite_references_in_dict(&mut doc.trailer, &remap);
}

fn hash_stream_signature(stream: &Stream) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((stream.content.len() as u64).to_le_bytes());
    hasher.update(&stream.content);

    // Hash dictionary canonically excluding `/Length` so identical streams match regardless of key order.
    let mut entries: BTreeMap<&[u8], &Object> = BTreeMap::new();
    for (k, v) in stream.dict.iter() {
        if k.as_slice() != b"Length" {
            entries.insert(k.as_slice(), v);
        }
    }
    for (k, v) in entries {
        hasher.update((k.len() as u32).to_le_bytes());
        hasher.update(k);
        hash_object_value(&mut hasher, v);
    }

    hasher.finalize().into()
}

fn hash_object_value(hasher: &mut Sha256, obj: &Object) {
    match obj {
        Object::Null => hasher.update(b"N"),
        Object::Boolean(b) => hasher.update(if *b { b"B1" } else { b"B0" }),
        Object::Integer(i) => {
            hasher.update(b"I");
            hasher.update(i.to_le_bytes());
        }
        Object::Real(r) => {
            hasher.update(b"R");
            hasher.update(r.to_bits().to_le_bytes());
        }
        Object::Name(n) => {
            hasher.update(b"M");
            hasher.update((n.len() as u32).to_le_bytes());
            hasher.update(n);
        }
        Object::String(s, _) => {
            hasher.update(b"S");
            hasher.update((s.len() as u32).to_le_bytes());
            hasher.update(s);
        }
        Object::Reference(id) => {
            hasher.update(b"P");
            hasher.update(id.0.to_le_bytes());
            hasher.update(id.1.to_le_bytes());
        }
        Object::Array(arr) => {
            hasher.update(b"A");
            hasher.update((arr.len() as u32).to_le_bytes());
            for item in arr {
                hash_object_value(hasher, item);
            }
        }
        Object::Dictionary(dict) => {
            hasher.update(b"D");
            let mut entries: BTreeMap<&[u8], &Object> = BTreeMap::new();
            for (k, v) in dict.iter() {
                entries.insert(k.as_slice(), v);
            }
            for (k, v) in entries {
                hasher.update((k.len() as u32).to_le_bytes());
                hasher.update(k);
                hash_object_value(hasher, v);
            }
        }
        Object::Stream(_) => hasher.update(b"X"),
    }
}

fn rewrite_references(obj: &mut Object, remap: &HashMap<ObjectId, ObjectId>) {
    match obj {
        Object::Reference(id) => {
            while let Some(&target) = remap.get(id) {
                if target == *id {
                    break;
                }
                *id = target;
            }
        }
        Object::Array(arr) => {
            for item in arr.iter_mut() {
                rewrite_references(item, remap);
            }
        }
        Object::Dictionary(dict) => rewrite_references_in_dict(dict, remap),
        Object::Stream(stream) => rewrite_references_in_dict(&mut stream.dict, remap),
        _ => {}
    }
}

fn rewrite_references_in_dict(dict: &mut Dictionary, remap: &HashMap<ObjectId, ObjectId>) {
    for (_, val) in dict.iter_mut() {
        rewrite_references(val, remap);
    }
}

/// Async Tauri compressor managing output asset paths, cancellation listeners, and blocking execution.
pub struct DocumentCompressor {
    app: Option<AppHandle>,
    assets_dir: PathBuf,
}

impl DocumentCompressor {
    #[cfg(test)]
    pub(crate) fn for_test(dir: &Path) -> Self {
        Self { app: None, assets_dir: dir.to_owned() }
    }

    pub fn new(app: &AppHandle) -> Result<Self, String> {
        let assets_dir = super::compression_job::assets(app)?;
        Ok(Self {
            app: Some(app.to_owned()),
            assets_dir,
        })
    }

    /// Plain-host constructor (v34): assets dir from the plain
    /// host resolver; cancel listener unavailable (documented).
    pub fn new_plain() -> Result<Self, String> {
        let data_dir = crate::core::host::host_paths()
            .and_then(|h| h.app_data_dir())
            .ok_or_else(|| "plain host not installed: call host::init_plain_host first".to_string())?;
        let assets_dir = data_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).map_err(|e| e.to_string())?;
        Ok(Self {
            app: None,
            assets_dir,
        })
    }

    pub async fn compress_document(
        &self,
        config: &DocumentCompressionConfig,
        batch_id: Option<&str>,
        on_progress: impl Fn(f32) + Send + Sync + 'static,
    ) -> Result<DocumentCompressionResult, String> {
        let input_path = PathBuf::from(&config.document_path);
        let input_ext = input_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("pdf")
            .to_ascii_lowercase();
        let output_ext = document_output_extension(&input_ext, &config.convert_to_extension);
        let output_filename = format!("{}.{}", config.document_id, output_ext);
        let output_path = self.assets_dir.join(&output_filename);

        let cancel_flag = super::compression_job::token()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let cancel_ids = [
            config.document_id.clone(),
            batch_id.unwrap_or(&config.document_id).to_string(),
        ];

        let cancel_flag_clone = Arc::clone(&cancel_flag);
        let flag_for_watch = cancel_flag_clone.clone();
        let _cancel_guard = crate::core::host::watch_cancel(
            self.app.as_ref(),
            &cancel_ids,
            move || flag_for_watch.store(true, Ordering::Relaxed),
        );

        let output_path_clone = output_path.clone();
        let config_clone = config.clone();
        let cancel_for_worker = Arc::clone(&cancel_flag);

        if crate::core::ooxml::is_ooxml_extension(&input_ext) && output_ext == input_ext {
            let join_result = tokio::task::spawn_blocking(move || {
                crate::core::ooxml::compress_ooxml_file(
                    &input_path,
                    &output_path_clone,
                    &config_clone,
                    &|| cancel_for_worker.load(Ordering::Relaxed),
                    &on_progress,
                )
            })
            .await
            .map_err(|e| format!("Office compression task failed: {e}"))?;

            let is_target_size_reached = match join_result {
                Ok(reached) => reached,
                Err(err) => {
                    let _ = fs::remove_file(&output_path);
                    return Err(err);
                }
            };

            let output_str = output_path.to_string_lossy().into_owned();
            let file_metadata = Some(get_file_metadata(&output_str)?);

            return Ok(DocumentCompressionResult {
                document_id: config.document_id.clone(),
                file_name: output_filename,
                file_path: output_str,
                file_metadata,
                is_target_size_reached,
                page_outputs: None,
            });
        }

        if is_document_image_extension(&output_ext) {
            return self
                .export_pdf_to_images(config, &output_ext, batch_id, cancel_for_worker, on_progress)
                .await;
        }

        if config.split_pages.unwrap_or(false) {
            return self
                .export_split_pdfs(config, cancel_for_worker, on_progress)
                .await;
        }

        let join_result = tokio::task::spawn_blocking(move || {
            let cancelled = || cancel_for_worker.load(Ordering::Relaxed);
            // Merge before optimizing so the target and metadata apply to the final PDF.
            let staging;
            let source = if config_clone.merge_inputs.is_empty() {
                input_path
            } else {
                staging = tempfile::tempdir().map_err(|e| e.to_string())?;
                let merged = staging.path().join("merged.pdf");
                let paths = config_clone.merge_inputs.iter().map(PathBuf::from).collect::<Vec<_>>();
                merge_document_sources(&paths, &merged, &cancelled)?;
                merged
            };
            compress_pdf_file(
                &source,
                &output_path_clone,
                &config_clone,
                &|| cancel_for_worker.load(Ordering::Relaxed),
                &on_progress,
            )
        })
        .await
        .map_err(|e| format!("PDF compression task failed: {e}"))?;

        let is_target_size_reached = match join_result {
            Ok(reached) => reached,
            Err(err) => {
                let _ = fs::remove_file(&output_path);
                return Err(err);
            }
        };

        let output_str = output_path.to_string_lossy().into_owned();
        let file_metadata = Some(get_file_metadata(&output_str)?);

        Ok(DocumentCompressionResult {
            document_id: config.document_id.clone(),
            file_name: output_filename,
            file_path: output_str,
            file_metadata,
            is_target_size_reached,
            page_outputs: None,
        })
    }

    async fn export_split_pdfs(
        &self,
        config: &DocumentCompressionConfig,
        cancel_flag: Arc<AtomicBool>,
        on_progress: impl Fn(f32) + Send + Sync + 'static,
    ) -> Result<DocumentCompressionResult, String> {
        // A target size is one output's size: split pages each need their own, so it is refused
        // rather than silently compressing at a quality that is not shown
        if config.target_size.is_some() {
            return Err(String::from(
                "Target size is not supported when splitting a PDF into separate PDFs.",
            ));
        }
        let input_path = PathBuf::from(&config.document_path);
        let assets_dir = self.assets_dir.clone();
        let config_clone = config.clone();

        let page_outputs = tokio::task::spawn_blocking(move || {
            let source_bytes = load_pdf_source(&input_path, &|| cancel_flag.load(Ordering::Relaxed))?;
            let base_doc = Document::load_mem(&source_bytes)
                .map_err(|e| format!("Failed to parse PDF file: {e}"))?;
            if base_doc.is_encrypted() {
                return Err(ENCRYPTED_PDF_ERROR.to_string());
            }

            let total_pages = base_doc.get_pages().len() as u32;
            if total_pages == 0 {
                return Err("PDF has no pages.".to_string());
            }

            let target_pages: Vec<u32> = match config_clone.selected_pages.as_deref() {
                Some(list) => checked_pages(list, total_pages)?,
                None => (1..=total_pages).collect(),
            };

            let base_options = PdfOptimizeOptions {
                quality: config_clone.quality.clamp(1, 100),
                image_dpi: config_clone.image_dpi,
                is_lossless: config_clone.is_lossless.unwrap_or(false),
                grayscale: config_clone.grayscale.unwrap_or(false),
                strip_metadata: config_clone.strip_metadata.unwrap_or(true),
                strip_annotations: config_clone.strip_annotations.unwrap_or(false),
                strip_bookmarks: config_clone.strip_bookmarks.unwrap_or(false),
                strip_thumbnails: config_clone.strip_thumbnails.unwrap_or(false),
            };

            let count = target_pages.len().max(1);
            let mut outputs: Vec<DocumentPageOutput> = Vec::with_capacity(count);
            for (idx, original_page) in target_pages.into_iter().enumerate() {
                if cancel_flag.load(Ordering::Relaxed) {
                    for out in &outputs {
                        let _ = fs::remove_file(&out.file_path);
                    }
                    return Err(CANCELLED_ERROR.to_string());
                }

                let outcome = optimize_pdf_from_doc(
                    &base_doc,
                    base_options,
                    config_clone.metadata.as_ref(),
                    Some(&[original_page]),
                    config_clone.page_rotations.as_ref(),
                    &|| cancel_flag.load(Ordering::Relaxed),
                    &|pct| on_progress((idx as f32 * 100. + pct * 0.95) / count as f32),
                );

                let outcome = match outcome {
                    Ok(res) => res,
                    Err(err) => {
                        for out in &outputs {
                            let _ = fs::remove_file(&out.file_path);
                        }
                        return Err(err);
                    }
                };

                check_cancelled(&|| cancel_flag.load(Ordering::Relaxed))?;
                let file_name = format!("{}_page_{}.pdf", config_clone.document_id, original_page);
                let out_path = assets_dir.join(&file_name);
                fs::write(&out_path, &outcome.bytes)
                    .map_err(|e| format!("Failed to write split PDF page {original_page}: {e}"))?;

                let thumb_path = assets_dir.join(format!(
                    "{}_page_{}_thumb.png",
                    config_clone.document_id, original_page
                ));
                let thumbnail_path = Pdf::new(Arc::new(outcome.bytes))
                    .ok()
                    .and_then(|pdf| {
                        let page = pdf.pages().first()?;
                        render_hayro_page_to_png(page, &thumb_path, 360)
                            .ok()
                            .flatten()
                            .map(|_| thumb_path.to_string_lossy().into_owned())
                    });

                let out_str = out_path.to_string_lossy().into_owned();
                let file_metadata = Some(get_file_metadata(&out_str)?);

                outputs.push(DocumentPageOutput {
                    index: (idx + 1) as u32,
                    original_page,
                    file_name,
                    file_path: out_str,
                    thumbnail_path,
                    file_metadata,
                });

                check_cancelled(&|| cancel_flag.load(Ordering::Relaxed))?;
                on_progress(((idx + 1) as f32 / count as f32) * 100.0);
            }

            Ok(outputs)
        })
        .await
        .map_err(|e| format!("PDF split task failed: {e}"))??;

        let first = page_outputs
            .first()
            .ok_or_else(|| "No pages were split.".to_string())?;

        Ok(DocumentCompressionResult {
            document_id: config.document_id.clone(),
            file_name: first.file_name.clone(),
            file_path: first.file_path.clone(),
            file_metadata: first.file_metadata.clone(),
            is_target_size_reached: None,
            page_outputs: Some(page_outputs),
        })
    }

    async fn export_pdf_to_images(
        &self,
        config: &DocumentCompressionConfig,
        output_ext: &str,
        batch_id: Option<&str>,
        cancel_flag: Arc<AtomicBool>,
        on_progress: impl Fn(f32) + Send + Sync + 'static,
    ) -> Result<DocumentCompressionResult, String> {
        let on_progress = Arc::new(on_progress);
        let input_path = PathBuf::from(&config.document_path);
        let render_dir = self
            .assets_dir
            .join(format!("{}_render_tmp", config.document_id));
        fs::create_dir_all(&render_dir)
            .map_err(|e| format!("Failed to create PDF render directory: {e}"))?;

        // "Original (Keep Resolution)" passes `None`; rasterize at crisp 300 DPI print quality.
        let dpi = config.image_dpi.unwrap_or(300);
        let grayscale = config.grayscale.unwrap_or(false);
        let selected_pages = config.selected_pages.clone();
        let page_rotations = config.page_rotations.clone().unwrap_or_default();
        let render_dir_clone = render_dir.clone();
        let cancel_for_render = Arc::clone(&cancel_flag);
        let progress_for_render = Arc::clone(&on_progress);
        // GPUI cannot decode AVIF directly. Retain a display-size preview
        // from the rendered pixels while keeping the actual output as AVIF.
        let needs_preview = output_ext == "avif";

        let rendered_pages: Result<Vec<(u32, PathBuf)>, String> =
            tokio::task::spawn_blocking(move || {
                let bytes = load_pdf_source(&input_path, &|| cancel_for_render.load(Ordering::Relaxed))?;
                let pdf = Pdf::new(Arc::new(bytes))
                    .map_err(|_| ENCRYPTED_PDF_ERROR.to_string())?;
                let pages = pdf.pages();
                let total_pages = pages.len() as u32;
                if total_pages == 0 {
                    return Err("PDF has no pages.".to_string());
                }

                let target_pages: Vec<u32> = match selected_pages {
                    Some(list) => checked_pages(&list, total_pages)?,
                    None => (1..=total_pages).collect(),
                };

                let count = target_pages.len().max(1);
                let mut results = Vec::with_capacity(count);
                for (idx, page_num) in target_pages.into_iter().enumerate() {
                    if cancel_for_render.load(Ordering::Relaxed) {
                        return Err(CANCELLED_ERROR.to_string());
                    }
                    let page = &pages[(page_num - 1) as usize];
                    let extra_rot = page_rotations.get(&page_num).copied().unwrap_or(0);
                    let png_path = render_dir_clone.join(format!("page_{page_num}.png"));
                    render_hayro_page_at_dpi(page, dpi, extra_rot, grayscale, &png_path, needs_preview)?;
                    check_cancelled(&|| cancel_for_render.load(Ordering::Relaxed))?;
                    results.push((page_num, png_path));
                    let pct = ((idx + 1) as f32 / count as f32) * 45.0;
                    progress_for_render(pct);
                }
                Ok(results)
            })
            .await
            .map_err(|e| format!("PDF page render task failed: {e}"))?;

        let rendered_pages = match rendered_pages {
            Ok(pages) => pages,
            Err(err) => {
                let _ = fs::remove_dir_all(&render_dir);
                return Err(err);
            }
        };

        let mut image_compressor = match &self.app {
            Some(app) => ImageCompressor::new(app)?,
            None => ImageCompressor::new_plain()?,
        };
        let total = rendered_pages.len().max(1);
        let mut page_outputs: Vec<DocumentPageOutput> = Vec::with_capacity(total);

        for (idx, (original_page, png_path)) in rendered_pages.into_iter().enumerate() {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = fs::remove_dir_all(&render_dir);
                for out in &page_outputs {
                    let _ = fs::remove_file(&out.file_path);
                }
                return Err(CANCELLED_ERROR.to_string());
            }

            let page_image_id = format!("{}_page_{}", config.document_id, original_page);
            let img_config = ImageCompressionConfig {
                hdr_jpeg_base_path: None,
                dynamic_range: None,
                image_id: page_image_id,
                image_path: png_path.to_string_lossy().into_owned(),
                convert_to_extension: output_ext.to_string(),
                svg_scale_factor: None,
                is_lossless: config.is_lossless,
                quality: config.quality.clamp(1, 100),
                strip_metadata: Some(true),
                svg_config: None,
                dimensions: None,
                transform_history: None,
                watermark: None,
                target_size: None,
            };

            let compressed = match image_compressor
                .compress_image_config(&img_config, batch_id)
                .await
            {
                Ok(res) => res,
                Err(err) => {
                    let _ = fs::remove_dir_all(&render_dir);
                    for out in &page_outputs {
                        let _ = fs::remove_file(&out.file_path);
                    }
                    return Err(err);
                }
            };

            let _ = fs::remove_file(&png_path);

            page_outputs.push(DocumentPageOutput {
                index: (idx + 1) as u32,
                original_page,
                file_name: compressed.file_name,
                file_path: compressed.file_path,
                thumbnail_path: None,
                file_metadata: compressed.file_metadata,
            });

            check_cancelled(&|| cancel_flag.load(Ordering::Relaxed))?;
            let pct = 45.0 + ((idx + 1) as f32 / total as f32) * 55.0;
            on_progress(pct);
        }

        if needs_preview {
            for page in &mut page_outputs {
                let preview = render_dir.join(format!("page_{}.preview.png", page.original_page));
                let dest = self.assets_dir.join(format!("{}_page_{}_thumb.png", config.document_id, page.original_page));
                if fs::rename(preview, &dest).is_ok() {
                    page.thumbnail_path = Some(dest.to_string_lossy().into_owned());
                }
            }
        }
        let _ = fs::remove_dir_all(&render_dir);

        let first = page_outputs
            .first()
            .ok_or_else(|| "No pages were exported.".to_string())?;

        Ok(DocumentCompressionResult {
            document_id: config.document_id.clone(),
            file_name: first.file_name.clone(),
            file_path: first.file_path.clone(),
            file_metadata: first.file_metadata.clone(),
            is_target_size_reached: None,
            page_outputs: Some(page_outputs),
        })
    }
}

fn is_document_image_extension(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "avif")
}

/// Merges multiple PDF files into a single PDF in the given order, preserving each page's
/// individual `/MediaBox`, `/Rotate`, and `/Resources` (supporting mixed page sizes).
pub fn merge_pdf_files(input_paths: &[PathBuf], output_path: &Path) -> Result<(), String> {
    merge_document_sources(input_paths, output_path, &|| false)
}

fn merge_document_sources(
    input_paths: &[PathBuf],
    output_path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    if input_paths.len() < 2 {
        return Err("At least two PDF files are required to merge.".to_string());
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create merged PDF directory: {e}"))?;
    }

    let mut max_id: u32 = 1;
    let mut merged = Document::with_version("1.5");
    let mut all_page_ids: Vec<ObjectId> = Vec::new();
    let mut merged_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    for path in input_paths {
        let bytes = load_pdf_source(path, cancelled)?;
        let mut doc = Document::load_mem(&bytes)
            .map_err(|e| format!("Failed to parse PDF for merge ({}): {e}", path.display()))?;
        if doc.is_encrypted() {
            return Err(ENCRYPTED_PDF_ERROR.to_string());
        }

        // Resolve inherited /MediaBox, /Resources, /Rotate onto each page before reparenting
        let page_map = doc.get_pages();
        for &page_id in page_map.values() {
            let inherited_rotate = read_inherited_page_rotate(&doc, page_id);
            let inherited_mediabox = read_inherited_page_entry(&doc, page_id, b"MediaBox");
            let inherited_resources = read_inherited_page_entry(&doc, page_id, b"Resources");
            if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                if inherited_rotate != 0 && page_dict.get(b"Rotate").is_err() {
                    page_dict.set("Rotate", Object::Integer(i64::from(inherited_rotate)));
                }
                if let Some(mb) = inherited_mediabox {
                    if page_dict.get(b"MediaBox").is_err() {
                        page_dict.set("MediaBox", mb);
                    }
                }
                if let Some(res) = inherited_resources {
                    if page_dict.get(b"Resources").is_err() {
                        page_dict.set("Resources", res);
                    }
                }
            }
        }

        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        let renumbered_pages = doc.get_pages();
        for &page_id in renumbered_pages.values() {
            all_page_ids.push(page_id);
        }
        for (id, obj) in doc.objects {
            merged_objects.insert(id, obj);
        }
    }

    if all_page_ids.is_empty() {
        return Err("No pages found in PDFs to merge.".to_string());
    }

    let pages_id = (max_id, 0);
    max_id += 1;
    let catalog_id = (max_id, 0);

    for &page_id in &all_page_ids {
        if let Some(Object::Dictionary(page_dict)) = merged_objects.get_mut(&page_id) {
            page_dict.set("Parent", Object::Reference(pages_id));
        }
    }

    let kids: Vec<Object> = all_page_ids
        .iter()
        .map(|&id| Object::Reference(id))
        .collect();
    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    pages_dict.set("Kids", Object::Array(kids));
    pages_dict.set("Count", Object::Integer(all_page_ids.len() as i64));
    merged_objects.insert(pages_id, Object::Dictionary(pages_dict));

    let mut catalog_dict = Dictionary::new();
    catalog_dict.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog_dict.set("Pages", Object::Reference(pages_id));
    merged_objects.insert(catalog_id, Object::Dictionary(catalog_dict));

    merged.objects = merged_objects;
    merged.trailer.set("Root", Object::Reference(catalog_id));
    merged.max_id = catalog_id.0;
    merged.prune_objects();
    merged.renumber_objects();
    merged.compress();

    let save_options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(9)
        .build();
    let mut bytes = Vec::new();
    merged
        .save_with_options(&mut bytes, save_options)
        .map_err(|e| format!("Failed to serialize merged PDF: {e}"))?;

    fs::write(output_path, bytes)
        .map_err(|e| format!("Failed to write merged PDF: {e}"))?;
    Ok(())
}

/// Merges PDFs into `output_path`, then fits that one merged PDF within `target_size` when it is
/// given: the target is the merged file's size, not each input's (see `merge_pdf_files`).
pub fn merge_pdf_files_to_target(
    input_paths: &[PathBuf],
    output_path: &Path,
    target_size: Option<DocumentTargetSize>,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Option<bool>, String> {
    let Some(target_size) = target_size else {
        merge_pdf_files(input_paths, output_path)?;
        return Ok(None);
    };

    let merged_path = output_path.with_extension("merged.pdf");
    merge_pdf_files(input_paths, &merged_path)?;

    // The inputs were already compressed with their own settings: this pass only fits their
    // merged result, so it keeps its metadata & colors as they are
    let config = DocumentCompressionConfig {
        document_id: output_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("merged")
            .to_string(),
        document_path: merged_path.to_string_lossy().into_owned(),
        convert_to_extension: String::from("pdf"),
        is_lossless: Some(false),
        quality: 75,
        image_dpi: None,
        grayscale: None,
        strip_metadata: Some(false),
        strip_annotations: None,
        strip_bookmarks: None,
        strip_thumbnails: None,
        metadata: None,
        selected_pages: None,
        page_rotations: None,
        split_pages: None,
        merge_inputs: Vec::new(),
        target_size: Some(target_size),
    };
    let result = compress_pdf_file(&merged_path, output_path, &config, is_cancelled, &|_| {});
    let _ = fs::remove_file(&merged_path);
    result
}

fn read_inherited_page_entry(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = Some(page_id);
    let mut depth = 0;
    while let Some(id) = current {
        if depth > 32 {
            break;
        }
        depth += 1;
        let Ok(Object::Dictionary(dict)) = doc.get_object(id) else {
            break;
        };
        if let Ok(obj) = dict.get(key) {
            return Some(obj.clone());
        }
        current = dict
            .get(b"Parent")
            .ok()
            .and_then(|parent| parent.as_reference().ok());
    }
    None
}

fn render_hayro_page_at_dpi(
    page: &hayro::hayro_syntax::page::Page<'_>,
    dpi: u32,
    extra_rotation: i32,
    grayscale: bool,
    output_png_path: &Path,
    needs_preview: bool,
) -> Result<(), String> {
    let (w, h) = page.render_dimensions();
    let long_side = w.max(h).max(1.0);
    let desired_scale = (dpi as f32 / 72.0).clamp(0.25, 6.0);
    // Cap max dimension at 6000px to avoid excessive memory usage on poster-sized PDFs
    let max_scale = 6000.0 / long_side;
    let scale = desired_scale.min(max_scale).max(0.1);

    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let width = u32::from(pixmap.width());
    let height = u32::from(pixmap.height());
    if width == 0 || height == 0 {
        return Err("Rendered PDF page has zero dimensions.".to_string());
    }

    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in pixmap.data() {
        // Composite premultiplied RGBA over white background
        let inv_a = 255u16.saturating_sub(u16::from(px.a));
        let r = (u16::from(px.r) + inv_a).min(255) as u8;
        let g = (u16::from(px.g) + inv_a).min(255) as u8;
        let b = (u16::from(px.b) + inv_a).min(255) as u8;
        rgb.extend_from_slice(&[r, g, b]);
    }
    let rgb_img = RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| "Failed to construct RGB image from rendered PDF page.".to_string())?;
    let mut dyn_img = DynamicImage::ImageRgb8(rgb_img);

    match extra_rotation.rem_euclid(360) {
        90 => dyn_img = dyn_img.rotate90(),
        180 => dyn_img = dyn_img.rotate180(),
        270 => dyn_img = dyn_img.rotate270(),
        _ => {}
    }

    if grayscale {
        dyn_img = dyn_img.grayscale();
    }

    if needs_preview {
        let path = output_png_path.with_extension("preview.png");
        let preview = if dyn_img.width().max(dyn_img.height()) > 1440 {
            dyn_img.thumbnail(1440, 1440)
        } else {
            dyn_img.clone()
        };
        if let Err(error) = preview.save_with_format(path, ImageFormat::Png) {
            log::warn!("Could not cache AVIF page preview: {error}");
        }
    }
    dyn_img
        .save_with_format(output_png_path, ImageFormat::Png)
        .map_err(|e| format!("Failed to save rendered PDF page: {e}"))?;

    Ok(())
}

/// Office can stay native or use the shared PDF and page-image exporters.
pub fn document_output_extension(input_ext: &str, requested_ext: &str) -> String {
    let input = input_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let output = normalize_document_extension(requested_ext, &input);
    if crate::core::ooxml::is_ooxml_extension(&input)
        && output != "pdf" && !is_document_image_extension(&output)
    {
        input
    } else {
        output
    }
}

fn normalize_document_extension(ext: &str, input_ext: &str) -> String {
    let trimmed = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "-" || trimmed == "same as input" {
        if input_ext.is_empty() {
            "pdf".to_string()
        } else {
            input_ext.to_string()
        }
    } else {
        trimmed
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::core::domain::DocumentTargetSize;
    use lopdf::content::Operation;
    use lopdf::{Stream, dictionary};
    use nanoid::nanoid;

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("compresso-doc-test-{}", nanoid!()));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    pub(in crate::core) fn build_synthetic_pdf(
        path: &Path,
        page_count: usize,
        img_w: u32,
        img_h: u32,
        include_metadata: bool,
        duplicate_image: bool,
    ) {
        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();

        let mut rgb = Vec::with_capacity((img_w * img_h * 3) as usize);
        for y in 0..img_h {
            for x in 0..img_w {
                let r = ((x * 255) / img_w.max(1)) as u8;
                let g = ((y * 255) / img_h.max(1)) as u8;
                let b = (((x ^ y) * 255) / img_w.max(1)) as u8;
                rgb.extend_from_slice(&[r, g, b]);
            }
        }

        let make_image_stream = |raw: &[u8]| {
            Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => img_w as i64,
                    "Height" => img_h as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                },
                raw.to_vec(),
            )
        };

        let img1_id = doc.add_object(make_image_stream(&rgb));
        let img2_id = if duplicate_image {
            doc.add_object(make_image_stream(&rgb))
        } else {
            img1_id
        };

        let mut page_ids = Vec::with_capacity(page_count);
        for page_idx in 0..page_count {
            let xobj_id = if page_idx % 2 == 0 { img1_id } else { img2_id };
            // Draw image inside a 2 x 2 inch (144 x 144 pt) box on US Letter page.
            let content = Content {
                operations: vec![
                    Operation::new("q", vec![]),
                    Operation::new(
                        "cm",
                        vec![
                            144.into(),
                            0.into(),
                            0.into(),
                            144.into(),
                            50.into(),
                            500.into(),
                        ],
                    ),
                    Operation::new("Do", vec![Object::Name(b"Im0".to_vec())]),
                    Operation::new("Q", vec![]),
                ],
            };
            let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let resources_id = doc.add_object(dictionary! {
                "XObject" => dictionary! {
                    "Im0" => xobj_id,
                }
            });
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => resources_id,
                "Contents" => content_id,
            });
            page_ids.push(page_id);
        }

        let kids: Vec<Object> = page_ids.iter().map(|&id| id.into()).collect();
        doc.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => page_count as i64,
            }
            .into(),
        );

        let mut catalog = dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        };
        if include_metadata {
            let xmp = Stream::new(
                dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
                b"<?xpacket?><x:xmpmeta>Synthetic Metadata Blob For Stripping Test</x:xmpmeta>".to_vec(),
            );
            let meta_id = doc.add_object(xmp);
            catalog.set("Metadata", meta_id);
            let info_id = doc.add_object(dictionary! {
                "Producer" => Object::string_literal("TestGenerator"),
                "Author" => Object::string_literal("CompressO Test"),
            });
            doc.trailer.set("Info", info_id);
        }
        let catalog_id = doc.add_object(catalog);
        doc.trailer.set("Root", catalog_id);

        doc.save(path).unwrap();
    }

    #[test]
    fn inspects_and_renders_thumbnail_for_pdf() {
        let dir = Fixture::new();
        let pdf_path = dir.path("sample.pdf");
        let thumb_path = dir.path("thumb.png");
        build_synthetic_pdf(&pdf_path, 3, 400, 400, true, false);

        let info = inspect_pdf(&pdf_path).unwrap();
        assert_eq!(info.page_count, 3);
        assert_eq!(info.image_count, 1);
        assert!(!info.is_encrypted);
        assert!((info.width_pt - 612.0).abs() < 0.01);
        assert!((info.height_pt - 792.0).abs() < 0.01);

        let rendered = render_pdf_thumbnail(&pdf_path, &thumb_path, 320).unwrap();
        assert!(rendered.is_some());
        let (w, h) = rendered.unwrap();
        assert!(w.max(h) <= 325);
        assert!(thumb_path.exists());
    }

    #[test]
    fn lossy_and_dpi_compression_shrinks_pdf_dramatically() {
        let dir = Fixture::new();
        let input_path = dir.path("big.pdf");
        let out_lossy = dir.path("lossy.pdf");
        let out_ebook = dir.path("ebook.pdf");

        // 800x800 px in a 2x2 inch box = 400 DPI source image, duplicated on 2 pages + XMP metadata
        build_synthetic_pdf(&input_path, 2, 800, 800, true, true);
        let orig_len = fs::metadata(&input_path).unwrap().len();

        let cfg_lossy = DocumentCompressionConfig {
            document_id: "doc-1".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 75,
            image_dpi: None,
            strip_metadata: Some(true),
            target_size: None,
            ..Default::default()
        };
        compress_pdf_file(&input_path, &out_lossy, &cfg_lossy, &|| false, &|_| {}).unwrap();
        let lossy_len = fs::metadata(&out_lossy).unwrap().len();
        assert!(
            lossy_len < orig_len / 5,
            "Expected dramatic reduction: {lossy_len} vs {orig_len}"
        );

        let cfg_ebook = DocumentCompressionConfig {
            image_dpi: Some(72),
            ..cfg_lossy
        };
        compress_pdf_file(&input_path, &out_ebook, &cfg_ebook, &|| false, &|_| {}).unwrap();
        let ebook_len = fs::metadata(&out_ebook).unwrap().len();
        assert!(
            ebook_len < lossy_len,
            "72 DPI should produce even smaller output ({ebook_len}) than full-res JPEG ({lossy_len})"
        );

        // Verify output reloads validly and metadata was stripped.
        let reloaded = Document::load(&out_ebook).unwrap();
        assert_eq!(reloaded.get_pages().len(), 2);
        assert!(reloaded.trailer.get(b"Info").is_err());
    }

    #[test]
    fn lossless_and_target_size_compression_behave_correctly() {
        let dir = Fixture::new();
        let input_path = dir.path("raw.pdf");
        let out_lossless = dir.path("lossless.pdf");
        let out_target = dir.path("target.pdf");

        build_synthetic_pdf(&input_path, 2, 600, 600, true, true);
        let orig_len = fs::metadata(&input_path).unwrap().len();

        let cfg_lossless = DocumentCompressionConfig {
            document_id: "doc-2".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(true),
            quality: 80,
            image_dpi: None,
            strip_metadata: Some(true),
            target_size: None,
            ..Default::default()
        };
        compress_pdf_file(&input_path, &out_lossless, &cfg_lossless, &|| false, &|_| {}).unwrap();
        let lossless_len = fs::metadata(&out_lossless).unwrap().len();
        assert!(
            lossless_len < orig_len,
            "Lossless Flate + dedup ({lossless_len}) should beat raw duplicated PDF ({orig_len})"
        );

        // Target 25 KB
        let target_bytes = 25 * 1024;
        let cfg_target = DocumentCompressionConfig {
            document_id: "doc-3".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 80,
            image_dpi: None,
            strip_metadata: Some(true),
            target_size: Some(DocumentTargetSize {
                size_in_bytes: target_bytes,
            }),
            ..Default::default()
        };
        let reached = compress_pdf_file(
            &input_path, &out_target, &cfg_target, &|| false,
            &crate::core::document_progress::check_output(&out_target),
        ).unwrap();
        assert_eq!(reached, Some(true));
        let target_len = fs::metadata(&out_target).unwrap().len();
        assert!(
            target_len <= target_bytes,
            "Target output ({target_len}) must fit within {target_bytes}"
        );
    }

    #[test]
    fn cancellation_aborts_cleanly_and_leaves_no_output() {
        let dir = Fixture::new();
        let input_path = dir.path("cancel.pdf");
        let output_path = dir.path("should_not_exist.pdf");
        build_synthetic_pdf(&input_path, 1, 200, 200, false, false);

        let cfg = DocumentCompressionConfig {
            document_id: "doc-cancel".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 75,
            image_dpi: None,
            strip_metadata: Some(true),
            target_size: None,
            ..Default::default()
        };
        let res = compress_pdf_file(&input_path, &output_path, &cfg, &|| true, &|_| {});
        assert!(res.is_err());
        assert!(!output_path.exists());
    }

    #[test]
    fn grayscale_strip_extras_and_metadata_edit_work() {
        let dir = Fixture::new();
        let input_path = dir.path("color.pdf");
        let out_path = dir.path("gray_meta.pdf");
        build_synthetic_pdf(&input_path, 1, 400, 400, false, false);

        let cfg = DocumentCompressionConfig {
            document_id: "doc-gray".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 60,
            grayscale: Some(true),
            strip_metadata: Some(false),
            strip_annotations: Some(true),
            strip_bookmarks: Some(true),
            strip_thumbnails: Some(true),
            metadata: Some(DocumentMetadataConfig {
                title: Some("Quarterly Report".to_string()),
                author: Some("CompressO".to_string()),
                subject: Some("Finance".to_string()),
                keywords: Some("pdf, rust".to_string()),
            }),
            ..Default::default()
        };

        compress_pdf_file(&input_path, &out_path, &cfg, &|| false, &|_| {}).unwrap();
        let reloaded = Document::load(&out_path).unwrap();

        // Verify metadata was written to /Info
        let info_id = reloaded.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info_dict = reloaded.get_dictionary(info_id).unwrap();
        assert_eq!(
            info_dict.get(b"Title").unwrap().as_str().unwrap(),
            b"Quarterly Report"
        );
        assert_eq!(
            info_dict.get(b"Author").unwrap().as_str().unwrap(),
            b"CompressO"
        );

        // Verify image stream was converted to DeviceGray
        let has_gray_image = reloaded.objects.values().any(|obj| {
            matches!(
                obj,
                Object::Stream(s)
                    if stream_has_name(&s.dict, b"Subtype", b"Image")
                        && stream_has_name(&s.dict, b"ColorSpace", b"DeviceGray")
            )
        });
        assert!(has_gray_image, "Expected embedded image to be converted to DeviceGray");
    }

    #[test]
    fn page_selection_keeps_only_requested_pages() {
        let dir = Fixture::new();
        let input_path = dir.path("five_pages.pdf");
        let out_path = dir.path("two_pages.pdf");
        build_synthetic_pdf(&input_path, 5, 200, 200, false, false);

        let cfg = DocumentCompressionConfig {
            document_id: "doc-pages".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 60,
            selected_pages: Some(vec![1, 4]),
            ..Default::default()
        };

        compress_pdf_file(&input_path, &out_path, &cfg, &|| false, &|_| {}).unwrap();
        let reloaded = Document::load(&out_path).unwrap();
        assert_eq!(reloaded.get_pages().len(), 2);

        // Empty selection must error cleanly
        let cfg_empty = DocumentCompressionConfig {
            selected_pages: Some(vec![]),
            ..cfg
        };
        assert!(compress_pdf_file(&input_path, &out_path, &cfg_empty, &|| false, &|_| {}).is_err());
    }

    #[test]
    fn page_rotations_apply_before_page_selection() {
        let dir = Fixture::new();
        let input_path = dir.path("rot_five_pages.pdf");
        let out_path = dir.path("rot_two_pages.pdf");
        build_synthetic_pdf(&input_path, 5, 200, 200, false, false);

        let mut rotations = HashMap::new();
        rotations.insert(2, 90);
        rotations.insert(5, 270);

        let cfg = DocumentCompressionConfig {
            document_id: "doc-rot".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 60,
            selected_pages: Some(vec![2, 5]),
            page_rotations: Some(rotations),
            ..Default::default()
        };

        compress_pdf_file(&input_path, &out_path, &cfg, &|| false, &|_| {}).unwrap();
        let reloaded = Document::load(&out_path).unwrap();
        let pages = reloaded.get_pages();
        assert_eq!(pages.len(), 2);

        // Output page 1 was original page 2 -> rotated 90°
        let p1_rotate = read_inherited_page_rotate(&reloaded, pages[&1]);
        assert_eq!(p1_rotate, 90);
        // Output page 2 was original page 5 -> rotated 270°
        let p2_rotate = read_inherited_page_rotate(&reloaded, pages[&2]);
        assert_eq!(p2_rotate, 270);
    }

    #[test]
    fn page_reordering_preserves_requested_order() {
        let dir = Fixture::new();
        let input_path = dir.path("reorder_five_pages.pdf");
        let out_path = dir.path("reordered_three_pages.pdf");
        build_synthetic_pdf(&input_path, 5, 200, 200, false, false);

        let mut rotations = HashMap::new();
        rotations.insert(4, 90);
        rotations.insert(1, 180);
        rotations.insert(3, 270);

        let cfg = DocumentCompressionConfig {
            document_id: "doc-reorder".to_string(),
            document_path: input_path.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".to_string(),
            is_lossless: Some(false),
            quality: 60,
            selected_pages: Some(vec![4, 1, 3]),
            page_rotations: Some(rotations),
            ..Default::default()
        };

        compress_pdf_file(&input_path, &out_path, &cfg, &|| false, &|_| {}).unwrap();
        let reloaded = Document::load(&out_path).unwrap();
        let pages = reloaded.get_pages();
        assert_eq!(pages.len(), 3);

        // Output order must match [4, 1, 3] -> rotations [90, 180, 270]
        assert_eq!(read_inherited_page_rotate(&reloaded, pages[&1]), 90);
        assert_eq!(read_inherited_page_rotate(&reloaded, pages[&2]), 180);
        assert_eq!(read_inherited_page_rotate(&reloaded, pages[&3]), 270);
    }

    #[test]
    fn typed_ranges_determine_the_saved_pdf_page_order() {
        use crate::app::document_ui_config::DocumentUiConfig;
        let dir = Fixture::new();
        let input = dir.path("input.pdf");
        build_synthetic_pdf(&input, 36, 8, 8, false, true);
        let mut source = Document::load(&input).unwrap();
        for (number, id) in source.get_pages() {
            source
                .get_dictionary_mut(id)
                .unwrap()
                .set("SourcePage", number as i64);
        }
        source.save(&input).unwrap();
        let media = crate::core::probe::probe_media(input.clone(), None).unwrap();
        let mut ui = DocumentUiConfig {
            should_select_pages: true,
            ..Default::default()
        };
        for (ranges, expected) in [
            ("36-1", (1..=36).rev().collect::<Vec<i64>>()),
            (
                "36-26, 20, 10-1",
                (26..=36).rev().chain([20]).chain((1..=10).rev()).collect(),
            ),
        ] {
            assert!(ui.apply_page_ranges(ranges, 36));
            let output = dir.path(&format!("{ranges}.pdf"));
            compress_pdf_file(
                &input,
                &output,
                &ui.to_domain_config(&media, false),
                &|| false,
                &|_| {},
            )
            .unwrap();
            let saved = Document::load(output).unwrap();
            let pages: Vec<_> = saved
                .get_pages()
                .into_values()
                .map(|id| {
                    saved
                        .get_dictionary(id)
                        .unwrap()
                        .get(b"SourcePage")
                        .unwrap()
                        .as_i64()
                        .unwrap()
                })
                .collect();
            assert_eq!(pages, expected);
        }
    }

    #[tokio::test]
    async fn cancelling_pdf_and_split_during_work_preserves_source_and_removes_pages() {
        let dir = Fixture::new();
        let input = dir.path("input.pdf");
        build_synthetic_pdf(&input, 3, 80, 60, true, false);
        let original = fs::read(&input).unwrap();
        for split in [false, true] {
            let id = nanoid!();
            let config = DocumentCompressionConfig {
                document_id: id.clone(),
                document_path: input.to_string_lossy().into_owned(),
                convert_to_extension: "pdf".into(),
                quality: 80,
                split_pages: Some(split),
                ..Default::default()
            };
            let res = crate::core::compression_job::run(
                dir.root.clone(), id.clone(), Arc::new(AtomicBool::new(false)), async {
                    let compressor = DocumentCompressor::new(&AppHandle::new())?;
                    compressor.compress_document(&config, None, move |p| {
                        // In split mode the first page and thumbnail have been written.
                        if p >= 33. {
                            crate::core::host::trigger_cancel(std::slice::from_ref(&id));
                        }
                    }).await
                },
            ).await;
            assert!(matches!(res, Err(ref e) if e == "CANCELLED"));
            assert_eq!(dir.root.read_dir().unwrap().count(), 1);
            assert_eq!(fs::read(&input).unwrap(), original);
        }
    }

    #[tokio::test]
    async fn split_pdf_exports_ordered_rotated_pages_and_keeps_source_intact() {
        let dir = Fixture::new();
        let input = dir.path("input.pdf");
        build_synthetic_pdf(&input, 3, 80, 60, true, false);
        let original = fs::read(&input).unwrap();
        let compressor = DocumentCompressor {
            app: None,
            assets_dir: dir.root.clone(),
        };
        let config = DocumentCompressionConfig {
            document_id: "split".into(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pdf".into(),
            quality: 80,
            selected_pages: Some(vec![3, 1]),
            page_rotations: Some([(3, 90)].into_iter().collect()),
            split_pages: Some(true),
            ..Default::default()
        };
        let result = compressor
            .compress_document(&config, None, |_| {})
            .await
            .unwrap();
        let pages = result.page_outputs.unwrap();
        assert_eq!(pages.len(), 2);
        for (i, original_page) in [3, 1].into_iter().enumerate() {
            let page = &pages[i];
            assert_eq!(page.original_page, original_page);
            assert_eq!(page.index, i as u32 + 1);
            let doc = Document::load(&page.file_path).unwrap();
            assert_eq!(doc.get_pages().len(), 1);
            let dict = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
            let rotation = dict.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
            assert_eq!(rotation, if i == 0 { 90 } else { 0 });
            assert!(page.file_metadata.as_ref().unwrap().size > 0);
        }
        assert_eq!(fs::read(input).unwrap(), original);
    }

    #[test]
    fn merge_pdf_files_combines_pages_in_order() {
        let dir = Fixture::new();
        let pdf_a = dir.path("a.pdf");
        let pdf_b = dir.path("b.pdf");
        let merged = dir.path("merged.pdf");
        build_synthetic_pdf(&pdf_a, 2, 200, 200, false, false);
        build_synthetic_pdf(&pdf_b, 3, 200, 200, false, false);

        merge_pdf_files(&[pdf_a, pdf_b], &merged).unwrap();
        let reloaded = Document::load(&merged).unwrap();
        assert_eq!(reloaded.get_pages().len(), 5);
    }

    #[test]
    fn merged_pdfs_are_fitted_within_the_target_size() {
        let dir = Fixture::new();
        let pdf_a = dir.path("a.pdf");
        let pdf_b = dir.path("b.pdf");
        let merged = dir.path("merged.pdf");
        build_synthetic_pdf(&pdf_a, 2, 600, 600, true, true);
        build_synthetic_pdf(&pdf_b, 2, 600, 600, true, true);

        let reached =
            merge_pdf_files_to_target(&[pdf_a.clone(), pdf_b.clone()], &merged, None, &|| false)
                .unwrap();
        assert_eq!(reached, None, "without a target the merge is not resized");
        assert_eq!(Document::load(&merged).unwrap().get_pages().len(), 4);

        // The target is the merged file's size, not each input's
        let target_bytes = 30 * 1024;
        let reached = merge_pdf_files_to_target(
            &[pdf_a, pdf_b],
            &merged,
            Some(DocumentTargetSize {
                size_in_bytes: target_bytes,
            }),
            &|| false,
        )
        .unwrap();
        assert_eq!(reached, Some(true));
        let merged_len = fs::metadata(&merged).unwrap().len();
        assert!(
            merged_len <= target_bytes,
            "Merged output ({merged_len}) must fit within {target_bytes}"
        );
        assert_eq!(Document::load(&merged).unwrap().get_pages().len(), 4);
    }

    #[test]
    fn office_files_support_native_pdf_and_image_outputs() {
        for input in ["docx", "pptx", "xlsx"] {
            assert_eq!(document_output_extension(input, "pdf"), "pdf");
            assert_eq!(document_output_extension(input, "png"), "png");
            assert_eq!(document_output_extension(input, "-"), input);
            assert_eq!(document_output_extension(input, ""), input);
        }
        assert_eq!(document_output_extension("DOCX", ".PDF"), "pdf");
    }

    #[test]
    fn pages_beyond_the_pdf_are_an_error() {
        assert_eq!(checked_pages(&[1, 2, 3], 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(checked_pages(&[3, 1], 3).unwrap(), vec![3, 1]);
        assert_eq!(checked_pages(&[1, 1, 2], 3).unwrap(), vec![1, 2]);
        let err = checked_pages(&[9], 3).unwrap_err();
        assert!(err.contains("Page 9 does not exist"), "{err}");
        assert!(checked_pages(&[0], 3).is_err());
    }

    #[test]
    fn pdf_requests_follow_the_requested_format() {
        assert_eq!(document_output_extension("pdf", "pdf"), "pdf");
        assert_eq!(document_output_extension("pdf", "-"), "pdf");
        assert_eq!(document_output_extension("pdf", ""), "pdf");
        assert_eq!(document_output_extension("pdf", ".PNG"), "png");
    }
}

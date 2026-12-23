use super::document_progress::{quality_steps, weight, SearchProgress, Work};
use crate::core::domain::{
    DocumentBasicInfo, DocumentCompressionConfig, DocumentMetadataConfig,
};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CANCELLED_ERROR: &str = "CANCELLED";
pub(crate) const ENCRYPTED_OFFICE_ERROR: &str =
    "Encrypted or password-protected Office files cannot be compressed.";
const OLE2_MAGIC: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];

const TARGET_SIZE_DPI_STEPS: [u32; 3] = [300, 150, 72];
const TARGET_SIZE_MIN_QUALITY: u8 = 10;
const TARGET_SIZE_MAX_QUALITY: u8 = 95;
const TARGET_SIZE_CLOSE_ENOUGH_RATIO: f64 = 0.94;

pub fn is_ooxml_extension(ext: &str) -> bool {
    matches!(
        ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str(),
        "docx" | "pptx" | "xlsx"
    )
}

/// Validate explicit Office export requests.
pub fn office_conversion_error(source_ext: &str, requested_ext: &str) -> Option<String> {
    let source = source_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if !is_ooxml_extension(&source) {
        return None;
    }
    let requested = requested_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if requested.is_empty() || requested == "-" || requested == "pdf" || requested == source
        || crate::core::contract::spec::is_document_image_format(&requested)
    {
        return None;
    }
    Some(format!(
        "Unsupported Office conversion from {} to {}.",
        source.to_ascii_uppercase(),
        requested.to_ascii_uppercase()
    ))
}

fn dpi_to_max_long_side(dpi: Option<u32>) -> Option<u32> {
    dpi.map(|d| match d {
        0..=90 => 1024,
        91..=200 => 1920,
        _ => 3200,
    })
}

fn is_ole2_encrypted(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..4] == OLE2_MAGIC
}

fn is_media_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("word/media/")
        || lower.starts_with("ppt/media/")
        || lower.starts_with("xl/media/")
}

fn is_raster_media_entry(name: &str) -> bool {
    if !is_media_entry(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".bmp")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
        || lower.ends_with(".webp")
}

fn is_thumbnail_entry(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("docprops/thumbnail.")
}

fn is_comment_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.starts_with("word/comments") && lower.ends_with(".xml"))
        || lower.starts_with("ppt/comments/")
        || (lower.starts_with("xl/comments") && lower.ends_with(".xml"))
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start_idx = xml.find(&open)?;
    let after_open = &xml[start_idx + open.len()..];
    let gt_idx = after_open.find('>')?;
    let content_start = &after_open[gt_idx + 1..];
    let close = format!("</{tag}>");
    let end_idx = content_start.find(&close)?;
    let raw = content_start[..end_idx].trim();
    if raw.is_empty() {
        None
    } else {
        Some(unescape_xml(raw))
    }
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn replace_or_clear_xml_tag(xml: &str, tag: &str, new_value: Option<&str>) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    if let Some(start_idx) = xml.find(&open) {
        if let Some(rel_end) = xml[start_idx..].find(&close) {
            let end_idx = start_idx + rel_end + close.len();
            let replacement = match new_value {
                Some(val) if !val.trim().is_empty() => {
                    format!("<{tag}>{}</{tag}>", escape_xml(val.trim()))
                }
                _ => String::new(),
            };
            let mut out = String::with_capacity(xml.len());
            out.push_str(&xml[..start_idx]);
            out.push_str(&replacement);
            out.push_str(&xml[end_idx..]);
            return out;
        }
    }
    if let Some(val) = new_value {
        if !val.trim().is_empty() {
            if let Some(close_root) = xml.rfind("</cp:coreProperties>") {
                let mut out = String::with_capacity(xml.len() + val.len() + 32);
                out.push_str(&xml[..close_root]);
                out.push_str(&format!("<{tag}>{}</{tag}>", escape_xml(val.trim())));
                out.push_str(&xml[close_root..]);
                return out;
            }
        }
    }
    xml.to_string()
}

pub fn inspect_ooxml(
    input_path: &Path,
    thumbnail_out: Option<&Path>,
) -> Result<(DocumentBasicInfo, Option<String>), String> {
    let bytes = fs::read(input_path).map_err(|e| format!("Failed to read Office file: {e}"))?;
    let size = bytes.len() as u64;
    if is_ole2_encrypted(&bytes) {
        return Err(ENCRYPTED_OFFICE_ERROR.to_string());
    }

    let mut archive = ZipArchive::new(Cursor::new(&bytes))
        .map_err(|e| format!("Failed to parse Office archive: {e}"))?;

    let mut image_count: u32 = 0;
    let mut sheet_count: u32 = 0;
    let mut slide_count: u32 = 0;
    let mut app_xml = String::new();
    let mut thumb_entry_name: Option<String> = None;

    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let name = entry.name().to_string();
        let lower = name.to_ascii_lowercase();
        if is_raster_media_entry(&name) {
            image_count += 1;
        } else if lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml") {
            sheet_count += 1;
        } else if lower.starts_with("ppt/slides/slide") && lower.ends_with(".xml") {
            slide_count += 1;
        } else if lower == "docprops/app.xml" {
            let _ = entry.read_to_string(&mut app_xml);
        } else if is_thumbnail_entry(&name)
            && (lower.ends_with(".jpeg") || lower.ends_with(".jpg") || lower.ends_with(".png"))
        {
            thumb_entry_name = Some(name);
        }
    }

    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("docx")
        .to_ascii_lowercase();

    let page_count = match ext.as_str() {
        "pptx" if slide_count > 0 => slide_count,
        "pptx" => extract_xml_tag(&app_xml, "Slides")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1),
        "xlsx" => sheet_count.max(1),
        _ => extract_xml_tag(&app_xml, "Pages")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1),
    };

    let extracted_thumb = if let (Some(out_path), Some(entry_name)) = (thumbnail_out, thumb_entry_name)
    {
        if let Ok(mut entry) = archive.by_name(&entry_name) {
            let mut thumb_bytes = Vec::new();
            if entry.read_to_end(&mut thumb_bytes).is_ok() && !thumb_bytes.is_empty() {
                if let Some(parent) = out_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if fs::write(out_path, &thumb_bytes).is_ok() {
                    Some(out_path.to_string_lossy().into_owned())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let _ = size;
    Ok((
        DocumentBasicInfo {
            page_count,
            width_pt: 0.0,
            height_pt: 0.0,
            image_count,
            pdf_version: extract_xml_tag(&app_xml, "Application")
                .unwrap_or_else(|| ext.to_ascii_uppercase()),
            is_encrypted: false,
        },
        extracted_thumb,
    ))
}

pub fn get_ooxml_metadata(input_path: &Path) -> Result<BTreeMap<String, String>, String> {
    // The info dialog prefetches this tab. Seek directly to core.xml
    // without allocating a second copy of the entire Office package.
    let mut file = fs::File::open(input_path).map_err(|e| format!("Failed to read Office file: {e}"))?;
    let mut header = [0; 4];
    if file.read_exact(&mut header).is_ok() && is_ole2_encrypted(&header) {
        return Err(ENCRYPTED_OFFICE_ERROR.to_string());
    }
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("Failed to parse Office archive: {e}"))?;
    let mut out = BTreeMap::new();
    if let Ok(mut entry) = archive.by_name("docProps/core.xml") {
        let mut xml = String::new();
        if entry.read_to_string(&mut xml).is_ok() {
            for (tag, key) in [
                ("dc:title", "Title"),
                ("dc:creator", "Author"),
                ("dc:subject", "Subject"),
                ("cp:keywords", "Keywords"),
                ("cp:lastModifiedBy", "Last Modified By"),
                ("dcterms:created", "Created"),
                ("dcterms:modified", "Modified"),
            ] {
                if let Some(val) = extract_xml_tag(&xml, tag) {
                    out.insert(key.to_string(), val);
                }
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct OoxmlOptimizeOptions {
    quality: u8,
    image_dpi: Option<u32>,
    is_lossless: bool,
    grayscale: bool,
    strip_metadata: bool,
    strip_annotations: bool,
    strip_thumbnails: bool,
}

fn optimize_raster_media(
    name: &str,
    raw: &[u8],
    options: OoxmlOptimizeOptions,
    progress: &dyn Fn(f32) -> bool,
) -> Option<Vec<u8>> {
    let lower = name.to_ascii_lowercase();
    let is_jpeg = lower.ends_with(".jpg") || lower.ends_with(".jpeg");
    let is_png = lower.ends_with(".png");
    if !is_jpeg && !is_png {
        return None;
    }

    let max_long_side = dpi_to_max_long_side(options.image_dpi);
    // In lossless mode with no resize and no grayscale, leave JPEGs untouched to avoid generational loss.
    if options.is_lossless && is_jpeg && max_long_side.is_none() && !options.grayscale {
        return None;
    }

    let mut img = image::load_from_memory(raw).ok()?;
    if !progress(0.2) { return None; }
    let mut modified = false;

    if let Some(max_dim) = max_long_side {
        let long_side = img.width().max(img.height());
        if long_side > max_dim {
            let scale = max_dim as f64 / long_side as f64;
            let new_w = ((img.width() as f64) * scale).round().max(1.0) as u32;
            let new_h = ((img.height() as f64) * scale).round().max(1.0) as u32;
            img = img.resize_exact(new_w, new_h, FilterType::Lanczos3);
            modified = true;
        }
    }

    if options.grayscale {
        img = DynamicImage::ImageLuma8(img.to_luma8());
        modified = true;
    }

    // A DPI cap above the actual image dimensions did not require a resize.
    // Re-encoding an unchanged JPEG here would introduce generational loss.
    if options.is_lossless && is_jpeg && !modified {
        return None;
    }
    if !progress(0.6) { return None; }
    let mut encoded = Vec::new();
    if is_jpeg {
        let q = if options.is_lossless {
            92
        } else {
            options.quality.clamp(5, 95)
        };
        let mut encoder = JpegEncoder::new_with_quality(&mut encoded, q);
        if options.grayscale {
            let luma = img.to_luma8();
            encoder
                .encode(&luma, luma.width(), luma.height(), ColorType::L8.into())
                .ok()?;
        } else {
            let rgb = img.to_rgb8();
            encoder
                .encode(&rgb, rgb.width(), rgb.height(), ColorType::Rgb8.into())
                .ok()?;
        }
    } else if is_png {
        let encoder = PngEncoder::new_with_quality(
            &mut encoded,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        );
        if options.grayscale {
            let luma = img.to_luma8();
            encoder
                .write_image(&luma, luma.width(), luma.height(), ColorType::L8.into())
                .ok()?;
        } else {
            let rgba = img.to_rgba8();
            let has_alpha = rgba.pixels().any(|p| p.0[3] < 255);
            if has_alpha {
                encoder
                    .write_image(&rgba, rgba.width(), rgba.height(), ColorType::Rgba8.into())
                    .ok()?;
            } else {
                let rgb = img.to_rgb8();
                encoder
                    .write_image(&rgb, rgb.width(), rgb.height(), ColorType::Rgb8.into())
                    .ok()?;
            }
        }
    }

    if !encoded.is_empty() && (modified || encoded.len() < raw.len()) {
        Some(encoded)
    } else {
        None
    }
}

fn rewrite_core_xml(
    xml: &str,
    strip_metadata: bool,
    metadata: Option<&DocumentMetadataConfig>,
) -> String {
    let mut out = xml.to_string();
    if strip_metadata {
        for tag in [
            "dc:title",
            "dc:creator",
            "dc:subject",
            "cp:keywords",
            "dc:description",
            "cp:lastModifiedBy",
        ] {
            out = replace_or_clear_xml_tag(&out, tag, None);
        }
    }
    if let Some(meta) = metadata {
        if let Some(ref v) = meta.title {
            out = replace_or_clear_xml_tag(&out, "dc:title", Some(v));
        }
        if let Some(ref v) = meta.author {
            out = replace_or_clear_xml_tag(&out, "dc:creator", Some(v));
        }
        if let Some(ref v) = meta.subject {
            out = replace_or_clear_xml_tag(&out, "dc:subject", Some(v));
        }
        if let Some(ref v) = meta.keywords {
            out = replace_or_clear_xml_tag(&out, "cp:keywords", Some(v));
        }
    }
    out
}

fn optimize_ooxml_bytes(
    source_bytes: &[u8],
    options: OoxmlOptimizeOptions,
    metadata: Option<&DocumentMetadataConfig>,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &dyn Fn(f32),
) -> Result<Vec<u8>, String> {
    if is_cancelled() {
        return Err(CANCELLED_ERROR.to_string());
    }

    let mut archive = ZipArchive::new(Cursor::new(source_bytes))
        .map_err(|e| format!("Failed to parse Office archive: {e}"))?;
    // Inspect only a bounded header per image, never decode a bitmap twice.
    let mut weights = Vec::with_capacity(archive.len());
    let mut header = Vec::new();
    let copy_jpeg = options.is_lossless && options.image_dpi.is_none() && !options.grayscale;
    for i in 0..archive.len() {
        if is_cancelled() {
            return Err(CANCELLED_ERROR.to_string());
        }
        let entry = archive.by_index(i)
            .map_err(|e| format!("Failed to inspect archive entry: {e}"))?;
        let name = entry.name();
        if entry.is_dir()
            || (options.strip_thumbnails && is_thumbnail_entry(name))
            || (options.strip_annotations && is_comment_entry(name))
        {
            weights.push(0.);
            continue;
        }
        let bytes = entry.size();
        let lower = name.to_ascii_lowercase();
        let jpeg = lower.ends_with(".jpg") || lower.ends_with(".jpeg");
        let image = is_media_entry(name) && (lower.ends_with(".png") || (jpeg && !copy_jpeg));
        let pixels = if image {
            header.clear();
            entry.take(32 * 1024).read_to_end(&mut header).ok()
                .and_then(|_| image::ImageReader::new(Cursor::new(&header)).with_guessed_format().ok())
                .and_then(|reader| reader.into_dimensions().ok())
                .map(|(w, h)| u64::from(w) * u64::from(h))
        } else {
            None
        };
        weights.push(weight(bytes, image, pixels));
    }
    on_progress(1.);
    let mut work = Work::new(weights.iter().sum(), 1., 98., on_progress);

    let mut out_cursor = Cursor::new(Vec::with_capacity(source_bytes.len()));
    {
        let mut writer = ZipWriter::new(&mut out_cursor);
        let deflate_best = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        for (i, entry_weight) in weights.into_iter().enumerate() {
            if is_cancelled() {
                return Err(CANCELLED_ERROR.to_string());
            }

            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed to read archive entry: {e}"))?;
            let name = entry.name().to_string();

            if entry.is_dir() {
                let _ = writer.add_directory(&name, stored);
                continue;
            }

            if entry_weight == 0. {
                continue;
            }

            let progress = work.item(entry_weight);
            let mut raw = Vec::new();
            entry
                .read_to_end(&mut raw)
                .map_err(|e| format!("Failed to read entry {name}: {e}"))?;

            if is_cancelled() { return Err(CANCELLED_ERROR.into()); }
            let lower = name.to_ascii_lowercase();
            let final_bytes = if lower == "docprops/core.xml"
                && (options.strip_metadata || metadata.is_some())
            {
                let xml = String::from_utf8_lossy(&raw);
                rewrite_core_xml(&xml, options.strip_metadata, metadata).into_bytes()
            } else if is_raster_media_entry(&name) {
                optimize_raster_media(&name, &raw, options, &|fraction| {
                    progress(fraction);
                    !is_cancelled()
                }).unwrap_or(raw)
            } else {
                raw
            };

            if is_cancelled() { return Err(CANCELLED_ERROR.into()); }
            let file_opts = if is_media_entry(&name)
                && (lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                    || lower.ends_with(".png")
                    || lower.ends_with(".webp")
                    || lower.ends_with(".mp4"))
            {
                stored
            } else {
                deflate_best
            };

            writer
                .start_file(&name, file_opts)
                .map_err(|e| format!("Failed to write entry {name}: {e}"))?;
            writer
                .write_all(&final_bytes)
                .map_err(|e| format!("Failed to write entry bytes {name}: {e}"))?;

            progress(1.);
        }

        if is_cancelled() { return Err(CANCELLED_ERROR.into()); }
        writer
            .finish()
            .map_err(|e| format!("Failed to finalize Office archive: {e}"))?;
    }

    on_progress(100.0);
    Ok(out_cursor.into_inner())
}

pub fn compress_ooxml_file(
    input_path: &Path,
    output_path: &Path,
    config: &DocumentCompressionConfig,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &dyn Fn(f32),
) -> Result<Option<bool>, String> {
    let source_bytes =
        fs::read(input_path).map_err(|e| format!("Failed to read Office file: {e}"))?;
    if is_ole2_encrypted(&source_bytes) {
        return Err(ENCRYPTED_OFFICE_ERROR.to_string());
    }

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create Office output directory: {e}"))?;
    }

    let is_lossless = config.is_lossless.unwrap_or(false);
    let base_options = OoxmlOptimizeOptions {
        quality: config.quality.clamp(1, 100),
        image_dpi: config.image_dpi,
        is_lossless,
        grayscale: config.grayscale.unwrap_or(false),
        strip_metadata: config.strip_metadata.unwrap_or(true),
        strip_annotations: config.strip_annotations.unwrap_or(false),
        strip_thumbnails: config.strip_thumbnails.unwrap_or(false),
    };

    if let Some(ref target) = config.target_size {
        if is_lossless {
            return Err("Target size is not supported with lossless compression.".to_string());
        }
        let target_bytes = target.size_in_bytes;
        let initial_dpi = base_options.image_dpi;
        let mut dpi_candidates: Vec<Option<u32>> = vec![initial_dpi];
        for step in TARGET_SIZE_DPI_STEPS {
            if initial_dpi.is_none_or(|start| step < start) {
                dpi_candidates.push(Some(step));
            }
        }

        let mut best_fitting: Option<Vec<u8>> = None;
        let mut smallest_overall: Option<Vec<u8>> = None;
        let tiers = dpi_candidates.len();
        let steps = quality_steps(TARGET_SIZE_MIN_QUALITY + 1, TARGET_SIZE_MAX_QUALITY);
        let mut search = SearchProgress::default();

        for (tier_idx, dpi) in dpi_candidates.into_iter().enumerate() {
            if is_cancelled() {
                return Err(CANCELLED_ERROR.to_string());
            }
            let low_probe = optimize_ooxml_bytes(
                &source_bytes,
                OoxmlOptimizeOptions {
                    quality: TARGET_SIZE_MIN_QUALITY,
                    image_dpi: dpi,
                    is_lossless: false,
                    ..base_options
                },
                config.metadata.as_ref(),
                is_cancelled,
                &search.probe(tiers - tier_idx + steps, on_progress),
            )?;
            if smallest_overall
                .as_ref()
                .is_none_or(|cur| low_probe.len() < cur.len())
            {
                smallest_overall = Some(low_probe.clone());
            }
            if low_probe.len() as u64 > target_bytes {
                continue;
            }
            best_fitting = Some(low_probe);

            let mut lo = TARGET_SIZE_MIN_QUALITY + 1;
            let mut hi = TARGET_SIZE_MAX_QUALITY;
            while lo <= hi {
                if is_cancelled() {
                    return Err(CANCELLED_ERROR.to_string());
                }
                let mid = lo + (hi - lo) / 2;
                let probe = optimize_ooxml_bytes(
                    &source_bytes,
                    OoxmlOptimizeOptions {
                        quality: mid,
                        image_dpi: dpi,
                        is_lossless: false,
                        ..base_options
                    },
                    config.metadata.as_ref(),
                    is_cancelled,
                    &search.probe(quality_steps(lo, hi), on_progress),
                )?;
                let probe_size = probe.len() as u64;
                if smallest_overall
                    .as_ref()
                    .is_none_or(|cur| probe.len() < cur.len())
                {
                    smallest_overall = Some(probe.clone());
                }
                if probe_size <= target_bytes {
                    let ratio = probe_size as f64 / target_bytes.max(1) as f64;
                    best_fitting = Some(probe);
                    if ratio >= TARGET_SIZE_CLOSE_ENOUGH_RATIO {
                        break;
                    }
                    lo = mid.saturating_add(1);
                } else {
                    if mid == 0 {
                        break;
                    }
                    hi = mid.saturating_sub(1);
                }
            }
            break;
        }

        let reached = best_fitting.is_some();
        let best_bytes = best_fitting
            .or(smallest_overall)
            .unwrap_or(source_bytes);
        if is_cancelled() { return Err(CANCELLED_ERROR.into()); }
        fs::write(output_path, best_bytes)
            .map_err(|e| format!("Failed to write compressed Office file: {e}"))?;
        on_progress(100.0);
        return Ok(Some(reached));
    }

    let bytes = optimize_ooxml_bytes(
        &source_bytes,
        base_options,
        config.metadata.as_ref(),
        is_cancelled,
        &|p| on_progress(p * 0.98),
    )?;

    let has_structural_edits = base_options.strip_metadata
        || base_options.grayscale
        || base_options.strip_annotations
        || base_options.strip_thumbnails
        || config.metadata.is_some();

    let final_bytes =
        if is_lossless && !has_structural_edits && bytes.len() > source_bytes.len() {
            source_bytes
        } else {
            bytes
        };

    if is_cancelled() { return Err(CANCELLED_ERROR.into()); }
    fs::write(output_path, final_bytes)
        .map_err(|e| format!("Failed to write compressed Office file: {e}"))?;
    on_progress(100.);
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::domain::DocumentTargetSize;
    use image::RgbImage;
    use nanoid::nanoid;
    use std::path::PathBuf;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("compresso_ooxml_test_{}", nanoid!()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn build_synthetic_docx(path: &Path) {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

            let core_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Original Title</dc:title>
  <dc:creator>Alice</dc:creator>
</cp:coreProperties>"#;
            writer.start_file("docProps/core.xml", stored).unwrap();
            writer.write_all(core_xml.as_bytes()).unwrap();

            let app_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Properties><Pages>4</Pages><Application>Microsoft Word</Application></Properties>"#;
            writer.start_file("docProps/app.xml", stored).unwrap();
            writer.write_all(app_xml.as_bytes()).unwrap();

            writer.start_file("word/comments.xml", stored).unwrap();
            writer.write_all(b"<w:comments/>").unwrap();

            // Embed a 1200x900 high-quality JPEG
            let mut rgb = RgbImage::new(1200, 900);
            for (x, y, px) in rgb.enumerate_pixels_mut() {
                *px = image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]);
            }
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, 98)
                .encode(&rgb, 1200, 900, ColorType::Rgb8.into())
                .unwrap();
            writer.start_file("word/media/image1.jpg", stored).unwrap();
            writer.write_all(&jpeg).unwrap();

            writer.start_file("docProps/thumbnail.jpeg", stored).unwrap();
            writer.write_all(&jpeg[..jpeg.len().min(2048)]).unwrap();

            writer.finish().unwrap();
        }
        fs::write(path, cursor.into_inner()).unwrap();
    }

    #[test]
    fn office_import_reads_info_without_generating_a_preview() {
        use crate::core::probe::{collect_media_paths, probe_media, MediaKind};
        let dir = Fixture::new();
        let inputs = [dir.path("report.DOCX"), dir.path("deck.pptx"), dir.path("budget.xlsx")];
        build_synthetic_docx(&inputs[0]);
        build_synthetic_pptx(&inputs[1]);
        build_synthetic_xlsx(&inputs[2]);
        let paths = collect_media_paths(&inputs);
        assert_eq!(paths.len(), 3);
        for ((path, rel), count) in paths.into_iter().zip([4, 3, 2]) {
            let item = probe_media(path, rel).unwrap();
            assert_eq!(item.kind, MediaKind::Document);
            assert!(item.thumbnail_path.is_none());
            assert!(item.width.is_none() && item.height.is_none());
            assert!(item.mime_type.starts_with("application/vnd.openxmlformats-officedocument."));
            assert_eq!(item.document_info.unwrap().page_count, count);
        }
        let locked = dir.path("locked.docx");
        fs::write(&locked, OLE2_MAGIC).unwrap();
        assert_eq!(probe_media(locked, None).unwrap_err(), ENCRYPTED_OFFICE_ERROR);
    }

    #[test]
    fn ooxml_inspect_and_compress_docx() {
        let dir = Fixture::new();
        let input = dir.path("sample.docx");
        let output = dir.path("out.docx");
        let thumb = dir.path("thumb.jpg");
        build_synthetic_docx(&input);

        let (info, extracted_thumb) = inspect_ooxml(&input, Some(&thumb)).unwrap();
        assert_eq!(info.pdf_version, "Microsoft Word");
        assert_eq!(info.page_count, 4);
        assert_eq!(info.image_count, 1);
        assert!(extracted_thumb.is_some());

        let meta = get_ooxml_metadata(&input).unwrap();
        assert_eq!(meta.get("Title").map(String::as_str), Some("Original Title"));

        let cfg = DocumentCompressionConfig {
            document_id: "docx-1".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "docx".to_string(),
            is_lossless: Some(false),
            quality: 50,
            image_dpi: Some(72),
            grayscale: Some(true),
            strip_metadata: Some(false),
            strip_annotations: Some(true),
            strip_thumbnails: Some(true),
            metadata: Some(DocumentMetadataConfig {
                title: Some("Updated Title".to_string()),
                author: Some("CompressO".to_string()),
                subject: None,
                keywords: None,
            }),
            ..Default::default()
        };

        compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();
        let in_size = fs::metadata(&input).unwrap().len();
        let out_size = fs::metadata(&output).unwrap().len();
        assert!(out_size < in_size, "Expected compressed DOCX to be smaller");

        let out_meta = get_ooxml_metadata(&output).unwrap();
        assert_eq!(out_meta.get("Title").map(String::as_str), Some("Updated Title"));
        assert_eq!(out_meta.get("Author").map(String::as_str), Some("CompressO"));

        // Verify comments & thumbnail were stripped
        let out_bytes = fs::read(&output).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(out_bytes)).unwrap();
        assert!(archive.by_name("word/comments.xml").is_err());
        assert!(archive.by_name("docProps/thumbnail.jpeg").is_err());
    }

    fn sample_jpeg() -> Vec<u8> {
        let mut rgb = RgbImage::new(1200, 900);
        for (x, y, px) in rgb.enumerate_pixels_mut() {
            *px = image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]);
        }
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 98)
            .encode(&rgb, 1200, 900, ColorType::Rgb8.into())
            .unwrap();
        jpeg
    }

    #[test]
    fn lossless_preserves_jpeg_bytes_below_the_dpi_limit() {
        let jpeg = sample_jpeg();
        let options = OoxmlOptimizeOptions {
            quality: 100,
            image_dpi: Some(150),
            is_lossless: true,
            grayscale: false,
            strip_metadata: true,
            strip_annotations: false,
            strip_thumbnails: false,
        };
        assert!(optimize_raster_media("word/media/photo.jpg", &jpeg, options, &|_| true).is_none());
    }

    fn build_office_package(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            for (name, bytes) in entries {
                writer.start_file(*name, stored).unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap();
        }
        fs::write(path, cursor.into_inner()).unwrap();
    }

    fn core_xml(title: &str, creator: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>{creator}</dc:creator></cp:coreProperties>"#
        )
        .into_bytes()
    }

    fn build_synthetic_pptx(path: &Path) {
        let mut entries: Vec<(&str, Vec<u8>)> = vec![
            ("docProps/core.xml", core_xml("Deck Title", "Alice")),
            (
                "docProps/app.xml",
                br#"<Properties><Slides>3</Slides><Application>Microsoft Office PowerPoint</Application></Properties>"#.to_vec(),
            ),
            ("ppt/presentation.xml", b"<p:presentation/>".to_vec()),
            ("ppt/comments/comment1.xml", b"<p:cmLst/>".to_vec()),
            ("ppt/media/image1.jpg", sample_jpeg()),
        ];
        for name in [
            "ppt/slides/slide1.xml",
            "ppt/slides/slide2.xml",
            "ppt/slides/slide3.xml",
        ] {
            entries.push((name, b"<p:sld/>".to_vec()));
        }
        build_office_package(path, &entries);
    }

    fn build_synthetic_xlsx(path: &Path) {
        let entries: Vec<(&str, Vec<u8>)> = vec![
            ("docProps/core.xml", core_xml("Secret Figures", "Bob")),
            (
                "docProps/app.xml",
                br#"<Properties><Application>Microsoft Excel</Application></Properties>"#.to_vec(),
            ),
            ("xl/workbook.xml", b"<workbook/>".to_vec()),
            ("xl/worksheets/sheet1.xml", b"<worksheet/>".to_vec()),
            ("xl/worksheets/sheet2.xml", b"<worksheet/>".to_vec()),
            ("xl/media/image1.jpg", sample_jpeg()),
        ];
        build_office_package(path, &entries);
    }

    fn entry_names(path: &Path) -> Vec<String> {
        let bytes = fs::read(path).unwrap();
        let archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        archive.file_names().map(str::to_string).collect()
    }

    #[test]
    fn slide_xml_before_a_large_image_does_not_dominate_progress() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        let names: Vec<_> = (1..=36).map(|i| format!("ppt/slides/slide{i}.xml")).collect();
        let mut parts: Vec<_> = names.iter().map(|name| (name.as_str(), b"<p:sld/>".to_vec())).collect();
        parts.push(("ppt/media/image1.jpg", sample_jpeg()));
        build_office_package(&input, &parts);

        let cfg = DocumentCompressionConfig { quality: 50, ..Default::default() };
        let values = std::cell::RefCell::new(Vec::new());
        let check = crate::core::document_progress::check_output(&output);
        compress_ooxml_file(&input, &output, &cfg, &|| false, &|p| {
            check(p);
            values.borrow_mut().push(p);
        }).unwrap();
        let values = values.into_inner();
        assert_eq!(values.last(), Some(&100.));
        // The first substantial increments should represent image work.
        assert!(values.iter().any(|p| (15.0..30.0).contains(p)));
        assert!(values.iter().any(|p| (50.0..70.0).contains(p)));
    }

    #[test]
    fn cancelling_office_during_image_work_stops_before_output() {
        let dir = Fixture::new();
        for (ext, folder) in [("pptx", "ppt"), ("docx", "word"), ("xlsx", "xl")] {
            let input = dir.path(&format!("in.{ext}"));
            let output = dir.path(&format!("out.{ext}"));
            let part = format!("{folder}/media/image1.jpg");
            build_office_package(&input, &[(&part, sample_jpeg())]);
            let cfg = DocumentCompressionConfig { quality: 50, ..Default::default() };
            let cancelled = std::cell::Cell::new(false);
            let result = compress_ooxml_file(&input, &output, &cfg, &|| cancelled.get(), &|p| {
                assert!(p < 50.);
                if p > 10. { cancelled.set(true); }
            });
            assert_eq!(result.unwrap_err(), CANCELLED_ERROR);
            assert!(!output.exists());
        }
    }

    #[test]
    fn failed_office_write_does_not_signal_completion() {
        let dir = Fixture::new();
        let input = dir.path("book.xlsx");
        build_synthetic_xlsx(&input);
        let output = dir.path("directory");
        fs::create_dir(&output).unwrap();
        let cfg = DocumentCompressionConfig { quality: 50, ..Default::default() };
        assert!(compress_ooxml_file(&input, &output, &cfg, &|| false, &|p| assert!(p < 100.)).is_err());
    }

    #[test]
    fn inspects_pptx_slides_and_keeps_slide_parts() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        build_synthetic_pptx(&input);

        let (info, _) = inspect_ooxml(&input, None).unwrap();
        assert_eq!(info.page_count, 3);
        assert_eq!(info.image_count, 1);

        let cfg = DocumentCompressionConfig {
            document_id: "pptx-1".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            quality: 40,
            image_dpi: Some(72),
            strip_annotations: Some(true),
            ..Default::default()
        };
        let reached = compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();
        assert_eq!(reached, None);

        assert!(fs::metadata(&output).unwrap().len() < fs::metadata(&input).unwrap().len());
        let names = entry_names(&output);
        for slide in ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml", "ppt/slides/slide3.xml"] {
            assert!(names.iter().any(|n| n == slide), "missing {slide}");
        }
        assert!(!names.iter().any(|n| n == "ppt/comments/comment1.xml"));
    }

    #[test]
    fn counts_pptx_slides_when_app_xml_has_no_slide_count() {
        let dir = Fixture::new();
        let input = dir.path("no-count.pptx");
        let entries: Vec<(&str, Vec<u8>)> = vec![
            (
                "docProps/app.xml",
                br#"<Properties><Application>Keynote</Application></Properties>"#.to_vec(),
            ),
            ("ppt/presentation.xml", b"<p:presentation/>".to_vec()),
            ("ppt/slides/_rels/slide1.xml.rels", b"<Relationships/>".to_vec()),
            ("ppt/slides/slide1.xml", b"<p:sld/>".to_vec()),
            ("ppt/slides/slide2.xml", b"<p:sld/>".to_vec()),
            ("ppt/slides/slide3.xml", b"<p:sld/>".to_vec()),
        ];
        build_office_package(&input, &entries);

        let (info, _) = inspect_ooxml(&input, None).unwrap();
        assert_eq!(info.page_count, 3);
    }

    #[test]
    fn inspects_xlsx_sheets_and_strips_metadata_by_default() {
        let dir = Fixture::new();
        let input = dir.path("book.xlsx");
        let output = dir.path("out.xlsx");
        build_synthetic_xlsx(&input);

        let (info, _) = inspect_ooxml(&input, None).unwrap();
        assert_eq!(info.page_count, 2);
        assert_eq!(info.image_count, 1);

        let cfg = DocumentCompressionConfig {
            document_id: "xlsx-1".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "xlsx".to_string(),
            quality: 40,
            image_dpi: Some(72),
            ..Default::default()
        };
        compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();

        let names = entry_names(&output);
        assert!(names.iter().any(|n| n == "xl/worksheets/sheet1.xml"));
        assert!(names.iter().any(|n| n == "xl/worksheets/sheet2.xml"));
        let meta = get_ooxml_metadata(&output).unwrap();
        assert!(meta.get("Title").is_none_or(|t| t.is_empty()));
        assert!(meta.get("Author").is_none_or(|t| t.is_empty()));
    }

    #[test]
    fn metadata_edits_apply_to_pptx() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        build_synthetic_pptx(&input);

        let cfg = DocumentCompressionConfig {
            document_id: "pptx-meta".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            quality: 80,
            strip_metadata: Some(false),
            metadata: Some(DocumentMetadataConfig {
                title: Some("Board Deck".to_string()),
                author: None,
                subject: Some("Q3 & Q4".to_string()),
                keywords: Some("finance, plan".to_string()),
            }),
            ..Default::default()
        };
        compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();

        let meta = get_ooxml_metadata(&output).unwrap();
        assert_eq!(meta.get("Title").map(String::as_str), Some("Board Deck"));
        assert_eq!(meta.get("Subject").map(String::as_str), Some("Q3 & Q4"));
        assert_eq!(meta.get("Keywords").map(String::as_str), Some("finance, plan"));
        assert_eq!(meta.get("Author").map(String::as_str), Some("Alice"));
    }

    #[test]
    fn strip_metadata_clears_pptx_properties() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        build_synthetic_pptx(&input);

        let cfg = DocumentCompressionConfig {
            document_id: "pptx-strip".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            quality: 80,
            strip_metadata: Some(true),
            ..Default::default()
        };
        compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();

        let meta = get_ooxml_metadata(&output).unwrap();
        assert!(meta.get("Title").is_none_or(|t| t.is_empty()));
        assert!(meta.get("Author").is_none_or(|t| t.is_empty()));
    }

    #[test]
    fn one_shot_metadata_is_written_even_when_stripping() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        build_synthetic_pptx(&input);

        let cfg = DocumentCompressionConfig {
            document_id: "pptx-set".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            quality: 80,
            strip_metadata: Some(true),
            metadata: Some(DocumentMetadataConfig {
                title: Some("Board Deck".to_string()),
                author: None,
                subject: None,
                keywords: None,
            }),
            ..Default::default()
        };
        compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap();

        let meta = get_ooxml_metadata(&output).unwrap();
        assert_eq!(meta.get("Title").map(String::as_str), Some("Board Deck"));
        assert!(meta.get("Author").is_none_or(|t| t.is_empty()));
    }

    #[test]
    fn target_size_reports_whether_the_goal_was_reached() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        build_synthetic_pptx(&input);

        let base = DocumentCompressionConfig {
            document_id: "pptx-target".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            quality: 80,
            image_dpi: Some(150),
            ..Default::default()
        };

        let generous = dir.path("generous.pptx");
        let cfg = DocumentCompressionConfig {
            target_size: Some(DocumentTargetSize {
                size_in_bytes: 50_000_000,
            }),
            ..base.clone()
        };
        let reached = compress_ooxml_file(
            &input, &generous, &cfg, &|| false,
            &crate::core::document_progress::check_output(&generous),
        ).unwrap();
        assert_eq!(reached, Some(true));
        assert!(fs::metadata(&generous).unwrap().len() <= 50_000_000);

        let tight = dir.path("tight.pptx");
        let cfg = DocumentCompressionConfig {
            target_size: Some(DocumentTargetSize { size_in_bytes: 1 }),
            ..base
        };
        let reached = compress_ooxml_file(
            &input, &tight, &cfg, &|| false,
            &crate::core::document_progress::check_output(&tight),
        ).unwrap();
        assert_eq!(reached, Some(false));
        assert!(tight.exists(), "the smallest attempt is still written");
    }

    #[test]
    fn target_size_is_refused_with_lossless_compression() {
        let dir = Fixture::new();
        let input = dir.path("deck.pptx");
        let output = dir.path("out.pptx");
        build_synthetic_pptx(&input);

        let cfg = DocumentCompressionConfig {
            document_id: "pptx-lossless".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "pptx".to_string(),
            is_lossless: Some(true),
            quality: 80,
            target_size: Some(DocumentTargetSize {
                size_in_bytes: 1_000_000,
            }),
            ..Default::default()
        };
        let err = compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap_err();
        assert!(err.contains("Target size is not supported with lossless"));
        assert!(!output.exists());
    }

    #[test]
    fn encrypted_office_files_are_refused() {
        let dir = Fixture::new();
        let input = dir.path("locked.docx");
        let output = dir.path("out.docx");
        let mut bytes = OLE2_MAGIC.to_vec();
        bytes.extend_from_slice(&[0u8; 64]);
        fs::write(&input, bytes).unwrap();

        let cfg = DocumentCompressionConfig {
            document_id: "locked".to_string(),
            document_path: input.to_string_lossy().into_owned(),
            convert_to_extension: "docx".to_string(),
            quality: 80,
            ..Default::default()
        };
        let err = compress_ooxml_file(&input, &output, &cfg, &|| false, &|_| {}).unwrap_err();
        assert_eq!(err, ENCRYPTED_OFFICE_ERROR);
        assert!(inspect_ooxml(&input, None).is_err());
    }

    #[test]
    fn office_supports_native_pdf_and_image_outputs() {
        assert_eq!(office_conversion_error("docx", "docx"), None);
        assert_eq!(office_conversion_error("pptx", "-"), None);
        assert_eq!(office_conversion_error("xlsx", ""), None);
        assert_eq!(office_conversion_error("docx", ".DOCX"), None);

        assert_eq!(office_conversion_error("docx", "pdf"), None);
        assert_eq!(office_conversion_error("pdf", "png"), None);
        assert!(office_conversion_error("pptx", "png").is_none());
        assert!(office_conversion_error("pptx", "docx").is_some());
        assert!(office_conversion_error("xlsx", ".PDF").is_none());
    }
}

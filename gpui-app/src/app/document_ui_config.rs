//! Document settings model (PDF) — GPUI equivalent of Tauri's `DocumentConfig`
//! (`src/types/app.ts`, `documentConfigInitialState` in `-state.ts`,
//! `-compression.ts` document branch, and `document-settings/*`).

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::core::contract::spec::{is_document_image_format, DOCUMENT_METADATA_KEYS};
use crate::core::domain::{
    DocumentBasicInfo, DocumentCompressionConfig, DocumentMetadataConfig, DocumentTargetSize,
};
use crate::core::probe::ProbedMedia;

pub const DEFAULT_TARGET_SIZE_KB: f64 = 1000.0;

#[derive(Debug, Clone)]
pub struct DocumentUiConfig {
    /// `"-"` (same as input), `"pdf"`, or a document image output (`png`, `jpg`, …).
    pub convert_to_extension: String,
    pub lossless: bool,
    /// 1..=100
    pub quality: u16,
    /// `None` = keep original image resolution
    pub image_dpi: Option<u32>,
    pub grayscale: bool,
    /// `"quality"` or `"targetSize"`
    pub mode: String,
    pub target_size_kb: f64,
    pub strip_metadata: bool,
    pub strip_annotations: bool,
    pub strip_bookmarks: bool,
    pub strip_thumbnails: bool,
    pub metadata: DocumentMetadataConfig,
    pub should_select_pages: bool,
    /// 1-based selected pages (when `should_select_pages` is enabled).
    pub selected_pages: Option<Vec<u32>>,
    /// Full 1-based page order when the user reordered pages.
    pub page_order: Option<Vec<u32>>,
    /// Per-page clockwise rotation deltas keyed by 1-based original page.
    pub page_rotations: Option<HashMap<u32, i32>>,
    pub split_pages: bool,
    pub merge_pdfs: bool,
    pub preset_name: String,
}

impl Default for DocumentUiConfig {
    fn default() -> Self {
        Self {
            convert_to_extension: "-".to_string(),
            lossless: false,
            quality: 50,
            image_dpi: Some(150),
            grayscale: false,
            mode: "quality".to_string(),
            target_size_kb: DEFAULT_TARGET_SIZE_KB,
            strip_metadata: true,
            strip_annotations: false,
            strip_bookmarks: false,
            strip_thumbnails: false,
            metadata: DocumentMetadataConfig::default(),
            should_select_pages: false,
            selected_pages: None,
            page_order: None,
            page_rotations: None,
            split_pages: false,
            merge_pdfs: false,
            preset_name: "Standard".to_string(),
        }
    }
}

impl DocumentUiConfig {
    pub fn is_target_size_mode(&self) -> bool {
        self.mode == "targetSize"
    }

    /// Output extension: `"-"` resolves to the source extension.
    pub fn resolved_extension(&self, source_ext: &str) -> String {
        let trimmed = self.convert_to_extension.trim().trim_start_matches('.');
        if trimmed.is_empty() || trimmed == "-" {
            source_ext.to_ascii_lowercase()
        } else {
            trimmed.to_ascii_lowercase()
        }
    }

    pub fn is_image_output(&self, source_ext: &str) -> bool {
        is_document_image_format(&self.resolved_extension(source_ext))
    }

    pub fn uses_pdf_modify(&self, source_ext: &str) -> bool {
        !self.is_image_output(source_ext)
    }

    pub fn is_split_output(&self, source_ext: &str, is_merge_batch: bool) -> bool {
        !is_merge_batch
            && self.should_select_pages
            && self.split_pages
            && !self.is_image_output(source_ext)
    }

    pub fn supports_target_size(&self, source_ext: &str) -> bool {
        !self.lossless
            && !self.is_image_output(source_ext)
            && !self.is_split_output(source_ext, false)
    }

    /// Effective image DPI passed to the backend: target-size mode lets the
    /// backend pick DPI tiers (unless lossless).
    pub fn effective_image_dpi(&self) -> Option<u32> {
        if self.is_target_size_mode() && !self.lossless {
            None
        } else {
            self.image_dpi
        }
    }

    pub fn to_domain_config(
        &self,
        media: &ProbedMedia,
        is_merge_batch: bool,
    ) -> DocumentCompressionConfig {
        let source_ext = media.extension.to_ascii_lowercase();
        let output_ext = self.resolved_extension(&source_ext);
        let page_count = media
            .document_info
            .as_ref()
            .map(|i| i.page_count)
            .unwrap_or(0);

        let selected_pages = if self.should_select_pages && page_count > 0 {
            let total = page_count;
            let order: Vec<u32> = self
                .page_order
                .clone()
                .filter(|o| o.len() == total as usize)
                .unwrap_or_else(|| (1..=total).collect());
            let selected_set: std::collections::HashSet<u32> = self
                .selected_pages
                .clone()
                .unwrap_or_else(|| order.clone())
                .into_iter()
                .collect();
            let ordered: Vec<u32> = order
                .into_iter()
                .filter(|p| selected_set.contains(p))
                .collect();
            let is_identity = ordered.len() == total as usize
                && ordered.iter().enumerate().all(|(i, p)| *p == (i as u32 + 1));
            if is_identity { None } else { Some(ordered) }
        } else {
            None
        };

        let page_rotations = if self.should_select_pages {
            self.page_rotations.as_ref().and_then(|m| {
                let filtered: HashMap<u32, i32> = m
                    .iter()
                    .filter(|(_, deg)| (**deg % 360 + 360) % 360 != 0)
                    .map(|(k, v)| (*k, *v))
                    .collect();
                if filtered.is_empty() { None } else { Some(filtered) }
            })
        } else {
            None
        };

        let split_output = self.is_split_output(&source_ext, is_merge_batch);
        let target_size = if self.is_target_size_mode() && !self.lossless && !split_output {
            Some(DocumentTargetSize {
                size_in_bytes: (self.target_size_kb * 1000.0).round().max(0.0) as u64,
            })
        } else {
            None
        };

        let metadata = if !self.strip_metadata {
            let clean = |s: &Option<String>| {
                s.as_ref()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            };
            Some(DocumentMetadataConfig {
                title: clean(&self.metadata.title),
                author: clean(&self.metadata.author),
                subject: clean(&self.metadata.subject),
                keywords: clean(&self.metadata.keywords),
            })
        } else {
            None
        };

        DocumentCompressionConfig {
            document_id: media.id.clone(),
            document_path: media.path.to_string_lossy().to_string(),
            convert_to_extension: output_ext,
            is_lossless: Some(self.lossless),
            quality: if self.lossless { 100 } else { self.quality.clamp(1, 100) as u8 },
            image_dpi: self.effective_image_dpi(),
            grayscale: Some(self.grayscale),
            strip_metadata: Some(self.strip_metadata),
            strip_annotations: Some(self.strip_annotations),
            strip_bookmarks: Some(self.strip_bookmarks),
            strip_thumbnails: Some(self.strip_thumbnails),
            metadata,
            selected_pages,
            page_rotations,
            split_pages: Some(split_output),
            target_size,
        }
    }

    /// Internal preset-settings JSON (mirrors Tauri `documentPresetFields`).
    pub fn to_preset_settings(&self) -> Value {
        json!({
            "convertToExtension": self.convert_to_extension,
            "isLossless": self.lossless,
            "quality": self.quality,
            "imageDpi": match self.image_dpi { Some(v) => json!(v), None => Value::Null },
            "grayscale": self.grayscale,
            "shouldUseTargetSize": self.is_target_size_mode(),
            "targetSizeInKB": self.target_size_kb,
            "shouldStripMetadata": self.strip_metadata,
            "stripAnnotations": self.strip_annotations,
            "stripBookmarks": self.strip_bookmarks,
            "stripThumbnails": self.strip_thumbnails,
        })
    }

    pub fn apply_preset_settings(&mut self, settings: &Value) {
        let get_bool = |k: &str, fallback: bool| {
            settings.get(k).and_then(Value::as_bool).unwrap_or(fallback)
        };
        if let Some(ext) = settings.get("convertToExtension").and_then(Value::as_str) {
            self.convert_to_extension = ext.to_string();
        }
        self.lossless = get_bool("isLossless", false);
        if let Some(q) = settings.get("quality").and_then(Value::as_u64) {
            self.quality = q.clamp(1, 100) as u16;
        }
        match settings.get("imageDpi") {
            Some(Value::Null) => self.image_dpi = None,
            Some(v) => {
                if let Some(dpi) = v.as_u64() {
                    self.image_dpi = Some(dpi as u32);
                }
            }
            None => {}
        }
        self.grayscale = get_bool("grayscale", false);
        self.mode = if get_bool("shouldUseTargetSize", false) {
            "targetSize".to_string()
        } else {
            "quality".to_string()
        };
        if let Some(kb) = settings.get("targetSizeInKB").and_then(Value::as_f64) {
            self.target_size_kb = kb;
        }
        self.strip_metadata = get_bool("shouldStripMetadata", true);
        self.strip_annotations = get_bool("stripAnnotations", false);
        self.strip_bookmarks = get_bool("stripBookmarks", false);
        self.strip_thumbnails = get_bool("stripThumbnails", false);
    }

    pub fn snapshot(&self) -> String {
        self.to_preset_settings().to_string()
    }

    // -- Page selection helpers (mirror Tauri PageSelection.tsx) --

    pub fn display_order(&self, page_count: u32) -> Vec<u32> {
        self.page_order
            .clone()
            .filter(|o| o.len() == page_count as usize)
            .unwrap_or_else(|| (1..=page_count).collect())
    }

    pub fn selected_set(&self, page_count: u32) -> std::collections::HashSet<u32> {
        if !self.should_select_pages {
            return (1..=page_count).collect();
        }
        self.selected_pages
            .clone()
            .unwrap_or_else(|| (1..=page_count).collect())
            .into_iter()
            .collect()
    }

    pub fn is_page_selection_modified(&self, page_count: u32) -> bool {
        if page_count == 0 {
            return false;
        }
        let order = self.display_order(page_count);
        let selected = self.selected_set(page_count);
        let selected_count = selected.len() as u32;
        let rotations = self.page_rotations.as_ref().is_some_and(|r| {
            r.values().any(|d| normalize_rotation(*d) != 0)
        });
        let reordered = order.iter().enumerate().any(|(i, p)| *p != i as u32 + 1);
        selected_count != page_count
            || rotations
            || reordered
            || (!self.is_image_output("pdf") && self.split_pages)
    }

    pub fn reset_page_edits(&mut self, page_count: u32) {
        self.selected_pages = Some((1..=page_count).collect());
        self.page_order = None;
        self.page_rotations = None;
        self.split_pages = false;
    }

    /// Mirrors Tauri `handleReorderDrop`: move `from_page` before/after
    /// `target_page` in the display order; clears `page_order` when identity.
    pub fn reorder_pages(
        &mut self,
        page_count: u32,
        from_page: u32,
        target_page: u32,
        after: bool,
    ) -> bool {
        if from_page == target_page || page_count == 0 {
            return false;
        }
        let mut next_order = self.display_order(page_count);
        let Some(from_idx) = next_order.iter().position(|p| *p == from_page) else {
            return false;
        };
        next_order.remove(from_idx);
        let Some(target_idx) = next_order.iter().position(|p| *p == target_page) else {
            return false;
        };
        let insert_idx = if after { target_idx + 1 } else { target_idx };
        next_order.insert(insert_idx, from_page);
        let is_identity = next_order
            .iter()
            .enumerate()
            .all(|(idx, p)| *p == idx as u32 + 1);
        self.page_order = if is_identity { None } else { Some(next_order) };
        true
    }

    pub fn rotate_pages(&mut self, pages: &[u32], delta: i32) {
        let Some(rotations) = self.page_rotations.as_mut() else {
            self.page_rotations = Some(HashMap::new());
            return self.rotate_pages(pages, delta);
        };
        for &page in pages {
            let next = normalize_rotation(rotations.get(&page).copied().unwrap_or(0) + delta);
            if next == 0 {
                rotations.remove(&page);
            } else {
                rotations.insert(page, next);
            }
        }
        if rotations.is_empty() {
            self.page_rotations = None;
        }
    }

    pub fn rotate_page(&mut self, page: u32, delta: i32) {
        self.rotate_pages(&[page], delta);
    }

    pub fn page_rotation(&self, page: u32) -> i32 {
        self.page_rotations
            .as_ref()
            .and_then(|r| r.get(&page).copied())
            .map(normalize_rotation)
            .unwrap_or(0)
    }
}

pub fn normalize_rotation(deg: i32) -> i32 {
    ((deg % 360) + 360) % 360
}

pub fn format_page_ranges(pages: &[u32]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<u32> = pages.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut start = sorted[0];
    let mut end = sorted[0];
    for &p in &sorted[1..] {
        if p == end + 1 {
            end = p;
        } else {
            parts.push(if start == end {
                format!("{start}")
            } else {
                format!("{start}-{end}")
            });
            start = p;
            end = p;
        }
    }
    parts.push(if start == end {
        format!("{start}")
    } else {
        format!("{start}-{end}")
    });
    parts.join(", ")
}

pub fn parse_page_ranges(input: &str, max_page: u32) -> Option<Vec<u32>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut result = std::collections::BTreeSet::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let a = a.trim();
            let b = b.trim();
            let start = if a.is_empty() {
                1
            } else {
                a.parse::<u32>().ok()?
            };
            let end = if b.is_empty() {
                max_page
            } else {
                b.parse::<u32>().ok()?
            };
            if start < 1 || end < 1 {
                return None;
            }
            let lo = start.min(end).max(1);
            let hi = start.max(end).min(max_page.max(1));
            for p in lo..=hi {
                if p >= 1 && p <= max_page {
                    result.insert(p);
                }
            }
            continue;
        }
        let page = part.parse::<u32>().ok()?;
        if page >= 1 && page <= max_page {
            result.insert(page);
        }
    }
    Some(result.into_iter().collect())
}

/// Tauri `estimateDefaultDocumentTargetSizeKB` heuristic.
pub fn estimate_default_target_size_kb(size_bytes: Option<u64>, image_count: Option<u32>) -> f64 {
    const DEFAULT_KB: f64 = 1000.0;
    const MIN_KB: f64 = 10.0;
    let Some(size) = size_bytes.filter(|s| *s > 0) else {
        return DEFAULT_KB;
    };
    let orig_kb = size as f64 / 1000.0;
    let ratio = if image_count.unwrap_or(0) > 0 { 0.35 } else { 0.7 };
    let raw_kb = orig_kb * ratio;
    let step = if raw_kb >= 1000.0 {
        500.0
    } else if raw_kb >= 200.0 {
        50.0
    } else {
        10.0
    };
    let rounded = (raw_kb / step).round() * step;
    let max_kb = (orig_kb * 0.9).floor().max(MIN_KB);
    rounded.min(max_kb).max(MIN_KB)
}

pub fn document_page_count(info: Option<&DocumentBasicInfo>) -> u32 {
    info.map(|i| i.page_count).unwrap_or(0)
}

pub fn metadata_labels() -> &'static [&'static str] {
    DOCUMENT_METADATA_KEYS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_page_ranges_like_tauri() {
        assert_eq!(parse_page_ranges("1-3, 5", 5), Some(vec![1, 2, 3, 5]));
        assert_eq!(parse_page_ranges("", 5), Some(vec![]));
        assert_eq!(parse_page_ranges("2-", 4), Some(vec![2, 3, 4]));
        assert_eq!(parse_page_ranges("abc", 4), None);
        assert_eq!(format_page_ranges(&[1, 2, 3, 5]), "1-3, 5");
    }

    #[test]
    fn default_target_size_matches_heuristic() {
        assert_eq!(estimate_default_target_size_kb(None, None), 1000.0);
        assert_eq!(estimate_default_target_size_kb(Some(2_000_000), Some(3)), 700.0);
        assert_eq!(estimate_default_target_size_kb(Some(200_000), None), 140.0);
    }

    #[test]
    fn rotations_normalize_and_clear() {
        let mut cfg = DocumentUiConfig::default();
        cfg.rotate_page(2, -90);
        assert_eq!(cfg.page_rotation(2), 270);
        cfg.rotate_page(2, 90);
        assert_eq!(cfg.page_rotation(2), 0);
        assert!(cfg.page_rotations.is_none());
    }

    #[test]
    fn reorders_pages_and_clears_when_identity() {
        let mut cfg = DocumentUiConfig::default();
        assert!(cfg.reorder_pages(3, 1, 3, true));
        assert_eq!(cfg.display_order(3), vec![2, 3, 1]);
        assert!(cfg.reorder_pages(3, 1, 2, false));
        assert_eq!(cfg.display_order(3), vec![1, 2, 3]);
        assert!(cfg.page_order.is_none());
        assert!(!cfg.reorder_pages(3, 2, 2, true));
    }
}

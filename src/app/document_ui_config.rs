//! Document settings model (PDF and Office) — GPUI equivalent of Tauri's `DocumentConfig`
//! (`src/types/app.ts`, `documentConfigInitialState` in `-state.ts`,
//! `-compression.ts` document branch, and `document-settings/*`).

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::core::contract::spec::{is_document_image_format, DOCUMENT_METADATA_KEYS};
use crate::core::domain::{
    DocumentBasicInfo, DocumentCompressionConfig, DocumentMetadataConfig,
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
    pub strip_file_dates: bool,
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
            strip_file_dates: true,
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
        crate::core::document::document_output_extension(source_ext, &self.convert_to_extension)
    }

    /// Page operations apply to the rendered output, never to the native package.
    pub fn for_source(&self, ext: &str) -> Self {
        let mut cfg = self.clone();
        if crate::core::ooxml::is_ooxml_extension(ext) {
            cfg.strip_bookmarks = false;
            if !cfg.supports_page_edits(ext) {
                cfg.convert_to_extension = "-".into();
                cfg.merge_pdfs = false;
                cfg.should_select_pages = false;
                cfg.selected_pages = None;
                cfg.page_order = None;
                cfg.page_rotations = None;
                cfg.split_pages = false;
            }
        }
        cfg
    }

    pub fn set_output(&mut self, ext: &str, source: &str) {
        self.convert_to_extension = ext.into();
        if !self.is_pdf_output(source) {
            self.split_pages = false;
        }
        if self.is_image_output(source) {
            self.should_select_pages = false;
            self.mode = "quality".into();
            self.merge_pdfs = false;
        }
        *self = self.for_source(source);
    }

    pub fn is_image_output(&self, source_ext: &str) -> bool {
        is_document_image_format(&self.resolved_extension(source_ext))
    }

    /// The editor is PDF-only. Existing image export contracts can still replay edits.
    pub fn is_pdf_output(&self, source: &str) -> bool {
        self.resolved_extension(source) == "pdf"
    }

    pub fn set_modify_pages(&mut self, enabled: bool, source: &str, count: u32) {
        self.should_select_pages = enabled && self.is_pdf_output(source);
        if self.should_select_pages && self.selected_pages.is_none() {
            self.selected_pages = Some((1..=count).collect());
        }
    }

    pub fn supports_page_edits(&self, source_ext: &str) -> bool {
        let output = self.resolved_extension(source_ext);
        output == "pdf" || is_document_image_format(&output)
    }

    pub fn set_split(&mut self, enabled: bool, source: &str) {
        self.split_pages = enabled && self.is_pdf_output(source);
        if self.split_pages {
            self.merge_pdfs = false;
            self.mode = "quality".into();
        }
    }

    pub fn is_split_output(&self, source_ext: &str, is_merge_batch: bool) -> bool {
        self.is_pdf_output(source_ext)
            && !is_merge_batch
            && self.split_pages
    }

    pub fn supports_target_size(&self, source_ext: &str) -> bool {
        !self.lossless
            && !self.is_image_output(source_ext)
            && !self.is_split_output(source_ext, false)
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

        let edit_pages = self.supports_page_edits(&source_ext) && self.should_select_pages;
        let selected_pages = if edit_pages {
            let ordered = self.ordered_selection(page_count);
            let is_identity = ordered.iter().copied().eq(1..=page_count);
            if is_identity { None } else { Some(ordered) }
        } else {
            None
        };

        let page_rotations = if edit_pages {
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
            metadata,
            selected_pages,
            page_rotations,
            split_pages: Some(split_output),
            ..crate::core::contract::translate::document_config(
                &self.to_preset_settings(), &source_ext, &output_ext,
            )
        }
    }

    /// Internal preset-settings JSON (mirrors Tauri `documentPresetFields`).
    pub fn to_preset_settings(&self) -> Value {
        json!({
            "convertToExtension": &self.convert_to_extension,
            "splitPages": self.split_pages,
            "isLossless": self.lossless,
            "quality": self.quality,
            "imageDpi": match self.image_dpi { Some(v) => json!(v), None => Value::Null },
            "grayscale": self.grayscale,
            "shouldUseTargetSize": self.is_target_size_mode(),
            "targetSizeInKB": self.target_size_kb,
            "stripFileDates": self.strip_file_dates,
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
        self.split_pages = get_bool("splitPages", false);
        if self.split_pages {
            self.merge_pdfs = false;
        }
        self.lossless = get_bool("isLossless", false);
        if let Some(q) = settings.get("quality").and_then(Value::as_f64) {
            self.quality = q.round().clamp(1.0, 100.0) as u16;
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
        self.strip_file_dates = get_bool("stripFileDates", true);
        self.strip_metadata = get_bool("shouldStripMetadata", true);
        self.strip_annotations = get_bool("stripAnnotations", false);
        self.strip_bookmarks = get_bool("stripBookmarks", false);
        self.strip_thumbnails = get_bool("stripThumbnails", false);
        if self.is_image_output("pdf") {
            self.should_select_pages = false;
            self.mode = "quality".into();
            self.merge_pdfs = false;
            self.split_pages = false;
        }
        if self.lossless || self.is_split_output("pdf", false) {
            self.mode = "quality".into();
        }
    }

    /// Include file-specific changes in one-shot exports and history.
    pub fn history_contract(
        &self,
        page_count: u32,
        preset_id: &str,
        store: &crate::core::presets::PresetsStoreData,
    ) -> Value {
        let preset = crate::core::presets::StoredPreset {
            id: preset_id.to_owned(),
            name: self.preset_name.clone(),
            media_type: "document".into(),
            settings: self.to_preset_settings(),
            output: store
                .presets
                .iter()
                .find(|p| p.id == preset_id)
                .and_then(|p| p.output.clone()),
            revision: None,
            updated_at: None,
        };
        let mut contract = crate::core::contract::translate::preset_to_contract(&preset);
        let settings = &mut contract["settings"];
        if !self.strip_metadata {
            for (key, value) in [
                ("title", &self.metadata.title),
                ("author", &self.metadata.author),
                ("subject", &self.metadata.subject),
                ("keywords", &self.metadata.keywords),
            ] {
                if let Some(text) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    settings["metadata"]["set"][key] = json!(text);
                }
            }
        }
        if self.should_select_pages {
            let pages = self.ordered_selection(page_count);
            if !pages.is_empty() {
                settings["modify"]["pages"] = json!(pages);
            }
            if let Some(rotations) = &self.page_rotations {
                settings["modify"]["rotate"] = json!(rotations);
            }
        }
        contract
    }

    pub fn restore_history_edits(&mut self, settings: &Value, page_count: u32) {
        self.metadata =
            serde_json::from_value(settings["metadata"]["set"].clone()).unwrap_or_default();
        let edits = &settings["modify"];
        self.should_select_pages = edits["pages"].is_array() || edits["rotate"].is_object();
        self.split_pages = edits["split"].as_bool().unwrap_or(false);
        self.page_rotations = serde_json::from_value::<HashMap<u32, i32>>(edits["rotate"].clone())
            .ok()
            .map(|mut rotations| {
                rotations.retain(|page, _| *page > 0 && (page_count == 0 || *page <= page_count));
                rotations
            });
        self.selected_pages = None;
        self.page_order = None;
        if let Some(pages) = edits["pages"].as_array() {
            let mut seen = std::collections::HashSet::new();
            let mut order: Vec<_> = pages
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0 && (page_count == 0 || *n <= page_count) && seen.insert(*n))
                .collect();
            self.selected_pages = Some(order.clone());
            order.extend((1..=page_count).filter(|n| !seen.contains(n)));
            if order.iter().copied().ne(1..=page_count) {
                self.page_order = Some(order);
            }
        }
    }

    pub fn snapshot(&self) -> String {
        self.to_preset_settings().to_string()
    }

    // -- Page selection helpers (mirror Tauri PageSelection.tsx) --

    pub fn display_order(&self, page_count: u32) -> Vec<u32> {
        let Some(mut order) = self.page_order.clone() else {
            return (1..=page_count).collect();
        };
        // History can arrive before Office layout. Keep its selected order and
        // append unselected pages once we know the actual rendered count.
        if page_count > 0 && order.len() != page_count as usize {
            let mut seen = std::collections::HashSet::new();
            order.retain(|n| (1..=page_count).contains(n) && seen.insert(*n));
            order.extend((1..=page_count).filter(|n| !seen.contains(n)));
        }
        order
    }

    /// Keep the range field, preview, history and exported pages in the same order.
    pub fn ordered_selection(&self, page_count: u32) -> Vec<u32> {
        let mut order = self.display_order(page_count);
        if self.should_select_pages && self.selected_pages.is_some() {
            let selected = self.selected_set(page_count);
            order.retain(|p| selected.contains(p));
        }
        order
    }

    pub fn apply_page_ranges(&mut self, input: &str, page_count: u32) -> bool {
        let Some(pages) = parse_page_ranges(input, page_count) else {
            return false;
        };
        // Enter can be followed by blur. Do not disturb a drag order on a no-op.
        if pages == self.ordered_selection(page_count) {
            return false;
        }
        // Keep unselected tiles in place. Only permute the selected positions.
        let selected: std::collections::HashSet<_> = pages.iter().copied().collect();
        let mut order = self.display_order(page_count);
        let slots = order.iter_mut().filter(|slot| selected.contains(&**slot));
        for (slot, &page) in slots.zip(&pages) {
            *slot = page;
        }
        self.page_order = order.iter().copied().ne(1..=page_count).then_some(order);
        self.selected_pages = Some(pages);
        true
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
    }

    pub fn reset_page_edits(&mut self, page_count: u32) {
        self.selected_pages = Some((1..=page_count).collect());
        self.page_order = None;
        self.page_rotations = None;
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
    let mut parts = Vec::new();
    let mut remaining = pages;
    while let Some((&first, rest)) = remaining.split_first() {
        let descending = rest.first().is_some_and(|next| *next < first);
        let mut last = first;
        remaining = rest;
        while let Some((&next, tail)) = remaining.split_first() {
            if last.abs_diff(next) != 1 || (next < last) != descending {
                break;
            }
            last = next;
            remaining = tail;
        }
        parts.push(if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        });
    }
    parts.join(", ")
}

pub fn parse_page_ranges(input: &str, max_page: u32) -> Option<Vec<u32>> {
    let mut seen = std::collections::HashSet::new();
    let mut pages = Vec::new();
    for part in input.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((a, b)) = part.split_once('-') {
            let start = if a.trim().is_empty() {
                1
            } else {
                a.trim().parse::<u32>().ok()?
            };
            let end = if b.trim().is_empty() {
                max_page
            } else {
                b.trim().parse::<u32>().ok()?
            };
            if start == 0 || end == 0 {
                return None;
            }
            // Clamp before iterating, including for oversized descending endpoints.
            let range = start.min(end)..=start.max(end).min(max_page);
            if start > end {
                pages.extend(range.rev().filter(|p| seen.insert(*p)));
            } else {
                pages.extend(range.filter(|p| seen.insert(*p)));
            }
        } else {
            let page = part.parse::<u32>().ok()?;
            if (1..=max_page).contains(&page) && seen.insert(page) {
                pages.push(page);
            }
        }
    }
    Some(pages)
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
    fn split_preset_does_not_enable_the_page_editor_or_remember_page_numbers() {
        let edited = DocumentUiConfig {
            convert_to_extension: "pdf".into(),
            should_select_pages: true,
            selected_pages: Some(vec![2]),
            split_pages: true,
            ..Default::default()
        };
        let mut restored = DocumentUiConfig::default();
        restored.apply_preset_settings(&edited.to_preset_settings());
        assert!(!restored.should_select_pages && restored.selected_pages.is_none());
        for source in ["pdf", "pptx", "docx", "xlsx"] {
            assert!(restored.for_source(source).is_split_output(source, false));
        }
        restored.reset_page_edits(3);
        assert!(restored.split_pages);
        restored.apply_preset_settings(&DocumentUiConfig::default().to_preset_settings());
        assert!(!restored.split_pages);
    }

    #[test]
    fn split_follows_the_output_without_changing_it() {
        for source in ["pdf", "pptx", "docx", "xlsx"] {
            let mut cfg = DocumentUiConfig::default();
            cfg.set_split(true, source);
            assert_eq!(cfg.split_pages, source == "pdf");
            assert_eq!(cfg.convert_to_extension, "-");
            cfg.set_output("pdf", source);
            cfg.set_split(true, source);
            assert!(cfg.is_split_output(source, false));
            cfg.set_output("-", source);
            assert_eq!(cfg.split_pages, source == "pdf");
            for image in crate::core::contract::spec::DOCUMENT_IMAGE_OUTPUT_FORMATS {
                cfg.set_output(image, source);
                cfg.set_split(true, source);
                assert!(!cfg.split_pages);
                assert_eq!(cfg.resolved_extension(source), *image);
            }
        }
        let mut cfg = DocumentUiConfig::default();
        cfg.set_split(true, "pdf");
        let mut restored = DocumentUiConfig::default();
        restored.apply_preset_settings(&cfg.to_preset_settings());
        assert_eq!(restored.convert_to_extension, "-");
        assert!(restored.for_source("pdf").split_pages);
        assert!(!restored.for_source("pptx").split_pages);
    }

    #[test]
    fn modify_pages_requires_pdf_output_and_never_changes_format() {
        for source in ["xlsx", "docx", "pptx", "pdf"] {
            let mut cfg = DocumentUiConfig::default();
            cfg.set_modify_pages(true, source, 3);
            assert_eq!(cfg.should_select_pages, source == "pdf");
            assert_eq!(cfg.convert_to_extension, "-");
            for image in crate::core::contract::spec::DOCUMENT_IMAGE_OUTPUT_FORMATS {
                cfg.set_output("pdf", source);
                cfg.set_modify_pages(true, source, 3);
                assert!(cfg.should_select_pages && !cfg.split_pages);
                assert_eq!(cfg.ordered_selection(3), [1, 2, 3]);
                cfg.set_output(image, source);
                assert!(!cfg.should_select_pages);
                cfg.set_modify_pages(true, source, 3);
                assert!(!cfg.should_select_pages);
                assert_eq!(cfg.resolved_extension(source), *image);
            }
        }
    }

    #[test]
    fn office_edits_follow_the_rendered_output() {
        for source in ["docx", "PPTX", "xlsx"] {
            let mut cfg = DocumentUiConfig::default();
            cfg.set_output("pdf", source);
            let settings = json!({"modify":{"pages":[3,1],"rotate":{"3":90},"split":true}});
            cfg.restore_history_edits(&settings, 0);
            assert_eq!(cfg.display_order(4), [3,1,2,4]);
            assert!(cfg.is_split_output(source, false));
            assert!(!cfg.is_split_output(source, true));
            assert!(!cfg.supports_target_size(source));
            cfg.set_output("png", source);
            assert!(!cfg.should_select_pages);
            let history = cfg.history_contract(4, "standard", &Default::default());
            assert!(history["settings"]["modify"]["pages"].is_null());
            // Replaying an existing one-shot image contract still honors its edits.
            cfg.restore_history_edits(&json!({"modify":{"pages":[3,1],"rotate":{"3":90}}}), 0);
            assert!(cfg.is_image_output(source));
            assert!(!cfg.split_pages);
            assert_eq!(cfg.page_rotation(3), 90);
            let history = cfg.history_contract(4, "standard", &Default::default());
            assert_eq!(history["settings"]["modify"]["pages"], json!([3,1]));
            assert_eq!(history["settings"]["format"], "png");
            cfg.set_output("-", source);
            assert!(!cfg.supports_page_edits(source));
            assert!(!cfg.should_select_pages && cfg.page_rotations.is_none());
            assert!(cfg.selected_pages.is_none() && cfg.page_order.is_none());
            assert!(cfg.supports_target_size(source));
        }
    }

    #[test]
    fn pdf_history_preserves_one_shot_edits_without_leaking_into_presets() {
        use crate::core::contract::validate::{validate_and_normalize_contract, ValidationMode};
        let mut cfg = DocumentUiConfig {
            strip_metadata: false,
            should_select_pages: true,
            selected_pages: Some(vec![1, 3]),
            page_order: Some(vec![3, 2, 1]),
            split_pages: true,
            grayscale: true,
            ..Default::default()
        };
        cfg.metadata.title = Some("Trip".into());
        cfg.rotate_page(3, 90);
        let contract = cfg.history_contract(3, "standard", &Default::default());
        let result = validate_and_normalize_contract(&contract, ValidationMode::OneShot, false);
        assert!(result.ok, "{:?}", result.errors);
        let settings = &contract["settings"];
        assert_eq!(settings["modify"]["pages"], json!([3, 1]));
        let preset =
            crate::core::contract::translate::contract_to_preset("standard".into(), &contract);
        let mut restored = DocumentUiConfig::default();
        restored.apply_preset_settings(&preset.settings);
        assert!(!restored.should_select_pages);
        assert!(restored.metadata.title.is_none());
        restored.restore_history_edits(settings, 3);
        assert_eq!(restored.display_order(3), vec![3, 1, 2]);
        assert_eq!(restored.selected_pages, Some(vec![3, 1]));
        assert_eq!(restored.page_rotation(3), 90);
        assert_eq!(restored.metadata.title.as_deref(), Some("Trip"));
        assert!(restored.grayscale && restored.split_pages);
        assert!(!restored.is_split_output("pdf", true));
        assert_eq!(restored.to_preset_settings(), cfg.to_preset_settings());
    }

    #[test]
    fn parses_page_ranges_like_tauri() {
        assert_eq!(parse_page_ranges("1-3, 5", 5), Some(vec![1, 2, 3, 5]));
        assert_eq!(parse_page_ranges("", 5), Some(vec![]));
        assert_eq!(parse_page_ranges("2-", 4), Some(vec![2, 3, 4]));
        assert_eq!(parse_page_ranges("abc", 4), None);
        assert_eq!(format_page_ranges(&[1, 2, 3, 5]), "1-3, 5");
    }

    #[test]
    fn mixed_ranges_retain_direction_on_blur_drag_and_history_restore() {
        let mut cfg = DocumentUiConfig {
            should_select_pages: true,
            ..Default::default()
        };
        assert!(cfg.apply_page_ranges("36-1", 36));
        assert_eq!(cfg.display_order(36), (1..=36).rev().collect::<Vec<_>>());
        assert_eq!(format_page_ranges(&cfg.ordered_selection(36)), "36-1");
        let text = "36-26, 20, 10-1";
        assert!(cfg.apply_page_ranges(text, 36));
        let expected: Vec<_> = (26..=36).rev().chain([20]).chain((1..=10).rev()).collect();
        assert_eq!(cfg.ordered_selection(36), expected);
        assert_eq!(format_page_ranges(&expected), text);
        assert!(!cfg.apply_page_ranges(text, 36));
        assert!(!cfg.apply_page_ranges("3-x", 36));
        let history = cfg.history_contract(36, "standard", &Default::default());
        assert_eq!(history["settings"]["modify"]["pages"], json!(expected));
        let mut restored = DocumentUiConfig::default();
        restored.restore_history_edits(&history["settings"], 36);
        assert_eq!(restored.ordered_selection(36), expected);
        assert!(cfg.reorder_pages(36, 1, 36, false));
        let dragged = cfg.ordered_selection(36);
        assert_eq!(dragged[0], 1);
        assert!(!cfg.apply_page_ranges(&format_page_ranges(&dragged), 36));
        assert!(cfg.apply_page_ranges("1-36", 36));
        assert_eq!(cfg.page_order, None);
    }

    #[test]
    fn page_ranges_keep_first_occurrences_and_clamp_before_expanding() {
        assert_eq!(
            parse_page_ranges("7-5, 6-3, 1, 2", 7),
            Some(vec![7, 6, 5, 4, 3, 1, 2])
        );
        assert_eq!(
            parse_page_ranges("4294967295-2, -3, 4-", 5),
            Some(vec![5, 4, 3, 2, 1])
        );
        assert_eq!(parse_page_ranges("8-6", 5), Some(vec![]));
        assert_eq!(parse_page_ranges("2-0", 5), None);
        assert_eq!(format_page_ranges(&[3, 2, 1, 4, 5, 6]), "3-1, 4-6");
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

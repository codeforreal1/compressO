//! Main-window image settings model (single-image screen).
//!
//! GPUI equivalent of Tauri's `ImageConfig` (`src/types/app.ts` +
//! `imageConfigInitialState` in `-state.ts`): editable settings state
//! in preset-settings terms, translated at compression time into the
//! shared domain `ImageCompressionConfig` — mirroring Tauri's
//! `getMediaItemConfig` image branch (`-compression.ts`), including
//! `getImageOutputDimensions` / `getImageTargetSize` (single-media
//! form: no batch longer side yet).

use serde_json::{json, Value};

use crate::core::domain::{ImageCompressionConfig, ImageTargetSize, MediaTransform, SvgConfig};
use crate::core::image_dynamic_range::{
    DynamicRange, ImageDynamicRangeConfig, ImageDynamicRangeInfo, ImageDynamicRangeMode,
};
use crate::core::planning::supports_image_target_size;
use crate::core::probe::ProbedMedia;

use super::video_ui_config::{longer_side_dimensions, CropFractions, WatermarkUi};

/// Advanced SVG-conversion settings (`svgSettingInitialState`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgUiConfig {
    pub filter_speckle: u32,
    pub color_precision: u32,
    pub layer_difference: u32,
    pub corner_threshold: u32,
    pub length_threshold: f64,
    pub splice_threshold: u32,
    pub is_bw: bool,
}

impl Default for SvgUiConfig {
    fn default() -> Self {
        Self {
            filter_speckle: 4,
            color_precision: 6,
            layer_difference: 16,
            corner_threshold: 60,
            length_threshold: 4.0,
            splice_threshold: 45,
            is_bw: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageUiConfig {
    /// `"quality"` or `"targetSize"` (`shouldUseTargetSize`)
    pub mode: String,
    /// Requested lossless (`isLossless`); the effective value also
    /// depends on the HDR operation (see `effective_lossless`).
    pub lossless: bool,
    /// 1..=100
    pub quality: u16,
    /// Target size in KB (when `mode == "targetSize"`)
    pub target_size_kb: f64,
    /// `"same"` or an output extension (`convertToExtension`)
    pub extension: String,
    pub strip_file_dates: bool,
    pub strip_metadata: bool,
    /// SVG rasterization scale, 1..=8 (`svgScaleFactor`)
    pub svg_scale_factor: u32,
    pub enable_advanced_svg: bool,
    pub svg: SvgUiConfig,
    pub enable_dimensions: bool,
    pub dimensions: Option<(u32, u32)>,
    pub enable_watermark: bool,
    pub watermark: Option<WatermarkUi>,
    pub enable_transform: bool,
    pub rotate_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub straighten: f64,
    pub crop: Option<CropFractions>,
    pub crop_aspect: Option<String>,
    /// Requested dynamic-range operation (Tauri `dynamicRange`,
    /// default `{ mode: 'original', intensity: 2 }`).
    pub dynamic_range: ImageDynamicRangeConfig,
    pub preset_name: String,
}

impl Default for ImageUiConfig {
    fn default() -> Self {
        Self {
            mode: "quality".to_string(),
            lossless: false,
            quality: 50,
            target_size_kb: 500.0,
            extension: "same".to_string(),
            strip_file_dates: true,
            strip_metadata: true,
            svg_scale_factor: 1,
            enable_advanced_svg: false,
            svg: SvgUiConfig::default(),
            enable_dimensions: false,
            dimensions: None,
            enable_watermark: false,
            watermark: None,
            enable_transform: false,
            rotate_deg: 0,
            flip_h: false,
            flip_v: false,
            straighten: 0.0,
            crop: None,
            crop_aspect: None,
            dynamic_range: ImageDynamicRangeConfig {
                mode: ImageDynamicRangeMode::Original,
                intensity: 2.0,
            },
            preset_name: "Standard".to_string(),
        }
    }
}

impl ImageUiConfig {
    /// Output extension: `"same"` resolves to the source extension
    /// (Tauri `convertToExtension === '-' ? v.extension : …`).
    pub fn resolved_extension(&self, source_ext: &str) -> String {
        if self.extension == "same" {
            source_ext.to_ascii_lowercase()
        } else {
            self.extension.to_ascii_lowercase()
        }
    }

    pub fn is_target_size_mode(&self) -> bool {
        self.mode == "targetSize"
    }

    pub fn supports_target_size(&self, source_ext: &str) -> bool {
        !source_ext.eq_ignore_ascii_case("svg")
            && !source_ext.eq_ignore_ascii_case("gif")
            && !self.extension.eq_ignore_ascii_case("svg")
    }

    // -- Dynamic range (mirrors CompressionQuality/DynamicRange) --

    /// The operation the engine will apply (`imageOperation` in
    /// `-compression.ts`), via the shared core helper.
    pub fn dynamic_range_operation(
        &self,
        info: Option<&ImageDynamicRangeInfo>,
        output: &str,
    ) -> Option<ImageDynamicRangeConfig> {
        crate::core::queue_runner::image_dynamic_range_operation(
            Some(&self.dynamic_range),
            info,
            output,
        )
    }

    /// Whether the output counts as HDR (boosted or kept HDR) — used
    /// for the lossless forcing/gating in Tauri's CompressionQuality.
    pub fn has_hdr_output(
        &self,
        info: Option<&ImageDynamicRangeInfo>,
        output: &str,
    ) -> (bool, bool) {
        let op = self.dynamic_range_operation(info, output);
        (
            crate::core::queue_runner::is_hdr_png_output(output, op.as_ref(), info),
            crate::core::queue_runner::is_hdr_jpeg_output(output, op.as_ref(), info),
        )
    }

    /// Tauri `imageIsLossless`: `(requested && !hdrJpeg) || hdrPng`.
    pub fn effective_lossless(
        &self,
        info: Option<&ImageDynamicRangeInfo>,
        output: &str,
    ) -> bool {
        let (hdr_png, hdr_jpeg) = self.has_hdr_output(info, output);
        (self.lossless && !hdr_jpeg) || hdr_png
    }

    /// The mode the HDR row offers for this source (`boost` for SDR,
    /// `sdr` for HDR), or `None` when the range is unknown — the row
    /// is hidden entirely when no info is supported, and shows the
    /// mixed/unknown text in batch (single: unknown text only).
    pub fn hdr_mode(info: &ImageDynamicRangeInfo) -> Option<ImageDynamicRangeMode> {
        match info.dynamic_range {
            DynamicRange::Sdr => Some(ImageDynamicRangeMode::Boost),
            DynamicRange::Hdr => Some(ImageDynamicRangeMode::Sdr),
            DynamicRange::Unknown => None,
        }
    }

    /// Whether HDR Boost can produce an HDR output in `output`
    /// (Tauri `supportsHdrBoostOutput` via the shared operation:
    /// boost applies only for png/jxl, or HDR-capable jpeg).
    pub fn supports_boost(info: Option<&ImageDynamicRangeInfo>, output: &str) -> bool {
        let boost = ImageDynamicRangeConfig {
            mode: ImageDynamicRangeMode::Boost,
            intensity: 2.0,
        };
        crate::core::queue_runner::image_dynamic_range_operation(Some(&boost), info, output)
            .is_some()
    }

    // -- Transform helpers (mirror VideoUiConfig semantics) --

    pub fn rotated_dimensions(&self, source: (u32, u32)) -> (f64, f64) {
        if self.enable_transform && self.rotate_deg % 180 == 90 {
            (source.1 as f64, source.0 as f64)
        } else {
            (source.0 as f64, source.1 as f64)
        }
    }

    pub fn displayed_frame_dimensions(&self, source: (u32, u32)) -> (f64, f64) {
        let (w, h) = self.rotated_dimensions(source);
        if self.straighten.abs() >= 0.01 {
            let rad = self.straighten.to_radians();
            let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
            (w * cos + h * sin, w * sin + h * cos)
        } else {
            (w, h)
        }
    }

    pub fn crop_pixel_size(&self, source: (u32, u32), crop: CropFractions) -> (u32, u32) {
        let (dw, dh) = self.displayed_frame_dimensions(source);
        (
            ((crop.width * dw).round() as u32).max(1),
            ((crop.height * dh).round() as u32).max(1),
        )
    }

    pub fn inscribed_crop_fractions(&self, source: (u32, u32)) -> CropFractions {
        let (w, h) = self.rotated_dimensions(source);
        let (bw, bh) = self.displayed_frame_dimensions(source);
        let rad = self.straighten.abs().to_radians();
        let (sin, cos) = (rad.sin(), rad.cos());
        let shorter = w.min(h);
        let longer = w.max(h);
        let scale = shorter / (shorter * cos + longer * sin);
        let (cw, ch) = (w * scale, h * scale);
        CropFractions {
            left: (bw - cw) / 2.0 / bw.max(1.0),
            top: (bh - ch) / 2.0 / bh.max(1.0),
            width: cw / bw.max(1.0),
            height: ch / bh.max(1.0),
        }
    }

    /// Maximum valid crop area for the current `straighten` angle, fitted to
    /// `crop_aspect` if an aspect ratio (e.g. `4:5`, `1:1`) is active.
    pub fn fitted_crop_for_current_state(&self, source: (u32, u32)) -> CropFractions {
        let bounds = if self.straighten.abs() >= 0.01 {
            self.inscribed_crop_fractions(source)
        } else {
            CropFractions::full()
        };
        let Some(ref ratio_str) = self.crop_aspect else {
            return bounds;
        };
        let (dw, dh) = self.displayed_frame_dimensions(source);
        let avail_w = (bounds.width * dw).max(1.0);
        let avail_h = (bounds.height * dh).max(1.0);
        let pxr = crate::core::planning::get_aspect_ratio_crop(avail_w, avail_h, ratio_str);
        let left_px = bounds.left * dw + pxr.left;
        let top_px = bounds.top * dh + pxr.top;
        CropFractions {
            left: (left_px / dw.max(1.0)).clamp(0.0, 1.0),
            top: (top_px / dh.max(1.0)).clamp(0.0, 1.0),
            width: (pxr.width / dw.max(1.0)).clamp(0.05, 1.0),
            height: (pxr.height / dh.max(1.0)).clamp(0.05, 1.0),
        }
    }

    pub fn crop_pixels(
        &self,
        source: (u32, u32),
    ) -> Option<crate::core::domain::MediaTransformCrop> {
        let crop = self.crop?;
        if crop.is_full() && self.straighten.abs() < 0.01 {
            return None;
        }
        let (dw, dh) = self.displayed_frame_dimensions(source);
        let left = (crop.left * dw).round().clamp(0.0, dw.max(0.0));
        let top = (crop.top * dh).round().clamp(0.0, dh.max(0.0));
        let width = ((crop.width * dw).round()).clamp(1.0, (dw - left).max(1.0));
        let height = ((crop.height * dh).round()).clamp(1.0, (dh - top).max(1.0));
        Some(crate::core::domain::MediaTransformCrop {
            left,
            top,
            width,
            height,
        })
    }

    /// Un-resized base dimensions (cropped/rotated if Transform is active,
    /// otherwise original source) used as the aspect-ratio anchor for
    /// Resolution chips and typed W/H inputs so repeated edits never drift.
    pub fn base_dimensions(&self, source: Option<(u32, u32)>) -> Option<(u32, u32)> {
        match source {
            Some(src) => {
                if self.enable_transform {
                    if let Some(crop) = self.crop {
                        Some(self.crop_pixel_size(src, crop))
                    } else {
                        let (w, h) = self.rotated_dimensions(src);
                        Some((w.round() as u32, h.round() as u32))
                    }
                } else {
                    Some(src)
                }
            }
            None => None,
        }
    }

    /// Dimensions shown/edited in the Resolution inputs: explicit
    /// custom dimensions first, then the transformed size (crop or
    /// rotated), then the source size (Tauri Dimensions base).
    pub fn displayed_dimensions(&self, source: Option<(u32, u32)>) -> Option<(u32, u32)> {
        if self.enable_dimensions {
            if let Some(d) = self.dimensions {
                return Some(d);
            }
        }
        self.base_dimensions(source)
    }

    pub fn preview_filters(&self) -> Vec<String> {
        if !self.enable_transform {
            return Vec::new();
        }
        let mut filters = Vec::new();
        match self.rotate_deg % 360 {
            90 => filters.push("transpose=1".to_string()),
            180 => {
                filters.push("hflip".to_string());
                filters.push("vflip".to_string());
            }
            270 => filters.push("transpose=2".to_string()),
            _ => {}
        }
        if self.flip_h {
            filters.push("hflip".to_string());
        }
        if self.flip_v {
            filters.push("vflip".to_string());
        }
        if self.straighten.abs() >= 0.01 {
            let rad = format!("{:.6}", self.straighten.to_radians());
            filters.push(format!(
                "rotate={rad}:ow=rotw({rad}):oh=roth({rad}):fillcolor=black@0"
            ));
        }
        filters
    }

    pub fn clear_transform(&mut self) {
        self.rotate_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.straighten = 0.0;
        self.crop = None;
        self.crop_aspect = None;
    }

    /// Mirror the current crop into the custom dimensions only when
    /// Resolution is already enabled — cropping or clicking Expand must
    /// never turn the Resolution toggle on by itself (Tauri parity).
    /// Enabling Resolution with an active crop syncs first (see the
    /// toggle handler) so stale pre-crop dimensions never resurface.
    pub fn sync_dimensions_from_crop(&mut self, source: (u32, u32)) {
        if self.enable_dimensions {
            if let Some(crop) = self.crop {
                self.dimensions = Some(self.crop_pixel_size(source, crop));
            }
        }
    }

    pub fn longer_side(&self) -> Option<u32> {
        if self.enable_dimensions {
            self.dimensions.map(|(w, h)| w.max(h))
        } else {
            None
        }
    }

    pub fn is_original_dimensions(&self, source: Option<(u32, u32)>) -> bool {
        let Some(src) = source else { return true };
        let base = if self.enable_transform {
            match self.crop {
                Some(crop) => self.crop_pixel_size(src, crop),
                None => {
                    let (w, h) = self.rotated_dimensions(src);
                    (w.round() as u32, h.round() as u32)
                }
            }
        } else {
            src
        };
        self.displayed_dimensions(source) == Some(base)
    }

    pub fn set_longer_side(&mut self, longer: u32, base: (u32, u32)) {
        self.dimensions = Some(longer_side_dimensions(base, longer));
        self.enable_dimensions = true;
    }

    pub fn set_dimension(&mut self, width: bool, value: u32, base: (u32, u32)) {
        if value == 0 || base.0 == 0 || base.1 == 0 {
            return;
        }
        let aspect = base.0 as f64 / base.1 as f64;
        let dims = if width {
            (value, ((value as f64 / aspect).round() as u32).max(1))
        } else {
            (((value as f64 * aspect).round() as u32).max(1), value)
        };
        self.dimensions = Some(dims);
        self.enable_dimensions = true;
    }

    pub fn clear_dimensions(&mut self) {
        self.dimensions = None;
        self.enable_dimensions = false;
    }

    pub fn has_transform_preview(&self) -> bool {
        self.enable_transform
            && (self.rotate_deg % 360 != 0
                || self.flip_h
                || self.flip_v
                || self.straighten.abs() >= 0.01
                || self.crop.is_some_and(|c| !c.is_full()))
    }

    // -- Domain builder (Tauri `getMediaItemConfig` image branch) --

    fn source_dims(media: &ProbedMedia) -> Option<(u32, u32)> {
        match (media.width, media.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => None,
        }
    }

    /// Size after transforms (crop size, or rotated size), before
    /// custom dimensions (Tauri `getTransformedDimensions`).
    fn transformed_dims(&self, media: &ProbedMedia) -> Option<(f64, f64)> {
        let src = Self::source_dims(media)?;
        if self.enable_transform {
            if let Some(crop) = self.crop {
                let (w, h) = self.crop_pixel_size(src, crop);
                Some((w as f64, h as f64))
            } else {
                Some(self.rotated_dimensions(src))
            }
        } else {
            Some((src.0 as f64, src.1 as f64))
        }
    }

    /// Tauri `getImageOutputDimensions` (single: no batch longer side).
    fn output_dimensions(&self, media: &ProbedMedia, output: &str) -> Option<(f64, f64)> {
        if self.enable_dimensions {
            if let Some((w, h)) = self.dimensions {
                return Some((w as f64, h as f64));
            }
        }
        if Self::source_dims(media).is_none()
            || media.extension == "svg"
            || output == "svg"
        {
            return None;
        }
        // No batch resolution in single mode: the transformed size
        // (only needed by the engine when a transform applies).
        if self.enable_transform {
            self.transformed_dims(media)
        } else {
            None
        }
    }

    /// Tauri `getImageTargetSize`.
    fn target_size(&self, media: &ProbedMedia, output: &str) -> Option<ImageTargetSize> {
        if !self.is_target_size_mode()
            || !supports_image_target_size(Some(&media.extension), Some(output))
        {
            return None;
        }
        Some(ImageTargetSize {
            size_in_bytes: (self.target_size_kb * 1000.0).round() as u64,
            dimensions: self
                .output_dimensions(media, output)
                .or_else(|| self.transformed_dims(media)),
        })
    }

    /// Canonical history (engine order), as in the video builder.
    fn transform_history(&self, media: &ProbedMedia) -> Option<Vec<MediaTransform>> {
        if !self.enable_transform {
            return None;
        }
        let mut history = Vec::new();
        if self.rotate_deg % 360 != 0 {
            history.push(MediaTransform::Rotate {
                value: self.rotate_deg as i64,
            });
        }
        if self.flip_h || self.flip_v {
            history.push(MediaTransform::Flip {
                value: crate::core::domain::MediaTransformFlip {
                    horizontal: self.flip_h,
                    vertical: self.flip_v,
                },
            });
        }
        if self.straighten.abs() >= 0.01 {
            history.push(MediaTransform::Straighten {
                value: self.straighten,
            });
        }
        if let Some(src) = Self::source_dims(media) {
            if let Some(crop) = self.crop_pixels(src) {
                history.push(MediaTransform::Crop { value: crop });
            }
        }
        if history.is_empty() {
            None
        } else {
            Some(history)
        }
    }

    pub fn to_domain_config(
        &self,
        media: &ProbedMedia,
        dr_info: Option<&ImageDynamicRangeInfo>,
    ) -> ImageCompressionConfig {
        let output = self.resolved_extension(&media.extension);
        let operation = self.dynamic_range_operation(dr_info, &output);
        let lossless = self.effective_lossless(dr_info, &output);
        let svg_source_or_output = media.extension == "svg" || output == "svg";
        let watermark = if self.enable_watermark && output != "svg" {
            self.watermark
                .as_ref()
                .filter(|w| w.has_image())
                .map(|w| w.to_domain(false))
        } else {
            None
        };
        ImageCompressionConfig {
            hdr_jpeg_base_path: None,
            dynamic_range: operation,
            image_id: media.id.clone(),
            image_path: media.path.to_string_lossy().to_string(),
            convert_to_extension: output.clone(),
            svg_scale_factor: Some(self.svg_scale_factor as f32),
            is_lossless: Some(lossless),
            quality: if lossless {
                100
            } else {
                self.quality.clamp(1, 100) as u8
            },
            strip_metadata: Some(self.strip_metadata),
            svg_config: if self.enable_advanced_svg {
                Some(SvgConfig {
                    filter_speckle: Some(self.svg.filter_speckle as usize),
                    color_precision: Some(self.svg.color_precision as i32),
                    layer_difference: Some(self.svg.layer_difference as i32),
                    corner_threshold: Some(self.svg.corner_threshold as i32),
                    length_threshold: Some(self.svg.length_threshold),
                    splice_threshold: Some(self.svg.splice_threshold as i32),
                    is_bw: Some(self.svg.is_bw),
                })
            } else {
                None
            },
            dimensions: self.output_dimensions(media, &output),
            transform_history: if svg_source_or_output {
                None
            } else {
                self.transform_history(media)
            },
            watermark,
            target_size: self.target_size(media, &output),
        }
    }

    // -- Presets --

    /// Mirror of Tauri `applyImagePresetToConfig` (single-media form).
    pub fn apply_preset_settings(
        &mut self,
        settings: &Value,
        source_dims: Option<(u32, u32)>,
        source_ext: &str,
    ) {
        let get_bool = |k: &str| settings.get(k).and_then(|v| v.as_bool());
        self.mode = if get_bool("shouldUseTargetSize") == Some(true) {
            "targetSize".to_string()
        } else {
            "quality".to_string()
        };
        if let Some(q) = settings.get("quality").and_then(|v| v.as_f64()) {
            self.quality = q.round().clamp(1.0, 100.0) as u16;
        }
        if let Some(kb) = settings.get("targetSizeInKB").and_then(|v| v.as_f64()) {
            if kb > 0.0 {
                self.target_size_kb = kb;
            }
        }
        self.lossless = get_bool("isLossless").unwrap_or(false);
        self.strip_file_dates = get_bool("stripFileDates").unwrap_or(true);
        if let Some(strip) = get_bool("shouldStripMetadata") {
            self.strip_metadata = strip;
        }
        if let Some(f) = settings.get("svgScaleFactor").and_then(|v| v.as_f64()) {
            self.svg_scale_factor = (f.round() as i64).clamp(1, 8) as u32;
        }
        self.enable_advanced_svg =
            get_bool("shouldEnableAdvancedSvgSetting").unwrap_or(false);
        if let Some(svg) = settings.get("svgConfig") {
            let num = |k: &str| svg.get(k).and_then(|v| v.as_f64());
            if let Some(v) = num("filterSpeckle") {
                self.svg.filter_speckle = v.round().max(0.0) as u32;
            }
            if let Some(v) = num("colorPrecision") {
                self.svg.color_precision = (v.round() as i64).clamp(1, 8) as u32;
            }
            if let Some(v) = num("layerDifference") {
                self.svg.layer_difference = v.round().max(0.0) as u32;
            }
            if let Some(v) = num("cornerThreshold") {
                self.svg.corner_threshold = v.round().max(0.0) as u32;
            }
            if let Some(v) = num("lengthThreshold") {
                self.svg.length_threshold = v.clamp(0.0, 10.0);
            }
            if let Some(v) = num("spliceThreshold") {
                self.svg.splice_threshold = v.round().max(0.0) as u32;
            }
            if let Some(b) = svg.get("isBw").and_then(|v| v.as_bool()) {
                self.svg.is_bw = b;
            }
        }
        if let Some(mode) = settings
            .get("dynamicRange")
            .and_then(|d| d.get("mode"))
            .and_then(|v| v.as_str())
        {
            let intensity = settings
                .get("dynamicRange")
                .and_then(|d| d.get("intensity"))
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(2.0);
            self.dynamic_range = ImageDynamicRangeConfig {
                mode: match mode {
                    "boost" => ImageDynamicRangeMode::Boost,
                    "sdr" => ImageDynamicRangeMode::Sdr,
                    _ => ImageDynamicRangeMode::Original,
                },
                intensity,
            };
        }

        // Output format, with Tauri's GIF / input-only skips.
        let settings_ext = settings
            .get("convertToExtension")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        if source_ext == "gif" {
            self.extension = "same".to_string();
        } else if ["bmp", "tiff", "tif"].contains(&source_ext) && settings_ext == "-" {
            self.extension = "png".to_string();
        } else {
            self.extension = if settings_ext == "-" {
                "same".to_string()
            } else {
                settings_ext.to_string()
            };
        }
        let output = self.resolved_extension(source_ext);
        let svg_involved = source_ext == "svg" || output == "svg";

        // Transform (portable), applied before the resolution, as in
        // Tauri. SVGs cannot be transformed.
        self.enable_transform = false;
        self.clear_transform();
        let portable = match settings.get("transform") {
            Some(t) if !t.is_null() && !svg_involved => Some(t.clone()),
            _ => None,
        };
        if let Some(t) = &portable {
            self.enable_transform = true;
            let rotate = t.get("rotate").and_then(|v| v.as_i64()).unwrap_or(0);
            let flip_h = t
                .get("flip")
                .and_then(|f| f.get("horizontal"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let flip_v = t
                .get("flip")
                .and_then(|f| f.get("vertical"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            self.crop_aspect = t
                .get("aspectRatio")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let portable = crate::core::planning::PortableTransform {
                rotate,
                flip: crate::core::planning::PortableFlip {
                    horizontal: flip_h,
                    vertical: flip_v,
                },
                aspect_ratio: self.crop_aspect.clone(),
            };
            let resolved = source_dims.and_then(|(w, h)| {
                crate::core::planning::get_transforms_for_media(&portable, w as f64, h as f64)
            });
            match resolved {
                Some(resolved) => {
                    self.rotate_deg = resolved.transforms.rotate.rem_euclid(360) as u16;
                    self.flip_h = resolved.transforms.flip.horizontal;
                    self.flip_v = resolved.transforms.flip.vertical;
                    let (rw, rh) = if resolved.transforms.rotate.rem_euclid(180) == 90 {
                        match source_dims {
                            Some((w, h)) => (h as f64, w as f64),
                            None => (0.0, 0.0),
                        }
                    } else {
                        match source_dims {
                            Some((w, h)) => (w as f64, h as f64),
                            None => (0.0, 0.0),
                        }
                    };
                    let c = &resolved.transforms.crop;
                    self.crop = if rw > 0.0
                        && rh > 0.0
                        && ((c.width - rw).abs() > 0.5 || (c.height - rh).abs() > 0.5)
                    {
                        Some(CropFractions {
                            left: c.left / rw,
                            top: c.top / rh,
                            width: c.width / rw,
                            height: c.height / rh,
                        })
                    } else {
                        None
                    };
                }
                None => {
                    self.rotate_deg = rotate.rem_euclid(360) as u16;
                    if rotate.rem_euclid(180) == 90 {
                        self.flip_h = flip_v;
                        self.flip_v = flip_h;
                    } else {
                        self.flip_h = flip_h;
                        self.flip_v = flip_v;
                    }
                    self.crop = None;
                }
            }
        }

        // Resolution as custom dimensions (SVGs keep their size).
        match settings.get("resolution").and_then(|v| v.as_f64()) {
            Some(res) if res > 0.0 && !svg_involved => {
                let base = source_dims.map(|src| {
                    if self.enable_transform {
                        if let Some(crop) = self.crop {
                            self.crop_pixel_size(src, crop)
                        } else {
                            let (w, h) = self.rotated_dimensions(src);
                            (w.round() as u32, h.round() as u32)
                        }
                    } else {
                        src
                    }
                });
                match base {
                    Some(base) => {
                        self.enable_dimensions = true;
                        self.dimensions =
                            Some(longer_side_dimensions(base, res.round() as u32));
                    }
                    None => {
                        self.enable_dimensions = false;
                        self.dimensions = None;
                    }
                }
            }
            _ => {
                self.enable_dimensions = false;
                self.dimensions = None;
            }
        }
    }

    /// Inverse of `apply_preset_settings` (`imagePresetFields` +
    /// `resolution` + `transform`, as in Tauri's pick/save).
    pub fn to_preset_settings(&self) -> Value {
        let mut map = serde_json::Map::new();
        let mut insert = |k: &str, v: Value| {
            map.insert(k.to_string(), v);
        };
        insert(
            "dynamicRange",
            json!({
                "mode": match self.dynamic_range.mode {
                    ImageDynamicRangeMode::Boost => "boost",
                    ImageDynamicRangeMode::Sdr => "sdr",
                    ImageDynamicRangeMode::Original => "original",
                },
                "intensity": self.dynamic_range.intensity,
            }),
        );
        insert(
            "convertToExtension",
            Value::String(if self.extension == "same" {
                "-".to_string()
            } else {
                self.extension.clone()
            }),
        );
        insert("isLossless", Value::Bool(self.lossless));
        insert("quality", json!(self.quality));
        insert(
            "shouldUseTargetSize",
            Value::Bool(self.is_target_size_mode()),
        );
        insert("targetSizeInKB", json!(self.target_size_kb));
        insert("stripFileDates", Value::Bool(self.strip_file_dates));
        insert("shouldStripMetadata", Value::Bool(self.strip_metadata));
        insert("svgScaleFactor", json!(self.svg_scale_factor));
        insert(
            "shouldEnableAdvancedSvgSetting",
            Value::Bool(self.enable_advanced_svg),
        );
        insert(
            "svgConfig",
            json!({
                "filterSpeckle": self.svg.filter_speckle,
                "colorPrecision": self.svg.color_precision,
                "layerDifference": self.svg.layer_difference,
                "cornerThreshold": self.svg.corner_threshold,
                "lengthThreshold": self.svg.length_threshold,
                "spliceThreshold": self.svg.splice_threshold,
                "isBw": self.svg.is_bw,
            }),
        );
        insert(
            "resolution",
            match self.longer_side() {
                Some(px) => json!(px),
                None => Value::Null,
            },
        );
        insert(
            "transform",
            if self.enable_transform {
                let (fh, fv) = if self.rotate_deg % 180 == 90 {
                    (self.flip_v, self.flip_h)
                } else {
                    (self.flip_h, self.flip_v)
                };
                json!({
                    "rotate": self.rotate_deg,
                    "flip": { "horizontal": fh, "vertical": fv },
                    "aspectRatio": self.crop_aspect,
                })
            } else {
                Value::Null
            },
        );
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::probe::MediaKind;
    use std::path::PathBuf;

    fn media(ext: &str, w: u32, h: u32) -> ProbedMedia {
        ProbedMedia {
            metadata: Default::default(),
            source_stamp: None,
            id: "media-test".to_string(),
            path: PathBuf::from(format!("/tmp/test.{ext}")),
            file_name: format!("test.{ext}"),
            extension: ext.to_string(),
            mime_type: String::new(),
            relative_dir: None,
            kind: MediaKind::Image,
            size_bytes: 3_400_000,
            width: Some(w),
            height: Some(h),
            duration_secs: None,
            fps: None,
            video_codec: None,
            preview_matrix: None,
            audio_codec: None,
            bitrate_bps: None,
            thumbnail_path: None,
            dynamic_range_info: None,
            audio_tracks: Vec::new(),
            document_info: None,
            sequence: None,
        }
    }

    #[test]
    fn default_builder_mirrors_tauri_main() {
        let cfg = ImageUiConfig::default();
        let m = media("jpg", 4032, 3024);
        let domain = cfg.to_domain_config(&m, None);
        assert_eq!(domain.convert_to_extension, "jpg");
        assert_eq!(domain.quality, 50);
        assert_eq!(domain.is_lossless, Some(false));
        assert_eq!(domain.strip_metadata, Some(true));
        assert!(domain.dimensions.is_none());
        assert!(domain.transform_history.is_none());
        assert!(domain.target_size.is_none());
        assert!(domain.svg_config.is_none());
    }

    #[test]
    fn lossless_forces_quality_100() {
        let mut cfg = ImageUiConfig::default();
        cfg.lossless = true;
        cfg.quality = 20;
        let domain = cfg.to_domain_config(&media("png", 100, 100), None);
        assert_eq!(domain.quality, 100);
        assert_eq!(domain.is_lossless, Some(true));
    }

    #[test]
    fn target_size_gated_for_gif_and_svg() {
        let mut cfg = ImageUiConfig::default();
        cfg.mode = "targetSize".to_string();
        cfg.target_size_kb = 250.0;
        let jpg = cfg.to_domain_config(&media("jpg", 800, 600), None);
        let ts = jpg.target_size.expect("jpg supports target size");
        assert_eq!(ts.size_in_bytes, 250_000);
        assert_eq!(ts.dimensions, Some((800.0, 600.0)));
        let gif = cfg.to_domain_config(&media("gif", 800, 600), None);
        assert!(gif.target_size.is_none());
        let svg = cfg.to_domain_config(&media("svg", 800, 600), None);
        assert!(svg.target_size.is_none());
    }

    #[test]
    fn preset_round_trip() {
        let mut cfg = ImageUiConfig::default();
        cfg.quality = 80;
        cfg.lossless = true;
        cfg.extension = "webp".to_string();
        cfg.strip_metadata = false;
        cfg.enable_dimensions = true;
        cfg.dimensions = Some((1920, 1440));
        cfg.enable_transform = true;
        cfg.rotate_deg = 90;
        cfg.flip_h = true;
        cfg.crop = Some(CropFractions {
            left: 0.1,
            top: 0.1,
            width: 0.8,
            height: 0.8,
        });
        let settings = cfg.to_preset_settings();
        let mut back = ImageUiConfig::default();
        back.apply_preset_settings(&settings, Some((4032, 3024)), "jpg");
        assert_eq!(back.quality, 80);
        assert!(back.lossless);
        assert_eq!(back.extension, "webp");
        assert!(!back.strip_metadata);
        // Resolution (1920) applies to the transformed (rotated+cropped)
        // size 2420x3226, keeping its aspect.
        assert_eq!(back.dimensions, Some((1440, 1920)));
        assert!(back.enable_transform);
        assert_eq!(back.rotate_deg, 90);
        assert!(back.flip_h);
        // Portable preset transforms carry rotate/flip/aspect only,
        // not the free crop rect (Tauri applyPortableTransform).
        assert!(back.crop.is_none());
    }

    #[test]
    fn watermark_builder_gating() {
        let mut cfg = ImageUiConfig::default();
        let mut wm = WatermarkUi::default();
        wm.image_path = Some("/tmp/logo.png".to_string());
        wm.width = 0.3;
        cfg.watermark = Some(wm);
        let m = media("jpg", 800, 600);
        // Disabled toggle -> no watermark.
        assert!(cfg.to_domain_config(&m, None).watermark.is_none());
        cfg.enable_watermark = true;
        let domain = cfg.to_domain_config(&m, None);
        let parsed = domain.watermark.expect("watermark present");
        assert_eq!(parsed.image_path, "/tmp/logo.png");
        assert_eq!(parsed.width, 0.3);
        assert!(!parsed.is_dynamic);
        // SVG output drops the watermark (Tauri builder).
        cfg.extension = "svg".to_string();
        assert!(cfg.to_domain_config(&m, None).watermark.is_none());
    }

    #[test]
    fn preset_gif_keeps_format() {
        let mut cfg = ImageUiConfig::default();
        cfg.extension = "webp".to_string();
        let settings = cfg.to_preset_settings();
        let mut back = ImageUiConfig::default();
        back.apply_preset_settings(&settings, Some((100, 100)), "gif");
        assert_eq!(back.extension, "same");
    }
}

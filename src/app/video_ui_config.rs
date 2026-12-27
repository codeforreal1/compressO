//! Main-window video settings model (Phase 2 config unification).
//!
//! This is the GPUI equivalent of Tauri's frontend `VideoConfig`
//! (`src/types/app.ts`): the editable settings state, expressed in
//! preset-settings terms (`shouldDisableCompression`, custom
//! dimensions, `dynamicRange`, ...). At compression time it is
//! translated into the shared domain `VideoCompressionConfig`
//! (`core::domain`, byte-identical to the Tauri core and the JSON
//! contract) — see `to_domain_config`.
//!
//! It replaces the earlier simplified subset config, which could not
//! represent custom dimensions, HDR/dynamic-range, or a lossless
//! mode that survives preset save/apply.

use serde_json::{json, Value};

use crate::core::contract::spec::{
    audio_codec_to_internal, internal_to_audio_codec, internal_to_video_codec,
    video_codec_to_internal,
};
use crate::core::image_dynamic_range::{ImageDynamicRangeConfig, ImageDynamicRangeMode};
use crate::core::video_compress::VideoCompressConfig;

/// Crop rectangle as fractions (0..=1) of the displayed
/// (post-rotation/flip/straighten) frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropFractions {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl CropFractions {
    pub fn full() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width: 1.0,
            height: 1.0,
        }
    }

    pub fn is_full(&self) -> bool {
        self.left.abs() < 0.001
            && self.top.abs() < 0.001
            && (self.width - 1.0).abs() < 0.001
            && (self.height - 1.0).abs() < 0.001
    }
}

#[derive(Debug, Clone)]
pub struct ExternalAudioTrackUi {
    pub path: String,
    pub file_name: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ExternalSubtitleUi {
    pub path: String,
    pub language: String,
    pub title: Option<String>,
    pub file_name: Option<String>,
}

/// Watermark overlay settings (Tauri `VideoWatermarkConfig`):
/// shared by the video and image configs. Position/size are
/// fractions of the output frame.
#[derive(Debug, Clone)]
pub struct WatermarkUi {
    pub image_path: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub opacity: f64,
    pub saturation: f64,
    pub is_dynamic: bool,
    pub dynamic_mode: String,
    pub dynamic_interval: f64,
    pub dynamic_speed: f64,
    pub dynamic_seed: f64,
    pub dynamic_start_from_center: bool,
    pub time_ranges: Option<Vec<crate::core::domain::VideoTrimSegment>>,
    pub dynamic_bounds: Option<crate::core::domain::WatermarkBounds>,
}

impl Default for WatermarkUi {
    fn default() -> Self {
        Self {
            image_path: None,
            x: 0.05,
            y: 0.05,
            width: 0.2,
            opacity: 100.0,
            saturation: 100.0,
            is_dynamic: false,
            dynamic_mode: "randomJump".to_string(),
            dynamic_interval: 3.0,
            dynamic_speed: 1.0,
            dynamic_seed: 1.0,
            dynamic_start_from_center: true,
            time_ranges: None,
            dynamic_bounds: None,
        }
    }
}

impl WatermarkUi {
    pub fn has_image(&self) -> bool {
        self.image_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
    }

    /// Domain conversion mirroring Tauri's `-compression.ts` builder:
    /// dynamic fields only for video. Time ranges are included whenever
    /// set — in GPUI they are edited on the timeline overlay track during
    /// watermark edit, independently of trim being enabled.
    pub fn to_domain(
        &self,
        allow_dynamic: bool,
    ) -> crate::core::domain::VideoWatermarkConfig {
        crate::core::domain::VideoWatermarkConfig {
            image_path: self.image_path.clone().unwrap_or_default(),
            x: self.x,
            y: self.y,
            width: self.width,
            opacity: self.opacity,
            saturation: self.saturation,
            is_dynamic: allow_dynamic && self.is_dynamic,
            dynamic_mode: if allow_dynamic {
                Some(if self.dynamic_mode.is_empty() {
                    "randomJump".to_string()
                } else {
                    self.dynamic_mode.clone()
                })
            } else {
                None
            },
            dynamic_interval: if allow_dynamic {
                Some(self.dynamic_interval)
            } else {
                None
            },
            dynamic_speed: if allow_dynamic {
                Some(self.dynamic_speed)
            } else {
                None
            },
            dynamic_seed: if allow_dynamic {
                Some(self.dynamic_seed)
            } else {
                None
            },
            dynamic_start_from_center: if allow_dynamic {
                self.dynamic_start_from_center
            } else {
                true
            },
            time_ranges: self.time_ranges.as_ref().and_then(|ranges| {
                let filtered: Vec<_> = ranges
                    .iter()
                    .filter(|r| r.end > r.start)
                    .cloned()
                    .collect();
                if filtered.is_empty() {
                    None
                } else {
                    Some(filtered)
                }
            }),
            dynamic_bounds: if allow_dynamic && self.is_dynamic {
                self.dynamic_bounds.clone()
            } else {
                None
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct VideoUiConfig {
    /// `"quality"` or `"targetSize"`
    pub mode: String,
    /// Lossless compression (`shouldDisableCompression` in preset/
    /// contract terms): constant-quality encoding is skipped entirely.
    pub lossless: bool,
    /// 0..=100 (higher = better quality, larger file)
    pub quality: u16,
    /// Target output size in MB (when `mode == "targetSize"`)
    pub target_size_mb: f64,
    pub enable_codec: bool,
    /// Public codec name: `"h264"`, `"h265"`, `"vp9"`, `"av1"`
    pub codec: String,
    pub enable_dimensions: bool,
    /// Custom output dimensions (width, height); `None` = original size.
    pub dimensions: Option<(u32, u32)>,
    pub enable_transform: bool,
    /// Quarter turns clockwise: 0, 90, 180, 270 (editor axes)
    pub rotate_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    /// Slight tilt in degrees (-45..45), applied after flips
    pub straighten: f64,
    /// Crop in the displayed (post-transform) frame, as fractions
    pub crop: Option<CropFractions>,
    /// Locked crop shape (`"16:9"` etc.), `None` = free crop
    pub crop_aspect: Option<String>,
    pub enable_trim: bool,
    pub trim_start_secs: f64,
    pub trim_end_secs: f64,
    /// Multi-segment trim list synced live from `TimelineModel::trim_segments`.
    pub trim_segments: Vec<crate::core::domain::VideoTrimSegment>,
    pub enable_speed: bool,
    pub speed: f64,
    pub enable_fps: bool,
    pub fps: u32,
    /// `"same"`, `"mp4"`, `"mov"`, `"mkv"`, `"webm"`, `"mp3"`, `"m4a"`
    pub extension: String,
    // Audio tab
    pub volume_pct: f64,
    pub denoise_voice: bool,
    pub enable_audio_codec: bool,
    pub audio_codec: String,
    pub enable_audio_channels: bool,
    pub audio_channels: u8,
    pub audio_swap_channels: bool,
    pub audio_mono_left: bool,
    pub audio_mono_right: bool,
    pub enable_audio_bitrate: bool,
    pub audio_bitrate_kbps: u32,
    pub enable_audio_tracks: bool,
    /// Selected audio stream positions (0-based among audio streams)
    pub selected_audio_tracks: Vec<usize>,
    /// External audio files attached to the video (merged at encode)
    pub external_audio_tracks: Vec<ExternalAudioTrackUi>,
    // Others tab
    pub enable_subtitles: bool,
    pub preserve_existing_subtitles: bool,
    pub external_subtitles: Vec<ExternalSubtitleUi>,
    pub enable_custom_thumbnail: bool,
    pub custom_thumbnail_path: Option<String>,
    pub enable_clips: bool,
    pub clips_mode: String,
    pub clip_count: u32,
    pub clip_length_secs: f64,
    pub strip_file_dates: bool,
    pub keep_metadata: bool,
    pub custom_metadata: crate::core::domain::MediaMetadataConfig,
    pub enable_watermark: bool,
    pub watermark: Option<WatermarkUi>,
    pub dynamic_range: Option<ImageDynamicRangeConfig>,
    pub preset_name: String,
}

impl Default for VideoUiConfig {
    fn default() -> Self {
        Self {
            mode: "quality".to_string(),
            lossless: false,
            quality: 50,
            target_size_mb: 10.0,
            enable_codec: false,
            codec: "default".to_string(),
            enable_dimensions: false,
            dimensions: None,
            enable_transform: false,
            rotate_deg: 0,
            flip_h: false,
            flip_v: false,
            straighten: 0.0,
            crop: None,
            crop_aspect: None,
            enable_trim: false,
            trim_start_secs: 0.0,
            trim_end_secs: 0.0,
            trim_segments: Vec::new(),
            enable_speed: false,
            speed: 1.0,
            enable_fps: false,
            fps: 30,
            extension: "same".to_string(),
            volume_pct: 100.0,
            denoise_voice: false,
            enable_audio_codec: false,
            audio_codec: "default".to_string(),
            enable_audio_channels: false,
            audio_channels: 2,
            audio_swap_channels: false,
            audio_mono_left: true,
            audio_mono_right: true,
            enable_audio_bitrate: false,
            audio_bitrate_kbps: 128,
            enable_audio_tracks: false,
            selected_audio_tracks: Vec::new(),
            external_audio_tracks: Vec::new(),
            enable_subtitles: false,
            preserve_existing_subtitles: false,
            external_subtitles: Vec::new(),
            enable_custom_thumbnail: false,
            custom_thumbnail_path: None,
            enable_clips: false,
            clips_mode: "count".to_string(),
            clip_count: 2,
            clip_length_secs: 60.0,
            strip_file_dates: true,
            keep_metadata: false,
            custom_metadata: crate::core::domain::MediaMetadataConfig::default(),
            enable_watermark: false,
            watermark: None,
            dynamic_range: None,
            preset_name: "Standard".to_string(),
        }
    }
}

/// `(width, height)` with the longer side set to `longer`, keeping the
/// aspect ratio of `base` (the batch-resolution convention).
pub fn longer_side_dimensions(base: (u32, u32), longer: u32) -> (u32, u32) {
    let (w, h) = (base.0.max(1) as f64, base.1.max(1) as f64);
    if h > w {
        // Portrait: the height is the longer side
        ((longer as f64 * w / h).round().max(1.0) as u32, longer)
    } else {
        (longer, (longer as f64 * h / w).round().max(1.0) as u32)
    }
}

impl VideoUiConfig {
    pub fn resolved_extension(&self, input_ext: &str) -> String {
        if self.extension == "same" || self.extension.is_empty() {
            match input_ext.to_ascii_lowercase().as_str() {
                "m4v" => "mp4".to_string(),
                "mts" | "m2ts" => "ts".to_string(),
                other if !other.is_empty() => other.to_string(),
                _ => "mp4".to_string(),
            }
        } else {
            self.extension.to_ascii_lowercase()
        }
    }

    pub fn is_audio_output(&self) -> bool {
        matches!(self.extension.as_str(), "mp3" | "m4a" | "wav" | "flac" | "ogg" | "opus")
    }

    /// Source dimensions after the quarter rotation (no flip/crop).
    pub fn rotated_dimensions(&self, source: (u32, u32)) -> (f64, f64) {
        if self.enable_transform && self.rotate_deg % 180 == 90 {
            (source.1 as f64, source.0 as f64)
        } else {
            (source.0 as f64, source.1 as f64)
        }
    }

    /// Dimensions of the frame the editor displays (and the engine
    /// crops in): the rotated size, expanded to hold the whole
    /// tilted picture when straightening.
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

    /// Crop size in output pixels (fractions of the displayed frame).
    pub fn crop_pixel_size(&self, source: (u32, u32), crop: CropFractions) -> (u32, u32) {
        let (dw, dh) = self.displayed_frame_dimensions(source);
        (
            ((crop.width * dw).round() as u32).max(1),
            ((crop.height * dh).round() as u32).max(1),
        )
    }

    /// Largest centered rect of the rotated frame fully covered after
    /// tilting (the editor's crop when straightening starts), as
    /// fractions of the displayed (expanded) frame.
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

    /// This config's crop as engine pixels (in the displayed frame),
    /// clamped inside it; `None` for a full-frame crop without tilt.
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

    pub fn has_transform(&self) -> bool {
        self.rotate_deg % 360 != 0
            || self.flip_h
            || self.flip_v
            || self.straighten.abs() >= 0.01
            || self.crop.map(|c| !c.is_full()).unwrap_or(false)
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

    /// The dimensions the UI shows/edits: explicit custom dimensions
    /// first, then the crop size, then the rotated source size.
    pub fn displayed_dimensions(&self, source: Option<(u32, u32)>) -> Option<(u32, u32)> {
        if self.enable_dimensions {
            if let Some(d) = self.dimensions {
                return Some(d);
            }
        }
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

    /// FFmpeg filter list rendering the editor preview still —
    /// mirrors the engine's canonical order (rotate, flip,
    /// straighten; no crop, the crop stays an overlay).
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

    /// Reset every transform value (switching Transform off).
    pub fn clear_transform(&mut self) {
        self.rotate_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.straighten = 0.0;
        self.crop = None;
        self.crop_aspect = None;
    }

    /// Mirror the current crop into the custom dimensions (Tauri
    /// Dimensions follows the crop), so the inputs show the crop size.
    /// Only runs when Resolution is enabled; enabling Resolution with an
    /// active crop syncs first (see the toggle handler) so stale
    /// pre-crop dimensions never resurface.
    pub fn sync_dimensions_from_crop(&mut self, source: (u32, u32)) {
        if self.enable_dimensions {
            if let Some(crop) = self.crop {
                self.dimensions = Some(self.crop_pixel_size(source, crop));
            }
        }
    }

    /// Longer side of the custom dimensions (the preset/contract
    /// `resolution` representation), when custom dimensions are on.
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

    /// Set custom dimensions by longer side (the 480p/720p/... chips),
    /// keeping the aspect ratio of `base`.
    pub fn set_longer_side(&mut self, longer: u32, base: (u32, u32)) {
        self.dimensions = Some(longer_side_dimensions(base, longer));
        self.enable_dimensions = true;
    }

    /// Set one side, deriving the other from the aspect ratio of
    /// `base` (Tauri `Dimensions.handleChange`).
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

    /// Clear custom dimensions (revert to the original size).
    pub fn clear_dimensions(&mut self) {
        self.dimensions = None;
        self.enable_dimensions = false;
    }

    /// Apply internal preset settings (the `presets.json` shape, as
    /// produced by `to_preset_settings` / the contract translator)
    /// onto this config. `source_dims` is the media's size, used to
    /// turn a preset's longer-side `resolution` into dimensions.
    pub fn apply_preset_settings(&mut self, settings: &Value, source_dims: Option<(u32, u32)>) {
        let get_bool = |k: &str| settings.get(k).and_then(|v| v.as_bool());
        self.mode = if get_bool("shouldUseTargetSize") == Some(true) {
            "targetSize".to_string()
        } else {
            "quality".to_string()
        };
        if let Some(q) = settings.get("quality").and_then(|v| v.as_f64()) {
            self.quality = q.round().clamp(0.0, 100.0) as u16;
        }
        if let Some(mb) = settings.get("targetSizeInMB").and_then(|v| v.as_f64()) {
            self.target_size_mb = mb;
        }
        self.lossless = get_bool("shouldDisableCompression").unwrap_or(false);
        if let Some(ext) = settings.get("convertToExtension").and_then(|v| v.as_str()) {
            self.extension = if ext == "-" {
                "same".to_string()
            } else {
                ext.to_string()
            };
        }
        if let Some(ext) = settings.get("extension").and_then(|v| v.as_str()) {
            self.extension = ext.to_string();
        }
        self.strip_file_dates = get_bool("stripFileDates").unwrap_or(true);
        if let Some(strip) = get_bool("shouldStripMetadata") {
            self.keep_metadata = !strip;
        }
        if let Some(keep) = settings.get("keepMetadata").and_then(|v| v.as_bool()) {
            self.keep_metadata = keep;
        }
        self.enable_codec = get_bool("shouldEnableCustomVideoCodec").unwrap_or(false);
        if !self.enable_codec {
            self.codec = "default".to_string();
        }
        if let Some(internal) = settings.get("customVideoCodec").and_then(|v| v.as_str()) {
            if internal == "-" {
                self.codec = "default".to_string();
            } else if let Some(c) = internal_to_video_codec(internal) {
                // UI convention is "h265"; contract name is "hevc".
                self.codec = if c == "hevc" {
                    "h265".to_string()
                } else {
                    c.to_string()
                };
            }
        }
        // Custom dimensions: an explicit [w, h] pair wins; otherwise a
        // preset's longer-side `resolution` against the source aspect.
        let custom_dims = settings
            .get("customDimensions")
            .and_then(|v| v.as_array())
            .and_then(|a| {
                if a.len() == 2 {
                    Some((
                        a[0].as_u64()? as u32,
                        a[1].as_u64()? as u32,
                    ))
                } else {
                    None
                }
            })
            .filter(|(w, h)| *w > 0 && *h > 0);
        if let Some(dims) = custom_dims {
            self.enable_dimensions = true;
            self.dimensions = Some(dims);
        } else {
            match settings.get("resolution").and_then(|v| v.as_i64()) {
                Some(px) if px > 0 => {
                    self.enable_dimensions = true;
                    self.dimensions =
                        source_dims.map(|base| longer_side_dimensions(base, px as u32));
                }
                _ => {
                    self.enable_dimensions = false;
                    self.dimensions = None;
                }
            }
        }
        self.enable_fps = get_bool("shouldEnableCustomFPS").unwrap_or(false);
        if let Some(f) = settings.get("customFPS").and_then(|v| v.as_f64()) {
            self.fps = f.round().max(1.0) as u32;
        }
        self.enable_speed = get_bool("shouldEnableCustomSpeed").unwrap_or(false);
        if let Some(s) = settings.get("customSpeed").and_then(|v| v.as_f64()) {
            self.speed = s;
        }
        match settings.get("transform") {
            Some(t) if !t.is_null() => {
                self.enable_transform = true;
                self.straighten = 0.0;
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
                // Portable flips are in output (engine) axes; the editor
                // works in displayed (rotated) axes — swapped by a
                // quarter turn. The shared resolver does the same
                // conversion (and the aspect-ratio crop) when the
                // source size is known.
                let portable = crate::core::planning::PortableTransform {
                    rotate,
                    flip: crate::core::planning::PortableFlip {
                        horizontal: flip_h,
                        vertical: flip_v,
                    },
                    aspect_ratio: self.crop_aspect.clone(),
                };
                let resolved = source_dims.and_then(|(w, h)| {
                    crate::core::planning::get_transforms_for_media(
                        &portable,
                        w as f64,
                        h as f64,
                    )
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
            _ => {
                self.enable_transform = false;
                self.clear_transform();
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
            self.dynamic_range = Some(ImageDynamicRangeConfig {
                mode: match mode {
                    "boost" => ImageDynamicRangeMode::Boost,
                    "sdr" => ImageDynamicRangeMode::Sdr,
                    _ => ImageDynamicRangeMode::Original,
                },
                intensity,
            });
        } else {
            self.dynamic_range = None;
        }
        self.denoise_voice = settings.pointer("/audioConfig/denoiseVoice")
            .and_then(Value::as_bool).unwrap_or(false);
        if let Some(ac) = settings.get("audioConfig") {
            if let Some(vol) = ac.get("volume").and_then(|v| v.as_f64()) {
                // Tauri's volume slider goes to 200%; preserve preset values.
                self.volume_pct = vol.clamp(0.0, 200.0);
            }
            if let Some(internal) = ac.get("audioCodec").and_then(|v| v.as_str()) {
                if internal == "-" {
                    self.audio_codec = "default".to_string();
                } else if let Some(c) = internal_to_audio_codec(internal) {
                    self.audio_codec = c.to_string();
                }
            }
            if let Some(layout) = ac
                .get("audioChannelConfig")
                .and_then(|c| c.get("channelLayout"))
                .and_then(|v| v.as_str())
            {
                self.audio_channels = if layout == "mono" { 1 } else { 2 };
            }
            if let Some(cc) = ac.get("audioChannelConfig") {
                if let Some(swap) = cc.get("stereoSwapChannels").and_then(|v| v.as_bool()) {
                    self.audio_swap_channels = swap;
                }
                if let Some(ms) = cc.get("monoSource") {
                    if let Some(left) = ms.get("left").and_then(|v| v.as_bool()) {
                        self.audio_mono_left = left;
                    }
                    if let Some(right) = ms.get("right").and_then(|v| v.as_bool()) {
                        self.audio_mono_right = right;
                    }
                }
            }
            if let Some(kbps) = ac.get("bitrate").and_then(|v| v.as_f64()) {
                if kbps > 0.0 {
                    self.audio_bitrate_kbps = kbps.round() as u32;
                }
            }
        }
        self.enable_clips = get_bool("shouldEnableClips").unwrap_or(false);
        if let Some(m) = settings.get("clipsMode").and_then(|v| v.as_str()) {
            if m == "time" || m == "count" {
                self.clips_mode = m.to_string();
            }
        }
        if let Some(c) = settings.get("clipCount").and_then(|v| v.as_f64()) {
            self.clip_count = (c.round() as u32).max(2);
        }
        if let Some(l) = settings.get("clipLengthInSeconds").and_then(|v| v.as_f64()) {
            if l > 0.0 {
                self.clip_length_secs = l;
            }
        }
        self.enable_audio_codec = get_bool("shouldEnableCustomAudioCodec").unwrap_or(false);
        if !self.enable_audio_codec {
            self.audio_codec = "default".to_string();
        }
        self.enable_audio_channels = get_bool("shouldEnableCustomChannel").unwrap_or(false);
        self.enable_audio_bitrate = get_bool("shouldEnableCustomBitrate").unwrap_or(false);
    }

    /// Inverse of `apply_preset_settings`: the internal
    /// preset-settings JSON (the shape `presets.json` stores and the
    /// contract translator consumes). The preset `resolution` is the
    /// longer side of the custom dimensions, as in Tauri.
    pub fn to_preset_settings(&self) -> Value {
        let mut map = serde_json::Map::new();
        let mut insert = |k: &str, v: Value| {
            map.insert(k.to_string(), v);
        };
        insert(
            "convertToExtension",
            Value::String(if self.extension == "same" {
                "-".to_string()
            } else {
                self.extension.clone()
            }),
        );
        insert("shouldDisableCompression", Value::Bool(self.lossless));
        insert("quality", json!(self.quality));
        insert(
            "shouldUseTargetSize",
            Value::Bool(self.mode == "targetSize"),
        );
        insert("targetSizeInMB", json!(self.target_size_mb));
        insert("shouldEnableClips", Value::Bool(self.enable_clips));
        insert("clipsMode", Value::String(self.clips_mode.clone()));
        insert("clipCount", json!(self.clip_count));
        insert("clipLengthInSeconds", json!(self.clip_length_secs));
        insert(
            "shouldEnableCustomVideoCodec",
            Value::Bool(self.enable_codec),
        );
        if self.enable_codec {
            insert(
                "customVideoCodec",
                Value::String(
                    if self.codec == "default" {
                        "-".to_string()
                    } else {
                        video_codec_to_internal(if self.codec == "h265" {
                            "hevc"
                        } else {
                            &self.codec
                        })
                        .unwrap_or("libx264")
                        .to_string()
                    },
                ),
            );
        }
        insert("shouldEnableCustomFPS", Value::Bool(self.enable_fps));
        if self.enable_fps {
            insert("customFPS", json!(self.fps));
        }
        insert("shouldEnableCustomSpeed", Value::Bool(self.enable_speed));
        if self.enable_speed {
            insert("customSpeed", json!(self.speed));
        }
        insert("stripFileDates", Value::Bool(self.strip_file_dates));
        insert("shouldStripMetadata", Value::Bool(!self.keep_metadata));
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
                // Portable flips are in output (engine) axes: swapped
                // relative to the editor's displayed axes by a
                // quarter turn.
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
        insert(
            "dynamicRange",
            match &self.dynamic_range {
                Some(dr) => json!({
                    "mode": match dr.mode {
                        ImageDynamicRangeMode::Boost => "boost",
                        ImageDynamicRangeMode::Sdr => "sdr",
                        ImageDynamicRangeMode::Original => "original",
                    },
                    "intensity": dr.intensity,
                }),
                None => Value::Null,
            },
        );
        insert(
            "audioConfig",
            json!({
                "volume": self.volume_pct,
                "denoiseVoice": self.denoise_voice && !self.extension.eq_ignore_ascii_case("gif"),
                "audioCodec": if self.enable_audio_codec {
                    audio_codec_to_internal(&self.audio_codec).unwrap_or("-")
                } else {
                    "-"
                },
                "audioChannelConfig": if self.enable_audio_channels {
                    if self.audio_channels <= 1 {
                        json!({ "channelLayout": "mono", "monoSource": { "left": self.audio_mono_left, "right": self.audio_mono_right } })
                    } else {
                        json!({ "channelLayout": "stereo", "stereoSwapChannels": self.audio_swap_channels })
                    }
                } else {
                    Value::Null
                },
                "bitrate": if self.enable_audio_bitrate {
                    json!(self.audio_bitrate_kbps)
                } else {
                    Value::Null
                },
            }),
        );
        insert(
            "shouldEnableCustomAudioCodec",
            Value::Bool(self.enable_audio_codec),
        );
        insert(
            "shouldEnableCustomChannel",
            Value::Bool(self.enable_audio_channels),
        );
        insert(
            "shouldEnableCustomBitrate",
            Value::Bool(self.enable_audio_bitrate),
        );
        insert(
            "shouldEnableCustomVolume",
            Value::Bool(self.volume_pct != 100.0),
        );
        Value::Object(map)
    }

    /// Temporary Slice-A adapter onto the simplified engine config.
    /// Removed when the main window switches to the core domain
    /// engine (Slice B); custom dimensions collapse to their longer
    /// side, which is exact while aspect is preserved.
    #[allow(dead_code)]
    pub fn to_simplified(&self) -> VideoCompressConfig {
        VideoCompressConfig {
            mode: self.mode.clone(),
            lossless: self.lossless,
            quality: self.quality as f64,
            target_size_mb: self.target_size_mb,
            enable_codec: self.enable_codec && self.codec != "default",
            codec: self.codec.clone(),
            enable_resolution: self.enable_dimensions,
            resolution: self.longer_side().unwrap_or(1080),
            enable_transform: self.enable_transform,
            rotate_deg: self.rotate_deg,
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            enable_trim: self.enable_trim,
            trim_start_secs: self.trim_start_secs,
            trim_end_secs: self.trim_end_secs,
            enable_speed: self.enable_speed,
            speed: self.speed,
            enable_fps: self.enable_fps,
            fps: self.fps,
            extension: self.extension.clone(),
            enable_volume: self.volume_pct != 100.0,
            volume_pct: self.volume_pct,
            remove_audio: false,
            enable_audio_codec: self.enable_audio_codec,
            audio_codec: self.audio_codec.clone(),
            enable_audio_channels: self.enable_audio_channels,
            audio_channels: self.audio_channels,
            enable_audio_bitrate: self.enable_audio_bitrate,
            audio_bitrate_kbps: self.audio_bitrate_kbps,
            keep_metadata: self.keep_metadata,
            preset_name: self.preset_name.clone(),
        }
    }
}

impl VideoUiConfig {
    /// Only one-shot exports may include file-specific values, including explicit removals.
    pub(super) fn export_metadata(&self, contract: &mut Value, source_ext: &str) {
        if !self.keep_metadata || contract["settings"]["metadata"]["mode"] != "keep" {
            return;
        }
        let ext = self.output_container(source_ext);
        for (key, edit) in self.custom_metadata.for_output(&ext).fields() {
            if let Some(value) = edit {
                contract["settings"]["metadata"]["set"][key] = Value::String(value.to_owned());
            }
        }
    }

    fn output_container(&self, source_ext: &str) -> String {
        let ext = self.resolved_extension(source_ext);
        match ext.as_str() {
            "m4v" => "mp4".to_string(),
            "mts" | "m2ts" => "ts".to_string(),
            other => other.to_string(),
        }
    }

    /// Build the shared domain config for the core engine, mirroring
    /// the queue builder (`queue_runner::prepare_video_item`):
    /// lossless is `preset_name: None` + quality 101, target size is
    /// planned separately (`plan_target_size`), custom dimensions
    /// are exact output dimensions, codec choices are internal names
    /// dropped when incompatible with the container.
    /// Effective output duration in seconds after applying trim segments and speed.
    /// Used for accurate compression progress % across single & batch modes.
    pub fn effective_output_duration_secs(&self, source_duration_secs: f64) -> f64 {
        let mut d = source_duration_secs.max(0.0);
        if self.enable_trim {
            let kept: f64 = self
                .trim_segments
                .iter()
                .filter(|s| s.end > s.start)
                .map(|s| s.end - s.start)
                .sum();
            if kept > 0.0 {
                d = kept;
            } else if self.trim_end_secs > self.trim_start_secs {
                d = self.trim_end_secs - self.trim_start_secs;
            }
        }
        if self.enable_speed && self.speed > 0.0 {
            d /= self.speed.clamp(0.25, 4.0);
        }
        d.max(0.1)
    }

    /// Expected total progress duration in milliseconds for `VideoCompressionProgress`.
    /// GIF output runs two passes (intermediate video + `ffmpeg -> gifski` with duration
    /// offset), so its total emitted duration is `2 × effective_output_duration_secs`.
    pub fn progress_duration_ms(&self, source_duration_secs: f64, output_ext: &str) -> f64 {
        let mut d = self.effective_output_duration_secs(source_duration_secs);
        if output_ext.eq_ignore_ascii_case("gif") {
            d *= 2.0;
        }
        (d * 1000.0).max(1.0)
    }

    pub fn to_domain_config(
        &self,
        media: &crate::core::probe::ProbedMedia,
        settings: &crate::core::settings::DomainSettings,
    ) -> crate::core::domain::VideoCompressionConfig {
        use crate::core::domain::{
            AudioChannelConfig, AudioConfig, MediaTransform, MonoSource, SubtitleConfig,
            SubtitlesConfig, VideoClipsConfig, VideoCompressionConfig, VideoTrimSegment,
        };

        // An image sequence has no audio to extract: force a video container
        let convert_to = if media.sequence.is_some() && self.is_audio_output() {
            String::from("mp4")
        } else {
            self.output_container(&media.extension)
        };
        let is_audio = self.is_audio_output() || matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let source_dims = match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };

        // Lossless (unless a target size is being aimed at): the
        // engine treats an unset preset name as lossless encoding.
        let (preset_name, quality) = if is_audio || !self.lossless
        {
            (Some("ironclad".to_string()), self.quality)
        } else {
            (None, 101)
        };

        // Custom dimensions are post-transform output dimensions
        // (displayed_dimensions already accounts for rotation/crop).
        let dimensions = if self.enable_dimensions {
            self.displayed_dimensions(source_dims)
                .map(|(w, h)| (w as f64, h as f64))
        } else {
            None
        };

        let fps = if self.enable_fps {
            Some(self.fps.to_string())
        } else {
            None
        };

        let mut video_codec = if self.enable_codec && !is_audio {
            let public = if self.codec == "h265" { "hevc" } else { &self.codec };
            let internal = video_codec_to_internal(public).map(str::to_string);
            match &internal {
                Some(_) if crate::core::contract::spec::is_video_codec_compatible(
                    public,
                    &convert_to,
                ) =>
                {
                    internal
                }
                _ => None,
            }
        } else {
            None
        };
        // Canonical history order matching the engine's application:
        // rotate/flip filters in sequence, then the latest straighten,
        // then the latest crop (in post-transform pixels), then scale.
        let transform_history = if self.enable_transform && !is_audio {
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
                    value: self.straighten as f64,
                });
            }
            if let Some(src) = source_dims {
                if let Some(crop) = self.crop_pixels(src) {
                    history.push(MediaTransform::Crop { value: crop });
                }
            }
            if history.is_empty() {
                None
            } else {
                Some(history)
            }
        } else {
            None
        };

        let trim_segments = if self.enable_trim {
            let valid: Vec<VideoTrimSegment> = self
                .trim_segments
                .iter()
                .filter(|s| s.end > s.start)
                .map(|s| VideoTrimSegment {
                    start: s.start.max(0.0),
                    end: s.end,
                })
                .collect();
            if !valid.is_empty() {
                Some(valid)
            } else if self.trim_end_secs > self.trim_start_secs {
                Some(vec![VideoTrimSegment {
                    start: self.trim_start_secs.max(0.0),
                    end: self.trim_end_secs,
                }])
            } else {
                None
            }
        } else {
            None
        };

        let speed = if self.enable_speed && (self.speed - 1.0).abs() > f64::EPSILON {
            Some(self.speed.clamp(0.25, 4.0) as f32)
        } else {
            None
        };

        let volume = self.volume_pct.round().clamp(0.0, 200.0) as u16;
        let mut audio_codec = if self.enable_audio_codec
            && self.audio_codec != "copy"
            && self.audio_codec != "default"
        {
            audio_codec_to_internal(&self.audio_codec).map(str::to_string)
        } else {
            None
        };
        if let Some(ref codec) = audio_codec {
            let public = internal_to_audio_codec(codec).unwrap_or("");
            if !crate::core::contract::spec::is_audio_codec_compatible(public, &convert_to) {
                audio_codec = None;
            }
        }
        let audio_config = AudioConfig {
            denoise_voice: (self.denoise_voice && volume != 0 && convert_to != "gif").then_some(true),
            volume,
            audio_channel_config: if self.enable_audio_channels && volume != 0 {
                Some(if self.audio_channels <= 1 {
                    AudioChannelConfig {
                        channel_layout: Some("mono".to_string()),
                        mono_source: Some(MonoSource {
                            left: self.audio_mono_left,
                            right: self.audio_mono_right,
                        }),
                        stereo_swap_channels: None,
                    }
                } else {
                    AudioChannelConfig {
                        channel_layout: Some("stereo".to_string()),
                        mono_source: None,
                        stereo_swap_channels: Some(self.audio_swap_channels),
                    }
                })
            } else {
                None
            },
            bitrate: if self.enable_audio_bitrate && volume != 0 {
                Some(self.audio_bitrate_kbps)
            } else {
                None
            },
            audio_codec,
            selected_audio_tracks: if self.enable_audio_tracks {
                Some(self.selected_audio_tracks.clone())
            } else {
                None
            },
            external_audio_paths: if self.external_audio_tracks.is_empty() {
                None
            } else {
                Some(
                    self.external_audio_tracks
                        .iter()
                        .map(|t| t.path.clone())
                        .collect(),
                )
            },
        };

        let watermark = if self.enable_watermark && !is_audio {
            self.watermark
                .as_ref()
                .filter(|w| w.has_image())
                .map(|w| w.to_domain(true))
        } else {
            None
        };
        let subtitles_config = if self.enable_subtitles {
            Some(SubtitlesConfig {
                subtitles: self
                    .external_subtitles
                    .iter()
                    .map(|s| SubtitleConfig {
                        subtitle_path: Some(s.path.clone()),
                        language: s.language.clone(),
                        title: s.title.clone(),
                        file_name: s.file_name.clone(),
                    })
                    .collect(),
                should_enable_subtitles: Some(true),
                preserve_existing_subtitles: Some(self.preserve_existing_subtitles),
            })
        } else {
            None
        };
        let clips = if self.enable_clips && !is_audio && convert_to != "gif" {
            let mut out_dur = media.duration_secs.unwrap_or(0.0);
            if self.enable_trim {
                let seg_sum: f64 = self
                    .trim_segments
                    .iter()
                    .filter(|s| s.end > s.start)
                    .map(|s| s.end - s.start)
                    .sum();
                if seg_sum > 0.0 {
                    out_dur = seg_sum;
                } else if self.trim_end_secs > self.trim_start_secs {
                    out_dur = self.trim_end_secs - self.trim_start_secs;
                }
            }
            if self.enable_speed && self.speed > 0.0 {
                out_dur /= self.speed.clamp(0.25, 4.0);
            }
            let clip_dur = if self.clips_mode == "time" {
                self.clip_length_secs
            } else {
                out_dur / self.clip_count.max(1) as f64
            };
            if clip_dur >= 1.0 && out_dur > clip_dur {
                Some(VideoClipsConfig {
                    duration_seconds: clip_dur,
                })
            } else {
                None
            }
        } else {
            None
        };

        // Image sequences are video-only: quality encoding, no audio/trim/transform/subtitles/HDR
        let (preset_name, quality, audio_config, transform_history, trim_segments, subtitles_config, watermark, dynamic_range) =
            if media.sequence.is_some() {
                let mut audio = audio_config;
                audio.volume = 0;
                audio.denoise_voice = None;
                audio.external_audio_paths = None;
                audio.selected_audio_tracks = None;
                (
                    Some(String::from("ironclad")),
                    self.quality,
                    audio,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            } else {
                (
                    preset_name,
                    quality,
                    audio_config,
                    transform_history,
                    trim_segments,
                    subtitles_config,
                    watermark,
                    self.dynamic_range.clone(),
                )
            };

        let edits = self.custom_metadata.for_output(&convert_to);
        VideoCompressionConfig {
            video_id: media.id.clone(),
            video_path: media.path.to_string_lossy().to_string(),
            convert_to_extension: convert_to,
            preset_name,
            audio_config,
            quality,
            dimensions,
            fps,
            video_codec,
            transform_history,
            watermark,
            strip_metadata: Some(!self.keep_metadata),
            metadata_config: (self.keep_metadata && !edits.is_empty()).then_some(edits),
            custom_thumbnail_path: if self.enable_custom_thumbnail {
                self.custom_thumbnail_path.clone()
            } else {
                None
            },
            should_enable_custom_thumbnail: if self.enable_custom_thumbnail {
                Some(true)
            } else {
                None
            },
            trim_segments,
            subtitles_config,
            speed,
            target_size: None,
            dynamic_range,
            use_hardware_acceleration: Some(settings.use_hardware_acceleration),
            cpu_threads: settings.cpu_thread_limit,
            clips,
            sequence: media.sequence.clone(),
        }
    }

    /// Plan a target-size encode into `cfg.target_size` (mirrors the
    /// queue builder): estimates the quality size, then budgets the
    /// bitrate (lowering dimensions/fps when needed). No-op unless
    /// target-size mode is active and not lossless.
    pub async fn plan_target_size(
        &self,
        app: &crate::core::host::AppHandle,
        media: &crate::core::probe::ProbedMedia,
        settings: &crate::core::settings::DomainSettings,
        cfg: &mut crate::core::domain::VideoCompressionConfig,
    ) -> Result<Option<SizeEstimate>, String> {
        use crate::core::domain::TargetSize;
        use crate::core::planning::{
            plan_audio_target_size, plan_video_target_size, supports_audio_target_size,
            VideoTargetSizeInput,
        };

        let is_audio = self.is_audio_output() || matches!(media.kind, crate::core::probe::MediaKind::Audio);
        if self.mode != "targetSize" || (!is_audio && self.lossless) || cfg.convert_to_extension == "gif" {
            return Ok(None);
        }
        let duration = media.duration_secs.unwrap_or(0.0);
        let output_duration = if duration > 0.0 {
            self.effective_output_duration_secs(duration)
        } else {
            duration
        };

        if is_audio {
            if !supports_audio_target_size(
                &cfg.convert_to_extension,
                cfg.audio_config.audio_codec.as_deref(),
            ) {
                return Err(crate::i18n::t("targetSize.audioLossless").to_string());
            }
            let mut probe = crate::core::ffprobe::FFPROBE::new(app)?;
            let streams = probe
                .get_audio_streams(&cfg.video_path)
                .await
                .ok();
            let stream = streams.as_ref().and_then(|s| s.first());
            let sample_rate = stream.and_then(|s| s.sample_rate.parse::<u32>().ok());
            let channels = if cfg.audio_config
                .audio_channel_config
                .as_ref()
                .and_then(|c| c.channel_layout.as_deref())
                == Some("mono")
            {
                Some(1)
            } else {
                stream.and_then(|s| s.channels.parse::<u32>().ok())
            };
            let plan = plan_audio_target_size(
                self.target_size_mb,
                output_duration,
                &cfg.convert_to_extension,
                cfg.audio_config.audio_codec.as_deref(),
                sample_rate,
                channels,
            )
            .ok_or_else(|| crate::i18n::t("targetSize.audioDurationMissing").to_string())?;
            if plan.is_too_small {
                return Err(format!(
                    "{} ({:.1} MB)",
                    crate::i18n::t("targetSize.audioTooSmall"),
                    plan.minimum_size_in_mb
                ));
            }
            if cfg.audio_config.volume != 0 {
                cfg.audio_config.bitrate = Some(plan.bitrate);
            }
            cfg.target_size = Some(TargetSize {
                size_in_bytes: plan.size_in_bytes,
                video_bitrate: 0,
                audio_bitrate: Some(plan.bitrate),
                retry_on_cpu: false,
                quality_first: false,
            });
            return Ok(Some(SizeEstimate::UpTo(plan.size_in_bytes)));
        }

        let Some(base_dims) = cfg.dimensions.or(match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w as f64, h as f64)),
            _ => None,
        }) else {
            return Err(crate::i18n::t("nativeUi.infoFailed").to_string());
        };
        if duration <= 0.0 {
            return Err(crate::i18n::t("clips.durationUnknown").to_string());
        }
        let source_fps = media.fps;
        let plan_dims = base_dims;
        let plan_fps = match cfg.fps.as_deref().and_then(|f| f.parse::<f64>().ok()) {
            Some(cf) => Some(source_fps.map_or(cf, |sf| cf.min(sf))),
            None => source_fps,
        };
        let plan_codec = cfg.video_codec.clone().or_else(|| {
            if cfg.convert_to_extension == "webm" {
                Some("libvpx-vp9".to_string())
            } else {
                None
            }
        });
        let has_audio = {
            let mut probe = crate::core::ffprobe::FFPROBE::new(app)?;
            probe
                .get_audio_streams(&cfg.video_path)
                .await
                .map(|s| !s.is_empty())
                .unwrap_or(false)
        };
        let track_count = if cfg.audio_config.volume == 0 || !has_audio {
            0
        } else {
            1
        };

        let est_size = {
            let hw = settings.use_hardware_acceleration;
            let mut ffmpeg = crate::core::ffmpeg::FFMPEG::new(app)?
                .with_hardware_acceleration(Some(hw))
                .with_cpu_thread_limit(cfg.cpu_threads);
            ffmpeg
                .estimate_video_size(&format!("estimate-{}", media.id), &*cfg, duration)
                .await
                .ok()
        };

        let plan = plan_video_target_size(&VideoTargetSizeInput {
            target_size_in_mb: self.target_size_mb,
            duration_in_seconds: output_duration,
            width: plan_dims.0,
            height: plan_dims.1,
            fps: plan_fps,
            source_size_in_bytes: Some(media.size_bytes),
            source_duration_in_seconds: Some(duration),
            audio_track_count: track_count,
            audio_bitrate: cfg.audio_config.bitrate,
            video_codec: plan_codec,
            quality_size_in_bytes: est_size,
        });
        if !plan.fits_at_quality {
            if plan.is_resolution_lowered {
                cfg.dimensions = Some((plan.dimensions[0] as f64, plan.dimensions[1] as f64));
            }
            if let Some(fps_val) = plan.fps {
                cfg.fps = Some((fps_val.round() as u32).to_string());
            }
            if cfg.audio_config.volume != 0 {
                if let Some(ab) = plan.audio_bitrate {
                    cfg.audio_config.bitrate = Some(ab);
                }
            }
        }
        cfg.target_size = Some(TargetSize {
            size_in_bytes: plan.size_in_bytes,
            video_bitrate: plan.video_bitrate,
            audio_bitrate: None,
            retry_on_cpu: settings.use_hardware_acceleration && settings.retry_target_size_on_cpu,
            quality_first: plan.fits_at_quality,
        });
        Ok(Some(SizeEstimate::video(plan.size_in_bytes, plan.fits_at_quality, est_size)))
    }
}


#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeEstimate {
    About(u64),
    UpTo(u64),
}

impl SizeEstimate {
    fn video(limit: u64, fits: bool, quality_bytes: Option<u64>) -> Self {
        match quality_bytes {
            Some(bytes) if fits => Self::About(bytes.min(limit)),
            _ => Self::UpTo(limit),
        }
    }

    pub fn label(self) -> String {
        use crate::core::paths::format_bytes;
        use crate::i18n::t_fmt;
        match self {
            Self::About(bytes) => t_fmt("preview.estimatedSize", "Estimated size: about {{size}}", &[("size", &format_bytes(bytes))]),
            Self::UpTo(bytes) => t_fmt("preview.estimatedSizeUpTo", "Estimated size: up to {{size}}", &[("size", &format_bytes(bytes))]),
        }
    }
}

#[test]
fn estimate_distinguishes_quality_from_bitrate_budget() {
    use SizeEstimate::*;
    assert_eq!(SizeEstimate::video(500, true, Some(300)), About(300));
    assert_eq!(SizeEstimate::video(500, true, Some(501)), About(500));
    assert_eq!(SizeEstimate::video(500, false, Some(600)), UpTo(500));
    assert_eq!(SizeEstimate::video(500, true, None), UpTo(500));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_edits_are_only_exported_for_one_shot_supported_outputs() {
        let mut cfg = VideoUiConfig::default();
        assert!(!cfg.keep_metadata);
        cfg.keep_metadata = true;
        let preset = cfg.to_preset_settings();
        cfg.custom_metadata.creation_time = Some(String::new());
        assert!(!cfg.custom_metadata.is_empty());
        cfg.custom_metadata.artist = Some("Edited".to_owned());
        assert_eq!(cfg.to_preset_settings(), preset);
        for ext in ["mp4", "wav"] {
            let mut contract = json!({"settings":{"metadata":{"mode":"keep"}}});
            cfg.export_metadata(&mut contract, ext);
            let tags = &contract["settings"]["metadata"]["set"];
            assert_eq!(tags["artist"], "Edited");
            assert_eq!(tags["creationTime"].as_str(), (ext == "mp4").then_some(""));
            assert!(tags.get("title").is_none());
        }
    }

    #[test]
    fn preset_settings_round_trip_covers_lossless_dimensions_and_hdr() {
        let mut src = VideoUiConfig::default();
        src.lossless = true;
        src.quality = 72;
        src.enable_codec = true;
        src.codec = "h265".to_string();
        src.enable_dimensions = true;
        src.dimensions = Some((1920, 1080));
        src.dynamic_range = Some(ImageDynamicRangeConfig {
            mode: ImageDynamicRangeMode::Boost,
            intensity: 3.0,
        });
        src.keep_metadata = true;

        let settings = src.to_preset_settings();
        assert_eq!(settings["shouldDisableCompression"], json!(true));
        assert_eq!(settings["resolution"], json!(1920));
        assert_eq!(settings["customVideoCodec"], json!("libx265"));
        assert_eq!(settings["dynamicRange"]["mode"], json!("boost"));
        assert_eq!(settings["dynamicRange"]["intensity"], json!(3.0));

        let mut dst = VideoUiConfig::default();
        dst.apply_preset_settings(&settings, Some((1280, 720)));
        assert!(dst.lossless);
        assert_eq!(dst.quality, 72);
        assert_eq!(dst.codec, "h265");
        assert_eq!(dst.dimensions, Some((1920, 1080)));
        assert!(dst.keep_metadata);
        let dr = dst.dynamic_range.expect("dynamic range applied");
        assert_eq!(dr.mode, ImageDynamicRangeMode::Boost);
        assert_eq!(dr.intensity, 3.0);
    }

    #[test]
    fn voice_denoise_is_opt_in_and_resets_on_legacy_presets() {
        let mut cfg = VideoUiConfig::default();
        assert!(!cfg.denoise_voice);
        cfg.denoise_voice = true;
        let saved = cfg.to_preset_settings();
        let mut restored = VideoUiConfig::default();
        restored.apply_preset_settings(&saved, None);
        assert!(restored.denoise_voice);
        restored.apply_preset_settings(&json!({"audioConfig":{"volume":100}}), None);
        assert!(!restored.denoise_voice);
        cfg.extension = "gif".into();
        assert_eq!(cfg.to_preset_settings()["audioConfig"]["denoiseVoice"], false);
    }

    #[test]
    fn resolution_preset_applies_longer_side_against_source_aspect() {
        let settings = json!({ "resolution": 1080 });
        let mut cfg = VideoUiConfig::default();
        // Portrait source: 1080 is the longer side (height).
        cfg.apply_preset_settings(&settings, Some((1078, 1920)));
        assert!(cfg.enable_dimensions);
        assert_eq!(cfg.dimensions, Some((606, 1080)));
        assert_eq!(cfg.longer_side(), Some(1080));
    }

    #[test]
    fn crop_pixels_convert_fractions_in_displayed_space() {
        let mut cfg = VideoUiConfig::default();
        cfg.enable_transform = true;
        cfg.crop = Some(CropFractions {
            left: 0.25,
            top: 0.25,
            width: 0.5,
            height: 0.5,
        });
        let px = cfg.crop_pixels((1000, 500)).expect("crop px");
        assert_eq!((px.left, px.top, px.width, px.height), (250.0, 125.0, 500.0, 250.0));
        // Rotated 90: displayed space swaps axes.
        cfg.rotate_deg = 90;
        let px = cfg.crop_pixels((1000, 500)).expect("rotated crop px");
        assert_eq!((px.left, px.top, px.width, px.height), (125.0, 250.0, 250.0, 500.0));
        // Full crop without tilt is no engine crop.
        cfg.rotate_deg = 0;
        cfg.crop = Some(CropFractions::full());
        assert!(cfg.crop_pixels((1000, 500)).is_none());
    }

    #[test]
    fn inscribed_crop_at_45_degrees_is_centered_half() {
        let mut cfg = VideoUiConfig::default();
        cfg.enable_transform = true;
        cfg.straighten = 45.0;
        let ins = cfg.inscribed_crop_fractions((1000, 1000));
        assert!((ins.left - 0.25).abs() < 0.001, "left={}", ins.left);
        assert!((ins.width - 0.5).abs() < 0.001, "width={}", ins.width);
    }

    #[test]
    fn longer_side_helpers_keep_aspect() {
        let mut cfg = VideoUiConfig::default();
        cfg.set_longer_side(720, (1078, 1920));
        assert_eq!(cfg.dimensions, Some((404, 720)));
        cfg.set_dimension(true, 800, (1078, 1920));
        assert_eq!(cfg.dimensions, Some((800, 1425)));
        assert!(!cfg.is_original_dimensions(Some((1078, 1920))));
        cfg.clear_dimensions();
        assert!(cfg.is_original_dimensions(Some((1078, 1920))));
    }

    #[test]
    fn to_domain_config_sequence_forces_quality_and_drops_unsupported() {
        use crate::core::domain::VideoSequenceConfig;
        use crate::core::probe::{MediaKind, ProbedMedia};
        use crate::core::settings::DomainSettings;

        let mut media = ProbedMedia::output_stub(
            std::path::PathBuf::from("frames/frame_0001.png"),
            100,
            MediaKind::Video,
        );
        media.sequence = Some(VideoSequenceConfig {
            fps: "24".into(),
            input_mode: "sequence".into(),
            directory: "frames".into(),
            pattern: Some("frame_%04d.png".into()),
            start_number: Some(1),
            frames: None,
            frame_count: 48,
        });
        media.duration_secs = Some(2.0);
        let mut cfg = VideoUiConfig::default();
        cfg.lossless = true;
        cfg.enable_transform = true;
        cfg.enable_trim = true;
        cfg.enable_subtitles = true;
        cfg.volume_pct = 100.0;
        cfg.extension = "mp3".into();
        let domain = cfg.to_domain_config(&media, &DomainSettings::default());
        assert_eq!(domain.preset_name.as_deref(), Some("ironclad"));
        assert_eq!(domain.convert_to_extension, "mp4");
        assert_eq!(domain.audio_config.volume, 0);
        assert!(domain.transform_history.is_none());
        assert!(domain.trim_segments.is_none());
        assert!(domain.subtitles_config.is_none());
        assert!(domain.dynamic_range.is_none());
        assert!(domain.target_size.is_none());
        let seq = domain.sequence.expect("sequence passed through");
        assert_eq!(seq.frame_count, 48);
        assert_eq!(seq.fps, "24");
    }
}

//! Single-image compression screen (`PreviewSingleMedia` image branch +
//! `image-settings`).
//!
//! Layout mirrors the GPUI video screen (header with inline details,
//! aspect-fitted preview, right Output Settings panel, pinned bottom
//! action bar), following the Tauri image UI: `Image | Others` tabs,
//! Quality/Target Size card, HDR Boost/Remove row, Resolution,
//! Transform (editor overlay on the preview), SVG scale/advanced
//! sections, Extension select, and the metadata-strip toggle in
//! Others. The Tauri fullscreen toggle is intentionally omitted.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    canvas, div, px, AnimationExt, AnyElement, Context, ElementId, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use gpui_kit::prelude::FluentBuilder;

use crate::ui::motion::{anim, spring_to, PANEL_MS, SPRING_CRISP, SPRING_GENTLE};

use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::ProbedMedia;
use crate::i18n::{t_fmt, t_or};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, ZINC_200, ZINC_800};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Divider,
    GlidingToggle, GlidingToggleOption, Image, ImageFit, ImageRadius, InfoTooltip, Modal,
    ModalBody, ModalHeader, ModalMotion, NumberInput, Select, SelectOption, Slider, SliderMark,
    SlidingPanels, StepperInput, HeroSpinner, Switch, TabItem, Tabs, TextInput, Tooltip,
    UnitSwitch,
};

use super::image_ui_config::ImageUiConfig;
use super::video_screen::{
    setting_toggle_row, setting_toggle_row_ex, spawn_row_height_animator, RowAnimState,
};
use super::video_ui_config::CropFractions;
use super::CompressoApp;

/// Maximum longer side for single-image disk previews (matching video's 1080p
/// cap). Keeps Retina previews crisp while preventing 10–50 MB images from
/// blowing up GPU texture memory or lagging the Transform editor.
const MAX_IMAGE_PREVIEW_LONG_SIDE: u32 = 1920;
const MAX_NATIVE_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;

/// Formats GPUI's `image` crate cannot decode natively, so we rasterize/decode
/// them into a cached PNG via CompressO's bundled codecs (`resvg`, `heif-dec`,
/// `djxl`, or bundled `ffmpeg`).
pub(crate) fn needs_raster_preview(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "svg" | "heif" | "heic" | "avif" | "jxl"
    )
}

fn needs_capped_preview(ext: &str, dims: Option<(u32, u32)>, size_bytes: u64) -> bool {
    needs_raster_preview(ext)
        || dims.is_some_and(|(w, h)| w.max(h) > MAX_IMAGE_PREVIEW_LONG_SIDE)
        || size_bytes > MAX_NATIVE_PREVIEW_BYTES
}

fn downscale_image_to_preview(src: &std::path::Path, ext_lower: &str, out: &std::path::Path) -> bool {
    if out.is_file() {
        return true;
    }
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(mut cmd) = crate::core::tools::tool_command(crate::core::tools::BundledTool::Ffmpeg) else {
        return false;
    };
    let keep_alpha = matches!(
        ext_lower,
        "png" | "webp" | "gif" | "avif" | "tiff" | "tif" | "heic" | "heif" | "jxl" | "svg"
    );
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.args(["-y", "-v", "error", "-i"])
        .arg(src)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale='if(gte(iw,ih),min(1920,iw),-2)':'if(gte(iw,ih),-2,min(1920,ih))'",
        ]);
    if !keep_alpha {
        cmd.args(["-q:v", "2"]);
    }
    cmd.arg(out)
        .status()
        .ok()
        .is_some_and(|s| s.success())
        && out.is_file()
}

async fn prepare_capped_preview_file(
    src: &std::path::Path,
    ext: &str,
    dims: Option<(u32, u32)>,
    size_bytes: u64,
) -> Option<PathBuf> {
    let ext_lower = ext.to_ascii_lowercase();
    if needs_raster_preview(&ext_lower) {
        let png = prepare_raster_preview_png(src, &ext_lower, dims).await?;
        let needs_scale = image::image_dimensions(&png)
            .ok()
            .is_some_and(|(w, h)| w.max(h) > MAX_IMAGE_PREVIEW_LONG_SIDE);
        if needs_scale {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            png.hash(&mut hasher);
            let h = hasher.finish();
            let capped = crate::core::paths::app_cache_dir()?
                .join("image-preview")
                .join(format!("{h:x}-1920.png"));
            if downscale_image_to_preview(&png, "png", &capped) {
                return Some(capped);
            }
        }
        return Some(png);
    }

    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut hasher);
    size_bytes.hash(&mut hasher);
    let h = hasher.finish();
    let keep_alpha = matches!(ext_lower.as_str(), "png" | "webp" | "gif" | "tiff" | "tif");
    let out = crate::core::paths::app_cache_dir()?
        .join("image-preview")
        .join(if keep_alpha {
            format!("{h:x}-1920.png")
        } else {
            format!("{h:x}-1920.jpg")
        });
    if downscale_image_to_preview(src, &ext_lower, &out) {
        Some(out)
    } else {
        None
    }
}

async fn prepare_raster_preview_png(
    src: &std::path::Path,
    ext: &str,
    dims: Option<(u32, u32)>,
) -> Option<PathBuf> {
    let ext_lower = ext.to_ascii_lowercase();
    let src_str = src.to_string_lossy().to_string();
    if ext_lower == "svg" {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let out = crate::core::paths::app_cache_dir()?
            .join("image-preview")
            .join(format!("svg-{stamp}.png"));
        if let Some(parent) = out.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let scale = dims
            .map(|(w, h)| {
                let long = w.max(h) as f32;
                if long < 1024.0 {
                    (1024.0 / long).min(16.0)
                } else if long > 2048.0 {
                    2048.0 / long
                } else {
                    1.0
                }
            })
            .unwrap_or(1.0);
        let comp = crate::core::image::ImageCompressor::new_plain().ok()?;
        if comp
            .convert_svg_to_raster_img(&src_str, &out.to_string_lossy(), "png", Some(scale))
            .is_ok()
            && out.exists()
        {
            return Some(out);
        }
        return None;
    }

    if crate::core::image_codecs::is_modern(&ext_lower) {
        match crate::core::image_codecs::decoded_png_plain(&src_str, None, &[]).await {
            Ok(decoded) if decoded.exists() => return Some(decoded),
            Ok(_) => {}
            Err(err) => {
                log::warn!("[image_preview] decoded_png_plain failed for {ext_lower}: {err}");
            }
        }
    }

    // AVIF (and fallback for HEIF/HEIC): decode single frame to cached PNG via bundled ffmpeg.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out = crate::core::paths::app_cache_dir()?
        .join("image-preview")
        .join(format!("{ext_lower}-{stamp}.png"));
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut cmd = crate::core::tools::tool_command(crate::core::tools::BundledTool::Ffmpeg).ok()?;
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let status = cmd
        .args(["-y", "-v", "error", "-i"])
        .arg(src)
        .args(["-frames:v", "1"])
        .arg(&out)
        .status()
        .ok()?;
    if status.success() && out.exists() {
        Some(out)
    } else {
        None
    }
}

impl CompressoApp {
    // -- Presets (mirror the video preset machinery for images) --

    pub(crate) fn image_cfg_snapshot(&self) -> String {
        format!("{:?}", self.image_config)
    }

    pub fn image_preset_diverged(&self) -> bool {
        match &self.image_preset_snapshot {
            Some(s) => *s != self.image_cfg_snapshot(),
            None => false,
        }
    }

    pub fn apply_image_preset(&mut self, id_or_name: &str, cx: &mut Context<Self>) {
        let resolved = {
            let store = &self.settings_state.read(cx).presets_store;
            if id_or_name.eq_ignore_ascii_case("standard") {
                let p = crate::core::contract::translate::standard_preset("image");
                Some(("standard".to_string(), p.name, p.settings))
            } else {
                store
                    .presets
                    .iter()
                    .find(|p| {
                        p.media_type == "image"
                            && (p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
                    })
                    .map(|p| (p.id.clone(), p.name.clone(), p.settings.clone()))
            }
        };
        let Some((id, name, settings)) = resolved else {
            return;
        };
        let source_dims = self
            .media
            .first()
            .and_then(|m| match (m.width, m.height) {
                (Some(w), Some(h)) => Some((w, h)),
                _ => None,
            });
        let source_ext = self
            .media
            .first()
            .map(|m| m.extension.clone())
            .unwrap_or_default();
        self.image_config
            .apply_preset_settings(&settings, source_dims, &source_ext);
        self.image_config.preset_name = name;
        self.image_preset_applied_id = id;
        self.image_preset_snapshot = Some(self.image_cfg_snapshot());
        self.image_target_in_mb = self.image_config.target_size_kb >= 1000.0;
        cx.notify();
    }

    pub fn save_image_as_preset(&mut self, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let settings = self.image_config.to_preset_settings();
        let applied = self.image_preset_applied_id.clone();
        let new_id = self.settings_state.update(cx, |s, cx| {
            let created = s.presets_store.duplicate(&applied, "image");
            if let Some(p) = s
                .presets_store
                .presets
                .iter_mut()
                .find(|p| p.id == created.id)
            {
                p.name = name.clone();
                p.settings = settings.clone();
            }
            s.persist_presets();
            cx.notify();
            created.id
        });
        self.image_preset_applied_id = new_id;
        self.image_config.preset_name = name;
        self.image_preset_snapshot = Some(self.image_cfg_snapshot());
        self.image_preset_save_open = false;
        cx.notify();
    }

    pub fn update_image_preset(&mut self, cx: &mut Context<Self>) {
        if self.image_preset_applied_id == "standard" {
            return;
        }
        let settings = self.image_config.to_preset_settings();
        let id = self.image_preset_applied_id.clone();
        self.settings_state.update(cx, |s, cx| {
            if let Some(p) = s.presets_store.presets.iter_mut().find(|p| p.id == id) {
                p.settings = settings;
            }
            s.persist_presets();
            cx.notify();
        });
        self.image_preset_snapshot = Some(self.image_cfg_snapshot());
        cx.notify();
    }

    pub fn revert_image_preset(&mut self, cx: &mut Context<Self>) {
        self.transform_edit_mode = false;
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.crop_drag = None;
        self.image_show_original = false;

        // Reset per-file image edits outside presets (transform, watermark),
        // matching Tauri's `revertToPreset`.
        self.image_config.enable_transform = false;
        self.image_config.rotate_deg = 0;
        self.image_config.flip_h = false;
        self.image_config.flip_v = false;
        self.image_config.straighten = 0.0;
        self.image_config.crop = None;
        self.image_config.crop_aspect = None;
        self.image_config.enable_watermark = false;
        self.image_config.watermark = None;

        if let Some(old) = self.transform_render_path.take() {
            let _ = std::fs::remove_file(old);
        }
        self.clear_all_img_renders(cx);
        self.watermark_decoded = None;
        if let Some((_, _, old_img)) = self.watermark_sat_render.take() {
            cx.drop_image(old_img, None);
        }

        let id = self.image_preset_applied_id.clone();
        self.apply_image_preset(&id, cx);
    }

    // -- Import-time reset, dynamic-range probe, SVG preview --

    pub fn reset_image_info_state(&mut self) {
        self.image_info_tab = "container".into();
        self.image_info_basic = None;
        self.image_info_dimensions = None;
        self.image_info_color = None;
        self.image_info_exif = None;
        self.image_info_loading = false;
    }

    /// Reset the image config/state for a newly imported first image:
    /// standard preset applied, HDR info inspected async, SVG preview
    /// rasterized (GPUI images cannot render SVG directly).
    pub fn reset_image_for_media(&mut self, media: &ProbedMedia, cx: &mut Context<Self>) {
        self.image_config = ImageUiConfig::default();
        self.image_settings_tab = "image".into();
        self.image_dr_info = None;
        self.image_preview_path = None;
        self.image_output_preview_path = None;
        self.image_preview_loading = false;
        self.image_output_preview_loading = false;
        self.clear_all_img_renders(cx);
        self.img_tf_anim_rotate = 0.0;
        self.img_tf_anim_flip_x = 1.0;
        self.img_tf_anim_flip_y = 1.0;
        self.img_tf_anim_gen = self.img_tf_anim_gen.wrapping_add(1);
        self.img_tf_settle_gen = self.img_tf_settle_gen.wrapping_add(1);
        self.img_tf_zoom = 1.0;
        self.img_tf_pan = (0.0, 0.0);
        self.image_compare = false;
        self.image_compare_frac = 0.5;
        self.image_compare_drag = false;
        self.image_show_original = false;
        self.transform_edit_mode = false;
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.watermark_dims = None;
        self.watermark_dims_for = String::new();
        self.transform_still_path = None;
        self.transform_render_path = None;
        self.crop_drag = None;
        self.reset_image_info_state();

        if media.extension == "svg"
            && (media.width.unwrap_or(0) == 0 || media.height.unwrap_or(0) == 0)
        {
            if let Ok((w, h)) =
                crate::sys::fs::get_svg_dimension(&media.path.to_string_lossy())
            {
                if w > 0 && h > 0 {
                    if let Some(m) = self.media.first_mut() {
                        m.width = Some(w);
                        m.height = Some(h);
                    }
                }
            }
        }
        let source_dims = self
            .media
            .first()
            .and_then(|m| match (m.width, m.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            });
        let presets_store = self.settings_state.read(cx).presets_store.clone();
        let default_id = presets_store.default_preset_ids.get("image").to_string();
        if default_id != "standard" {
            if let Some(p) = presets_store
                .presets
                .iter()
                .find(|p| p.id == default_id && p.media_type == "image")
            {
                self.image_config
                    .apply_preset_settings(&p.settings, source_dims, &media.extension);
                self.image_config.preset_name = p.name.clone();
                self.image_preset_applied_id = p.id.clone();
            } else {
                let settings = crate::core::contract::translate::standard_preset("image").settings;
                self.image_config
                    .apply_preset_settings(&settings, source_dims, &media.extension);
                self.image_preset_applied_id = "standard".to_string();
            }
        } else {
            let settings = crate::core::contract::translate::standard_preset("image").settings;
            self.image_config
                .apply_preset_settings(&settings, source_dims, &media.extension);
            self.image_preset_applied_id = "standard".to_string();
        }
        self.image_preset_snapshot = Some(self.image_cfg_snapshot());
        self.image_target_in_mb = self.image_config.target_size_kb >= 1000.0;

        // Dynamic-range inspection (HDR row gating), async on the
        // host runtime like the queue's `inspect_source`.
        let path = media.path.to_string_lossy().to_string();
        let path_for_task = path.clone();
        cx.spawn(async move |this, cx| {
            let res = crate::core::host::spawn(async move {
                crate::core::image_dynamic_range::inspect_source_plain(
                    &path_for_task,
                    None,
                    &[],
                )
                .await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(Ok((info, _))) = res {
                    let same = app
                        .media
                        .first()
                        .map(|m| m.path.to_string_lossy() == path.as_str())
                        .unwrap_or(false);
                    if same {
                        app.image_dr_info = Some(info);
                        cx.notify();
                    }
                }
            });
        })
        .detach();

        if needs_capped_preview(&media.extension, source_dims, media.size_bytes) {
            self.image_preview_loading = true;
            let src = media.path.clone();
            let ext = media.extension.clone();
            let size_bytes = media.size_bytes;
            let src_cmp = src.clone();
            cx.spawn(async move |this, cx| {
                let res = crate::core::host::spawn(async move {
                    prepare_capped_preview_file(&src, &ext, source_dims, size_bytes).await
                })
                .await;
                let _ = this.update(cx, |app, cx| {
                    let same = app
                        .active_single_media()
                        .map(|m| m.path == src_cmp)
                        .unwrap_or(false);
                    if same {
                        app.image_preview_loading = false;
                        if let Ok(Some(out_path)) = res {
                            app.image_preview_path = Some(out_path);
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        // Normal single-image viewing renders directly from disk files (`Image::file`),
        // keeping 0 MB of decoded pixel buffers in RAM at rest. `img_decoded` is
        // loaded lazily only while the Transform editor is open and dropped on exit.
    }

    /// Decode the source image once into in-memory BGRA buffers + synchronous
    /// `RenderImage` so initial display, Original/Edited toggling, and live
    /// Transform editing never flash black.
    pub(crate) fn spawn_decode_image_preview(
        &mut self,
        decode_path: PathBuf,
        expected_media_path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let decoded = bg
                .spawn(async move { super::image_transform::load_decoded_preview(&decode_path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let same = app
                    .active_single_media()
                    .map(|m| m.path == expected_media_path)
                    .unwrap_or(false);
                if same {
                    if let Some(d) = decoded {
                        app.set_img_decoded(Some(d), cx);
                        if app.image_config.enable_transform {
                            app.render_image_transform_preview(cx);
                            app.refresh_image_edited_preview(cx);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Lazily fetch one ImageInfo tab's data (sync core fns on the
    /// background executor).
    pub fn fetch_image_info_tab(&mut self, tab: &str, cx: &mut Context<Self>) {
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let fetched = match tab {
            "color" => self.image_info_color.is_some(),
            "exif" => self.image_info_exif.is_some(),
            _ => self.image_info_basic.is_some() && self.image_info_dimensions.is_some(),
        };
        if fetched {
            return;
        }
        self.image_info_loading = true;
        cx.notify();
        let path = self
            .info_path
            .clone()
            .unwrap_or_else(|| media.path.clone())
            .to_string_lossy()
            .to_string();
        let tab_s = tab.to_string();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let path_bg = path.clone();
            let tab_bg = tab_s.clone();
            let res = bg
                .spawn(async move {
                    use crate::core::domain::*;
                    match tab_bg.as_str() {
                        "color" => crate::core::image_info::ImageInfo::get_color_info(&path_bg)
                            .map(|v| serde_json::to_value(v).unwrap_or(serde_json::Value::Null)),
                        "exif" => crate::core::image_info::ImageInfo::get_exif_info(&path_bg)
                            .map(|v| serde_json::to_value(v).unwrap_or(serde_json::Value::Null)),
                        _ => {
                            let basic =
                                crate::core::image_info::ImageInfo::get_basic_info(&path_bg)?;
                            let dims =
                                crate::core::image_info::ImageInfo::get_dimensions(&path_bg)?;
                            Ok(serde_json::json!({
                                "basic": serde_json::to_value(basic).unwrap_or(serde_json::Value::Null),
                                "dimensions": serde_json::to_value(dims).unwrap_or(serde_json::Value::Null),
                            }))
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.image_info_tab.as_ref() == tab_s.as_str() {
                    app.image_info_loading = false;
                }
                let same = app
                    .info_path
                    .clone()
                    .or_else(|| app.active_single_media().map(|m| m.path.clone()))
                    .map(|p| p.to_string_lossy() == path.as_str())
                    .unwrap_or(false);
                if same {
                    if let Ok(v) = res {
                        use crate::core::domain::*;
                        match tab_s.as_str() {
                            "color" => {
                                app.image_info_color =
                                    serde_json::from_value::<ImageColorInfo>(v).ok()
                            }
                            "exif" => {
                                app.image_info_exif = serde_json::from_value::<ExifInfo>(v).ok()
                            }
                            _ => {
                                if let Some(b) = v.get("basic") {
                                    app.image_info_basic =
                                        serde_json::from_value::<ImageBasicInfo>(b.clone()).ok();
                                }
                                if let Some(d) = v.get("dimensions") {
                                    app.image_info_dimensions =
                                        serde_json::from_value::<ImageDimensions>(d.clone()).ok();
                                }
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -- Transform editor entry/preview (shared editor state) --

    fn image_source_preview(&self, media: &ProbedMedia) -> Option<PathBuf> {
        let dims = match (media.width, media.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => None,
        };
        if needs_capped_preview(&media.extension, dims, media.size_bytes) {
            self.image_preview_path.clone()
        } else {
            self.image_preview_path
                .clone()
                .or_else(|| Some(media.path.clone()))
        }
    }

    pub fn enter_image_transform_edit(&mut self, cx: &mut Context<Self>) {
        self.transform_edit_mode = true;
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.img_tf_zoom = 1.0;
        self.img_tf_pan = (0.0, 0.0);
        self.img_tf_anim_rotate = self.image_config.rotate_deg as f32;
        self.img_tf_anim_flip_x = if self.image_config.flip_h { -1.0 } else { 1.0 };
        self.img_tf_anim_flip_y = if self.image_config.flip_v { -1.0 } else { 1.0 };
        if self.image_config.crop.is_none() {
            self.image_config.crop = Some(CropFractions::full());
        }
        let Some(media) = self.active_single_media().cloned() else {
            cx.notify();
            return;
        };
        self.transform_still_path = self.image_source_preview(&media);
        if self.img_decoded.is_none() {
            if let Some(src) = self.image_source_preview(&media) {
                self.spawn_decode_image_preview(src, media.path.clone(), cx);
            }
        }
        self.render_image_transform_preview(cx);
        cx.notify();
    }

    /// Real-time in-memory BGRA warp for interactive Straighten / Rotate / Flip:
    /// produces a synchronous `RenderImage` immediately (zero FFmpeg, zero black
    /// flash) and schedules a crisp 1200px bilinear settle render 80ms later.
    pub fn render_image_transform_preview(&mut self, cx: &mut Context<Self>) {
        let Some(ref decoded) = self.img_decoded else {
            return;
        };
        let params = super::image_transform::TransformWarpParams {
            rotate_deg: self.img_tf_anim_rotate,
            flip_x: self.img_tf_anim_flip_x,
            flip_y: self.img_tf_anim_flip_y,
            straighten_deg: self.image_config.straighten as f32,
            crop: None,
            bilinear: false,
        };
        let rendered = super::image_transform::warp_bgra_to_render(&decoded.work_bgra, params);
        self.set_img_tf_render(Some(rendered), cx);
        self.schedule_image_transform_settle(cx);
    }

    /// Debounced crisp 1200px bilinear render of both the Transform Editor
    /// canvas and the cropped Edited preview.
    fn schedule_image_transform_settle(&mut self, cx: &mut Context<Self>) {
        self.img_tf_settle_gen = self.img_tf_settle_gen.wrapping_add(1);
        let gen = self.img_tf_settle_gen;
        let Some(full_bgra) = self.img_decoded.as_ref().map(|d| d.full_bgra.clone()) else {
            return;
        };
        let target_rot = self.image_config.rotate_deg as f32;
        let target_fx = if self.image_config.flip_h { -1.0 } else { 1.0 };
        let target_fy = if self.image_config.flip_v { -1.0 } else { 1.0 };
        let straighten = self.image_config.straighten as f32;
        let crop = self.image_config.crop;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let still_current = this
                .update(cx, |app, _cx| app.img_tf_settle_gen == gen)
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let (tf_img, edited_img) = bg
                .spawn(async move {
                    let tf = super::image_transform::warp_bgra_to_render(
                        &full_bgra,
                        super::image_transform::TransformWarpParams {
                            rotate_deg: target_rot,
                            flip_x: target_fx,
                            flip_y: target_fy,
                            straighten_deg: straighten,
                            crop: None,
                            bilinear: true,
                        },
                    );
                    let edited = super::image_transform::warp_bgra_to_render(
                        &full_bgra,
                        super::image_transform::TransformWarpParams {
                            rotate_deg: target_rot,
                            flip_x: target_fx,
                            flip_y: target_fy,
                            straighten_deg: straighten,
                            crop,
                            bilinear: true,
                        },
                    );
                    (tf, edited)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.img_tf_settle_gen == gen {
                    app.set_img_tf_render(Some(tf_img), cx);
                    app.set_img_edited_render(Some(edited_img), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Persist the settled cropped/transformed image to a cached PNG on disk
    /// (`transform_render_path`) and drop all in-memory BGRA/`RenderImage` buffers
    /// so resting "Show edits" and compression progress render 100% from disk.
    pub(crate) fn commit_image_transform_to_file_and_release(&mut self, cx: &mut Context<Self>) {
        let has_tf = self.image_config.enable_transform && self.image_config.has_transform_preview();
        let Some(media) = self.active_single_media().cloned() else {
            self.clear_all_img_renders(cx);
            return;
        };
        if !has_tf {
            if let Some(old) = self.transform_render_path.take() {
                let _ = std::fs::remove_file(old);
            }
            self.clear_all_img_renders(cx);
            return;
        }
        let Some(full_bgra) = self.img_decoded.as_ref().map(|d| d.full_bgra.clone()) else {
            self.clear_all_img_renders(cx);
            return;
        };
        let params = super::image_transform::TransformWarpParams {
            rotate_deg: self.image_config.rotate_deg as f32,
            flip_x: if self.image_config.flip_h { -1.0 } else { 1.0 },
            flip_y: if self.image_config.flip_v { -1.0 } else { 1.0 },
            straighten_deg: self.image_config.straighten as f32,
            crop: self.image_config.crop,
            bilinear: true,
        };
        // Keep a brief edited RenderImage for the ~20ms PNG write, then drop all buffers.
        self.refresh_image_edited_preview(cx);
        let expected_path = media.path.clone();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let Some(out_path) = crate::core::paths::app_cache_dir()
            .map(|d| d.join("image-preview").join(format!("edited-{stamp}.png")))
        else {
            self.clear_all_img_renders(cx);
            return;
        };
        let out_bg = out_path.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let ok = bg
                .spawn(async move {
                    super::image_transform::save_warped_bgra_as_png(&full_bgra, params, &out_bg)
                        .is_ok()
                        && out_bg.exists()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let same = app
                    .active_single_media()
                    .map(|m| m.path == expected_path)
                    .unwrap_or(false);
                if same && ok {
                    if let Some(old) = app.transform_render_path.replace(out_path) {
                        let _ = std::fs::remove_file(old);
                    }
                } else if !ok {
                    let _ = std::fs::remove_file(&out_path);
                }
                // Release all in-memory BGRA/RenderImage buffers if not back in Transform edit.
                if !app.transform_edit_mode {
                    app.clear_all_img_renders(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Immediately update the cropped Edited preview (`img_edited_render`)
    /// so closing Transform edit mode or finishing a crop drag shows the
    /// final cropped+transformed image with zero delay.
    pub(crate) fn refresh_image_edited_preview(&mut self, cx: &mut Context<Self>) {
        let Some(ref decoded) = self.img_decoded else {
            return;
        };
        let params = super::image_transform::TransformWarpParams {
            rotate_deg: self.image_config.rotate_deg as f32,
            flip_x: if self.image_config.flip_h { -1.0 } else { 1.0 },
            flip_y: if self.image_config.flip_v { -1.0 } else { 1.0 },
            straighten_deg: self.image_config.straighten as f32,
            crop: self.image_config.crop,
            bilinear: false,
        };
        let rendered = super::image_transform::warp_bgra_to_render(&decoded.work_bgra, params);
        self.set_img_edited_render(Some(rendered), cx);
        self.schedule_image_transform_settle(cx);
    }

    /// Smoothly spring-animate Rotate 90° (`delta_rot_deg`), Flip H, and Flip V
    /// toward the current `image_config` targets, warping `work_bgra` each frame
    /// and settling to crisp 1200px bilinear on completion.
    pub(crate) fn animate_image_transform_spring(
        &mut self,
        target_rot_delta: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(work_bgra) = self.img_decoded.as_ref().map(|d| d.work_bgra.clone()) else {
            return;
        };
        self.img_tf_anim_gen = self.img_tf_anim_gen.wrapping_add(1);
        let gen = self.img_tf_anim_gen;
        let target_rot = self.img_tf_anim_rotate + target_rot_delta;
        let target_fx = if self.image_config.flip_h { -1.0 } else { 1.0 };
        let target_fy = if self.image_config.flip_v { -1.0 } else { 1.0 };
        let start_rot = self.img_tf_anim_rotate;
        let start_fx = self.img_tf_anim_flip_x;
        let start_fy = self.img_tf_anim_flip_y;

        cx.spawn(async move |this, cx| {
            let spring_cfg = crate::ui::motion::SPRING_SNAPPY;
            let mut s_rot = gpui_kit::SpringState {
                position: start_rot,
                velocity: 0.0,
            };
            let mut s_fx = gpui_kit::SpringState {
                position: start_fx,
                velocity: 0.0,
            };
            let mut s_fy = gpui_kit::SpringState {
                position: start_fy,
                velocity: 0.0,
            };
            let mut last = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let now = std::time::Instant::now();
                let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.05);
                last = now;
                s_rot = spring_cfg.step(s_rot, target_rot, dt);
                s_fx = spring_cfg.step(s_fx, target_fx, dt);
                s_fy = spring_cfg.step(s_fy, target_fy, dt);
                let done = spring_cfg.is_settled(s_rot, target_rot, 0.15)
                    && spring_cfg.is_settled(s_fx, target_fx, 0.004)
                    && spring_cfg.is_settled(s_fy, target_fy, 0.004);
                let cur_rot = if done { target_rot } else { s_rot.position };
                let cur_fx = if done { target_fx } else { s_fx.position };
                let cur_fy = if done { target_fy } else { s_fy.position };

                let alive = this
                    .update(cx, |app, cx| {
                        if app.img_tf_anim_gen != gen {
                            return false;
                        }
                        app.img_tf_anim_rotate = if done {
                            app.image_config.rotate_deg as f32
                        } else {
                            cur_rot
                        };
                        app.img_tf_anim_flip_x = cur_fx;
                        app.img_tf_anim_flip_y = cur_fy;
                        let rendered = super::image_transform::warp_bgra_to_render(
                            &work_bgra,
                            super::image_transform::TransformWarpParams {
                                rotate_deg: cur_rot,
                                flip_x: cur_fx,
                                flip_y: cur_fy,
                                straighten_deg: app.image_config.straighten as f32,
                                crop: None,
                                bilinear: false,
                            },
                        );
                        app.set_img_tf_render(Some(rendered), cx);
                        if done {
                            app.schedule_image_transform_settle(cx);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if done || !alive {
                    break;
                }
            }
        })
        .detach();
    }

    // -- Compression (core batch engine, 1-item image batch) --

    pub fn start_image_compression(&mut self, cx: &mut Context<Self>) {
        if let Some(media) = self.active_single_media().cloned() {
            if self.image_config.mode == "targetSize"
                && !self.image_config.supports_target_size(&media.extension)
            {
                crate::ui::toast::error(
                    cx,
                    t_or(
                        "targetSize.notForSvgOrGif",
                        "Target size is not supported for SVG or GIF images.",
                    ),
                );
                return;
            }
            if super::is_very_large_image(&media)
                && !super::load_domain_settings().allow_large_images
            {
                let dims = (media.width.unwrap_or(0), media.height.unwrap_or(0));
                self.large_image_confirm = Some(super::LargeImageConfirmState {
                    is_batch: false,
                    count: 1,
                    max_dims: dims,
                    allow_always: false,
                });
                cx.notify();
                return;
            }
        }
        self.start_image_compression_confirmed(cx);
    }

    pub(crate) fn start_image_compression_confirmed(&mut self, cx: &mut Context<Self>) {
        // Exit any open editor overlays (Transform, Watermark) without toggling
        // off the underlying enabled settings, and ensure `img_edited_render` is
        // fresh for the progress screen.
        if self.transform_edit_mode {
            self.exit_transform_edit(cx);
        }
        self.watermark_edit_mode = false;
        self.watermark_drag = None;

        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let cfg = self.image_config.clone();
        let domain = super::load_domain_settings();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        self.is_compressing = true;
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.compression_output = None;
        self.image_output_preview_path = None;
        self.image_output_preview_loading = false;
        self.output_dims = None;
        self.image_compare = false;
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        self.cancel_flag = Some(cancel.clone());
        self.compression_batch_id = Some(media.id.clone());
        cx.notify();

        // Poll/ease progress (same loop as video).
        let prog_read = progress_bits.clone();
        let cancel_poll = cancel.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let p = f32::from_bits(prog_read.load(Ordering::Relaxed));
                let keep_going = this
                    .update(cx, |app, cx| {
                        if !app.is_compressing {
                            return false;
                        }
                        let mut changed = false;
                        if (app.compression_progress - p).abs() > 0.002 {
                            app.compression_progress = p;
                            changed = true;
                        }
                        let d = app.display_progress;
                        let nd = if (p - d).abs() < 0.003 {
                            p
                        } else {
                            d + (p - d) * 0.18
                        };
                        if (nd - d).abs() > 0.0015 {
                            app.display_progress = nd;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going || cancel_poll.load(Ordering::SeqCst) {
                    break;
                }
            }
        })
        .detach();

        let prog_write = progress_bits.clone();
        let dr_info = self.image_dr_info.clone();
        cx.spawn(async move |this, cx| {
            let media_bg = media.clone();
            let cfg_bg = cfg.clone();
            let domain_bg = domain.clone();
            let app_handle = crate::core::host::AppHandle::new();
            let domain_cfg = cfg_bg.to_domain_config(&media_bg, dr_info.as_ref());
            let out_ext = domain_cfg.convert_to_extension.clone();
            let mut rx = crate::core::host::subscribe_events();
            let prog_fwd = prog_write.clone();
            let media_id_fwd = media_bg.id.clone();
            let forwarder = crate::core::host::spawn(async move {
                while let Ok(evt) = rx.recv().await {
                    if evt.name
                        != crate::core::domain::CustomEvents::BatchImageCompressionProgress
                            .as_ref()
                    {
                        continue;
                    }
                    let Ok(batch_prog) = serde_json::from_value::<
                        crate::core::domain::BatchImageCompressionProgress,
                    >(evt.payload.clone()) else {
                        continue;
                    };
                    if batch_prog.image_progress.image_id == media_id_fwd {
                        let p = batch_prog.image_progress.progress.clamp(0.0, 1.0);
                        prog_fwd.store(p.to_bits(), Ordering::Relaxed);
                    }
                }
            });
            let (tx, rx_res) = tokio::sync::oneshot::channel();
            let app2 = app_handle.clone();
            let media2 = media_bg.clone();
            let _encode_task = crate::core::host::spawn(async move {
                let items = vec![crate::core::domain::MediaItemConfig {
                    video_config: None,
                    image_config: Some(domain_cfg),
                    document_config: None,
                }];
                let res: Result<super::CompressionOutput, String> =
                    match crate::core::batch::compress_media_batch(
                        app2.clone(),
                        media2.id.clone(),
                        items,
                    )
                    .await
                    {
                        Ok(batch_result) => {
                            match batch_result.results.get(&media2.id) {
                                Some(crate::core::domain::MediaCompressionResult::Image(
                                    result,
                                )) => {
                                    let size = std::fs::metadata(&result.file_path)
                                        .map(|m| m.len())
                                        .unwrap_or(0);
                                    let missed_ts = cfg_bg.mode == "targetSize"
                                        && size > (cfg_bg.target_size_kb * 1_000.0) as u64;
                                    Ok(super::CompressionOutput {
                                        temp_path: PathBuf::from(&result.file_path),
                                        output_size_bytes: size,
                                        extension: out_ext.clone(),
                                        saved_path: None,
                                        clips: Vec::new(),
                                        target_size_not_reached: missed_ts,
                                        output_options: Vec::new(),
                                        target_size_bytes: None,
                                        preview_option: None,
                                    })
                                }
                                Some(_) => {
                                    Err("Unexpected compression result type.".to_string())
                                }
                                None => Err("Compression produced no output.".to_string()),
                            }
                        }
                        Err(e) => Err(e),
                    };
                let _ = tx.send(res);
            });
            let res: Result<super::CompressionOutput, String> = rx_res
                .await
                .unwrap_or_else(|_| Err("Compression task ended unexpectedly".to_string()));
            forwarder.abort();

            let _ = this.update(cx, |app, cx| {
                app.is_compressing = false;
                app.cancel_flag = None;
                app.compression_batch_id = None;
                match res {
                    Ok(mut out) => {
                        app.compression_progress = 1.0;
                        let presets_store = app.settings_state.read(cx).presets_store.clone();
                        let eff = crate::core::video_compress::resolve_effective_save_config(
                            &domain_bg,
                            &presets_store,
                            &app.image_preset_applied_id,
                        );
                        let is_larger = out.output_size_bytes > media.size_bytes;
                        let pasted_same_folder = eff.save_location == super::SaveLocation::SameFolder
                            && crate::core::video_compress::is_in_app_data_dir(&media.path);
                        let auto_save_location_ok =
                            eff.save_location != super::SaveLocation::Ask && !pasted_same_folder;
                        let should_auto_save =
                            auto_save_location_ok && (!is_larger || eff.save_larger_outputs);
                        if auto_save_location_ok && is_larger && !eff.save_larger_outputs {
                            crate::ui::toast::info(
                                cx,
                                t_or(
                                    "save.largerSkipped_one",
                                    "Output was larger than the original, so it wasn't saved automatically.",
                                ),
                            );
                        }
                        if should_auto_save {
                            let target_dir = match eff.save_location {
                                super::SaveLocation::FixedFolder => eff
                                    .save_folder
                                    .as_deref()
                                    .map(PathBuf::from)
                                    .filter(|p| p.is_dir())
                                    .or_else(|| media.path.parent().map(PathBuf::from)),
                                _ => media.path.parent().map(PathBuf::from),
                            };
                            if let Some(dir) = target_dir {
                                let stem = super::render_output_stem(
                                    &media.path,
                                    &eff.file_name_template,
                                    &cfg_bg.preset_name,
                                );
                                let replace_orig = if eff.replace_original {
                                    Some(media.path.as_path())
                                } else {
                                    None
                                };
                                let dest = if replace_orig.is_some()
                                    && dir == media.path.parent().unwrap_or_else(|| std::path::Path::new(""))
                                    && media.path.file_stem().and_then(|s| s.to_str()) == Some(stem.as_str())
                                    && media.path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case(&out.extension)).unwrap_or(false)
                                {
                                    media.path.clone()
                                } else {
                                    super::available_output_path(&dir, &stem, &out.extension)
                                };
                                if crate::core::video_compress::move_output_file_with_replace(
                                    &out.temp_path,
                                    &dest,
                                    replace_orig,
                                )
                                .is_ok()
                                {
                                    out.saved_path = Some(dest);
                                }
                            }
                        }
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|m| m.as_millis() as i64)
                            .unwrap_or(0);
                        let history_id = format!("hist-{now_ms}");
                        app.last_history_id = Some(history_id.clone());
                        let entry = crate::core::history::HistoryEntry {
                            id: history_id,
                            completed_at: now_ms,
                            media_type: "image".to_string(),
                            source: "main".to_string(),
                            watch_folder_name: None,
                            group_id: None,
                            folder_name: None,
                            relative_dir: media.relative_dir.clone(),
                            original_path: media.path.to_string_lossy().to_string(),
                            original_size: Some(media.size_bytes),
                            output_path: out
                                .saved_path
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string()),
                            output_size: Some(out.output_size_bytes),
                            preset_name: Some(cfg_bg.preset_name.clone()),
                            contract: Some(
                                crate::core::contract::translate::preset_to_contract(
                                    &app.current_contract_preset(cx),
                                ),
                            ),
                        };
                        if let Ok(updated) = crate::core::history::append_history(entry) {
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = Arc::new(updated);
                                cx.notify();
                            });
                        }
                        if domain_bg.copy_output_to_clipboard {
                            let clip_paths =
                                crate::core::video_compress::output_files_for_clipboard(&out);
                            Self::copy_paths_to_clipboard(&clip_paths, cx);
                        }
                        app.compression_output = Some(out);
                        app.reset_info_state();
                        app.reset_image_info_state();
                        app.info_path = app.compression_output.as_ref().map(|o| {
                            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
                        });
                        if domain_bg.play_completion_sound {
                            crate::sys::sound::play_completion_sound();
                        }
                        app.display_progress = 1.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen =
                            app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        // Probe the output for the preview box; SVG
                        // outputs are rasterized for display.
                        if let Some(ref o) = app.compression_output {
                            let out_path = o
                                .saved_path
                                .clone()
                                .unwrap_or_else(|| o.temp_path.clone());
                            let src_path = media.path.clone();
                            let out_ext2 = o.extension.clone();
                            app.image_output_preview_loading = true;
                            cx.spawn(async move |this, cx| {
                                let probed = crate::core::host::spawn(async move {
                                    let dims = crate::core::probe::probe_media(
                                        out_path.clone(),
                                        None,
                                    )
                                    .ok()
                                    .and_then(|p| match (p.width, p.height) {
                                        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                                        _ => None,
                                    })
                                    .or_else(|| {
                                        if out_ext2.eq_ignore_ascii_case("svg") {
                                            crate::sys::fs::get_svg_dimension(
                                                &out_path.to_string_lossy(),
                                            )
                                            .ok()
                                            .filter(|(w, h)| *w > 0 && *h > 0)
                                        } else {
                                            None
                                        }
                                    });
                                    let out_size = std::fs::metadata(&out_path)
                                        .map(|m| m.len())
                                        .unwrap_or(0);
                                    let preview = if needs_capped_preview(&out_ext2, dims, out_size) {
                                        prepare_capped_preview_file(&out_path, &out_ext2, dims, out_size).await
                                    } else {
                                        None
                                    };
                                    (dims, preview)
                                })
                                .await;
                                let _ = this.update(cx, |app, cx| {
                                    let still_same = app
                                        .media
                                        .first()
                                        .map(|m| m.path == src_path)
                                        .unwrap_or(false);
                                    if still_same {
                                        app.image_output_preview_loading = false;
                                        if let Ok(probed) = &probed {
                                            if let (Some((w, h)), _) = probed {
                                                app.output_dims = Some((*w, *h));
                                            }
                                            if let (_, Some(pp)) = probed {
                                                app.image_output_preview_path = Some(pp.clone());
                                            }
                                        }
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                    }
                    Err(err) => {
                        app.compression_progress = 0.0;
                        app.display_progress = 0.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen =
                            app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        if !err.contains("cancelled") {
                            crate::ui::toast::error(cx, err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn update_image_compare(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        let (bx, _by, bw, _bh) = self.transform_box_cell.get();
        if bw > 1.0 {
            self.image_compare_frac = ((pos.0 - bx) / bw).clamp(0.0, 1.0);
            cx.notify();
        }
    }

    // -- Screen --

    pub fn render_image_screen(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let success_fg = tokens.success_flat_text();
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let app: Entity<CompressoApp> = cx.entity();
        let cfg = &self.image_config;
        let is_compressing = self.is_compressing;
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.image_preview_loading;
        // Post-compression the header describes the OUTPUT file:
        // folder button reveals it, ext/dims tokens show its values.
        let output_path = self.compression_output.as_ref().map(|o| {
            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
        });
        let reveal_path = output_path.clone().unwrap_or_else(|| media.path.clone());
        let display_ext = output_path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| media.extension.clone());

        let size_text = if let Some(ref out) = self.compression_output {
            let pct = if media.size_bytes > 0 {
                let diff = media.size_bytes as f64 - out.output_size_bytes as f64;
                let p = (diff / media.size_bytes as f64) * 100.0;
                if p >= 0.0 {
                    format!(" (-{p:.0}%)")
                } else {
                    format!(" (+{:.0}%)", -p)
                }
            } else {
                String::new()
            };
            format!(
                "{} → {}{}",
                format_bytes(media.size_bytes),
                format_bytes(out.output_size_bytes),
                pct
            )
        } else {
            format_bytes(media.size_bytes)
        };
        let size_col = self.compression_output.as_ref().map(|out| {
            if out.output_size_bytes <= media.size_bytes {
                success_fg
            } else {
                tokens.danger_flat_text()
            }
        });
        let dims_text = match self.output_dims.or(match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        }) {
            Some((w, h)) => format!("{w} × {h}"),
            _ => "—".to_string(),
        };
        let meta_value = |tip_id: &'static str,
                          label: &'static str,
                          value: String,
                          value_color: Option<gpui_kit::Hsla>| {
            Tooltip::new(
                tip_id,
                format!("{label}: {value}"),
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(value_color.unwrap_or(fg))
                    .child(value),
            )
        };
        let show_details = viewport.0 >= 1150.0;
        let header_meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .ml(px(if show_details { 2.0 } else { 0.0 }))
            .when(show_details, |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value("img-meta-size-tip", "Size", size_text.clone(), size_col))
                    .when(
                        self.compression_output
                            .as_ref()
                            .is_some_and(|o| o.target_size_not_reached),
                        |d| {
                            d.child(Tooltip::new(
                                "img-missed-ts-tip",
                                t_or(
                                    "targetSize.notReached",
                                    "Could not reach the target size",
                                ),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            ))
                        },
                    )
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "img-meta-ext-tip",
                        "Extension",
                        display_ext.clone(),
                        None,
                    ))
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "img-meta-dimensions-tip",
                        "Dimensions",
                        dims_text,
                        None,
                    ))
                    .child(div().h(px(16.0)).child(Divider::vertical()))
            })
            // Small widths hide the details, but after compression the
            // before→after size comparison always stays visible.
            .when(!show_details && self.compression_output.is_some(), |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "img-meta-size-tip",
                        "Size",
                        size_text.clone(),
                        size_col,
                    ))
                    .when(
                        self.compression_output
                            .as_ref()
                            .is_some_and(|o| o.target_size_not_reached),
                        |d| {
                            d.child(Tooltip::new(
                                "img-missed-ts-tip",
                                t_or(
                                    "targetSize.notReached",
                                    "Could not reach the target size",
                                ),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            ))
                        },
                    )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Tooltip::new(
                            "img-reveal-tip",
                            t_or("common.showInFileManager", "Show in File Explorer"),
                            Button::new("img-reveal-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(16.0)
                                        .color(muted),
                                )
                                .on_click(move |_ev, _w, cx| {
                                    if let Err(err) =
                                        reveal_in_file_manager(&reveal_path)
                                    {
                                        crate::ui::toast::error(cx, err);
                                    }
                                }),
                        ),
                    )
                    .child(
                        Tooltip::new(
                            "img-full-info-tip",
                            "View Full Info",
                            Button::new("img-full-info-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::Info)
                                        .size(16.0)
                                        .color(muted),
                                )
                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.open_full_info(cx);
                                })),
                        ),
                    )
                    .when(
                        self.batch.selected_media_index.is_none()
                            && self.compression_output.is_none(),
                        |d| {
                            d.child(Tooltip::new(
                                "img-add-more-tip",
                                t_or(
                                    "batch.addMoreTooltip",
                                    "Add more media. You can also drop or paste files.",
                                ),
                                Button::new("img-add-more-btn")
                                    .variant(ButtonVariant::Light)
                                    .icon_only()
                                    .disabled(is_compressing)
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::AddMedia)
                                            .size(16.0)
                                            .color(muted),
                                    )
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.pick_media(cx);
                                    })),
                            ))
                        },
                    ),
            );

        let display_name = match &self.compression_output {
            Some(out) => out
                .saved_path
                .as_ref()
                .or(Some(&out.temp_path))
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| media.file_name.clone()),
            None => media.file_name.clone(),
        };
        let editing = self.transform_edit_mode && cfg.enable_transform;
        let has_transform_preview = cfg.has_transform_preview();
        let has_watermark_preview = cfg
            .watermark
            .as_ref()
            .is_some_and(|w| w.image_path.as_deref().is_some_and(|p| !p.is_empty()));
        let has_edits_preview = has_transform_preview || has_watermark_preview;
        let a_compare = app.clone();
        let a_edits = app.clone();
        let mut header_right = div().flex().flex_row().items_center().gap(px(12.0));
        if self.compression_output.is_some() && !editing {
            header_right = header_right.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Switch::new("img-compare-switch")
                            .size(crate::ui::SwitchSize::Xs)
                            .checked(self.image_compare)
                            .disabled(self.image_output_preview_loading)
                            .on_change(move |v, _w, cx| {
                                a_compare.update(cx, |this, cx| {
                                    this.image_compare = v;
                                    let mut ui = crate::core::settings::load_ui_preferences();
                                    ui.compare_output = v;
                                    let _ = crate::core::settings::save_ui_preferences(&ui);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child(t_or("preview.compare", "Compare")),
                    ),
            );
        }
        if has_edits_preview && self.compression_output.is_none() && !editing {
            header_right = header_right.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Switch::new("img-show-edits-switch")
                            .size(crate::ui::SwitchSize::Xs)
                            .checked(!self.image_show_original)
                            .on_change(move |v, _w, cx| {
                                a_edits.update(cx, |this, cx| {
                                    this.image_show_original = !v;
                                    let mut ui = crate::core::settings::load_ui_preferences();
                                    ui.show_edits = v;
                                    let _ = crate::core::settings::save_ui_preferences(&ui);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child(t_or("preview.showEdits", "Show edits")),
                    ),
            );
        }
        if self.batch.selected_media_index.is_some() && !editing {
            header_right = header_right.child(self.render_customize_batch_actions(cx));
        }

        let left_header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            // Bottom room so button glass shadows aren't clipped by
            // the collapsing header wrapper's overflow_hidden edge.
            .pb(px(6.0))
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(if show_details { 8.0 } else { 4.0 }))
                    .min_w(px(0.0))
                    .when(self.batch.selected_media_index.is_none(), |d| {
                        d.child(
                            Tooltip::new(
                                "img-exit-tip",
                                "Close",
                                Button::new("img-exit-btn")
                                    .variant(ButtonVariant::Light)
                                    .icon_only()
                                    .disabled(
                                        is_compressing
                                            || self.is_loading_media
                                            || self.image_preview_loading,
                                    )
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::Cross)
                                            .size(16.0)
                                            .color(fg),
                                    )
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.request_exit_media(cx);
                                    })),
                            ),
                        )
                    })
                    .child(
                        Tooltip::new(
                            "img-filename-tip",
                                format!("File Name: {display_name}"),
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .max_w(px(if show_details { 260.0 } else { 170.0 }))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(super::video_screen::middle_truncate(
                                        &display_name,
                                        if show_details { 32 } else { 22 },
                                    )),
                            ),
                    )
                    .child(header_meta),
            )
            .child(header_right);

        // Preview sizing (aspect-fitted into the measured area).
        let (area_w, area_h) = self.preview_area_cell.get();
        let (max_w, max_h) = if area_w > 1.0 && area_h > 1.0 {
            (area_w, area_h)
        } else {
            (
                (viewport.0 - 466.0).max(200.0),
                (viewport.1 - 250.0).max(200.0),
            )
        };
        let source_preview = self.image_source_preview(media);
        let output_path = self.compression_output.as_ref().map(|out| {
            out.saved_path
                .clone()
                .unwrap_or_else(|| out.temp_path.clone())
        });
        let edited_preview = if cfg.enable_transform && has_transform_preview {
            self.transform_render_path
                .clone()
                .or_else(|| self.transform_still_path.clone())
        } else {
            None
        };
        let out_needs_capped = self.compression_output.as_ref().is_some_and(|out| {
            let ext = out.extension.as_str();
            needs_capped_preview(ext, self.output_dims, out.output_size_bytes)
        });
        let shown_path: Option<PathBuf> = if let Some(ref op) = output_path {
            if out_needs_capped {
                self.image_output_preview_path.clone()
            } else {
                Some(op.clone())
            }
        } else if editing {
            None
        } else if has_transform_preview && !self.image_show_original {
            edited_preview.clone().or_else(|| source_preview.clone())
        } else {
            source_preview.clone()
        };
        let (src_w, src_h): (f32, f32) =
            if let Some((w, h)) = self.output_dims.filter(|(w, h)| *w > 0 && *h > 0) {
                (w as f32, h as f32)
            } else if cfg.enable_transform && has_transform_preview && !self.image_show_original {
            if let Some(src) = match (media.width, media.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            } {
                if let Some(crop) = cfg.crop {
                    let (cw, ch) = cfg.crop_pixel_size(src, crop);
                    (cw as f32, ch as f32)
                } else {
                    let (dw, dh) = cfg.displayed_frame_dimensions(src);
                    (dw as f32, dh as f32)
                }
            } else {
                (
                    media.width.filter(|&w| w > 0).unwrap_or(1280) as f32,
                    media.height.filter(|&h| h > 0).unwrap_or(720) as f32,
                )
            }
        } else {
            (
                media.width.filter(|&w| w > 0).unwrap_or(1280) as f32,
                media.height.filter(|&h| h > 0).unwrap_or(720) as f32,
            )
        };
        let aspect = (src_w / src_h.max(1.0)).clamp(0.05, 20.0);
        // Keep genuinely tiny icons (<128px natural size) from blowing up
        // excessively, while normal SVGs/images fill the preview area like Tauri.
        let (fit_w, fit_h) = if src_w.max(src_h) < 128.0 {
            (max_w.min(320.0), max_h.min(320.0))
        } else {
            (max_w, max_h)
        };
        let (box_w, box_h) = if fit_w / aspect <= fit_h {
            (fit_w, fit_w / aspect)
        } else {
            (fit_h * aspect, fit_h)
        };

        if self.crop_drag.is_some() {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                app_move.update(cx, |this, cx| this.crop_drag_move(pos, cx));
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| this.crop_drag_end(cx));
            });
        }
        if self.image_compare_drag {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                app_move.update(cx, |this, cx| this.update_image_compare(pos, cx));
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| {
                    this.image_compare_drag = false;
                    cx.notify();
                });
            });
        }

        let preview_box: AnyElement = if self.is_compressing {
            let mut comp_box = div()
                .relative()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(10, 10, 12));
            let progress_file = if has_transform_preview && !self.image_show_original {
                edited_preview.clone().or_else(|| source_preview.clone())
            } else {
                source_preview.clone()
            };
            let progress_render = if has_transform_preview && self.img_edited_render.is_some() {
                self.img_edited_render.clone()
            } else {
                None
            };
            if let Some(render_img) = progress_render {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(
                            Image::render_image(render_img)
                                .w(box_w)
                                .h(box_h)
                                .object_fit(ImageFit::Contain)
                                .radius(ImageRadius::Md),
                        ),
                );
            } else if let Some(ref path) = progress_file {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(
                            Image::file(path.clone())
                                .w(box_w)
                                .h(box_h)
                                .object_fit(ImageFit::Contain)
                                .radius(ImageRadius::Md),
                        ),
                );
            }
            comp_box = comp_box
                .child(div().absolute().inset_0().bg(rgba(0, 0, 0, 0.45)))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.0))
                        .child(
                            // XL HeroUI spinner: image compression has no
                            // progress % (indeterminate throughout).
                            crate::ui::HeroSpinner::new("img-compress-hero").size_px(96.0),
                        ),
                );
            comp_box.into_any_element()
        } else if editing {
            self.render_image_transform_canvas(media, (max_w, max_h), cx)
        } else if self.compression_output.is_some() && self.image_compare {
            // Before/after compare slider: original left, output right.
            let frac = self.image_compare_frac.clamp(0.0, 1.0);
            let cell = self.transform_box_cell.clone();
            let mut frame = div()
                .id("img-compare-box")
                .relative()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(10, 10, 12))
                .cursor_col_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                        let pos =
                            (f32::from(ev.position.x), f32::from(ev.position.y));
                        this.image_compare_drag = true;
                        this.update_image_compare(pos, cx);
                    }),
                );
            if let Some(ref path) = source_preview {
                frame = frame.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(
                            Image::file(path.clone())
                                .w(box_w)
                                .h(box_h)
                                .object_fit(ImageFit::Contain)
                                .radius(ImageRadius::Md),
                        ),
                );
            }
            if let Some(ref path) = shown_path {
                let right_w = box_w * (1.0 - frac);
                frame = frame.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .h(px(box_h))
                        .w(px(right_w.max(0.0)))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .right_0()
                                .top_0()
                                .child(
                                    Image::file(path.clone())
                                        .w(box_w)
                                        .h(box_h)
                                        .object_fit(ImageFit::Contain)
                                        .radius(ImageRadius::Md),
                                ),
                        ),
                );
            }
            let handle_x = box_w * frac;
            frame = frame
                .child(
                    div()
                        .absolute()
                        .left(px((handle_x - 1.0).max(0.0)))
                        .top_0()
                        .w(px(2.0))
                        .h(px(box_h))
                        .bg(rgb(255, 255, 255)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((handle_x - 14.0).max(0.0)))
                        .top(px(((box_h - 28.0) / 2.0).max(0.0)))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(999.0))
                        .bg(rgba(0, 0, 0, 0.55))
                        .border_1()
                        .border_color(rgba(255, 255, 255, 0.8))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            CompressoIcon::new(CompressoIconName::DragHorizontal)
                                .size(16.0)
                                .color(rgb(255, 255, 255)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(8.0))
                        .bottom(px(8.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(rgba(0, 0, 0, 0.5))
                        .text_size(px(10.5))
                        .text_color(rgba(255, 255, 255, 0.92))
                        .child(t_or("compare.input", "Input")),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(8.0))
                        .bottom(px(8.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(rgba(0, 0, 0, 0.5))
                        .text_size(px(10.5))
                        .text_color(rgba(255, 255, 255, 0.92))
                        .child(t_or("compare.output", "Output")),
                )
                .child(
                    canvas(
                        move |b, _w, _cx| {
                            cell.set((
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                            ));
                            b
                        },
                        |_b, _p, _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            frame.into_any_element()
        } else if output_path.is_none()
            && has_transform_preview
            && !self.image_show_original
            && self.img_edited_render.is_some()
        {
            let img_editing = self.transform_edit_mode || self.watermark_edit_mode;
            let edited = self.img_edited_render.clone().unwrap();
            div()
                .w(px(box_w))
                .h(px(box_h))
                .child(
                    Image::render_image(edited)
                        .w(box_w)
                        .h(box_h)
                        .object_fit(ImageFit::Contain)
                        .radius(if img_editing {
                            ImageRadius::None
                        } else {
                            ImageRadius::Md
                        }),
                )
                .into_any_element()
        } else if output_path.is_none() && self.img_decoded.is_some() {
            let img_editing = self.transform_edit_mode || self.watermark_edit_mode;
            let src_img = self.img_decoded.as_ref().unwrap().full_render.clone();
            div()
                .w(px(box_w))
                .h(px(box_h))
                .child(
                    Image::render_image(src_img)
                        .w(box_w)
                        .h(box_h)
                        .object_fit(ImageFit::Contain)
                        .radius(if img_editing {
                            ImageRadius::None
                        } else {
                            ImageRadius::Md
                        }),
                )
                .into_any_element()
        } else if let Some(ref path) = shown_path {
            let img_editing = self.transform_edit_mode || self.watermark_edit_mode;
            div()
                .w(px(box_w))
                .h(px(box_h))
                .child(
                    Image::file(path.clone())
                        .w(box_w)
                        .h(box_h)
                        .object_fit(ImageFit::Contain)
                        .radius(if img_editing {
                            ImageRadius::None
                        } else {
                            ImageRadius::Md
                        }),
                )
                .into_any_element()
        } else {
            let is_decoding_preview = if output_path.is_some() {
                self.image_output_preview_loading
            } else {
                self.image_preview_loading
            };
            if is_decoding_preview {
                div()
                    .w(px(box_w))
                    .h(px(box_h))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(panel_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(HeroSpinner::new("img-preview-loading").size_px(36.0))
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .w(px(box_w))
                    .h(px(box_h))
                    .child(
                        Image::asset(crate::ui::image::DEFAULT_FALLBACK_ASSET)
                            .w(box_w)
                            .h(box_h)
                            .object_fit(ImageFit::Cover)
                            .radius(ImageRadius::Md)
                            .no_fallback(),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(999.0))
                                    .bg(rgba(0, 0, 0, 0.55))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(255, 255, 255))
                                    .child(t_or(
                                        "media.previewUnavailable",
                                        "Preview unavailable",
                                    )),
                            ),
                    )
                    .into_any_element()
            }
        };

        // Target-size-not-reached warning (Tauri parity).
        let target_warning: Option<String> = if cfg.is_target_size_mode()
            && crate::core::planning::supports_image_target_size(
                Some(&media.extension),
                Some(&cfg.resolved_extension(&media.extension)),
            ) {
                self.compression_output.as_ref().and_then(|out| {
                    let target_bytes = cfg.target_size_kb * 1000.0;
                    if (out.output_size_bytes as f64) > target_bytes {
                        let kb = cfg.target_size_kb;
                        let size_text = if kb >= 1000.0 {
                            format!("{:.1} MB", kb / 1000.0)
                        } else {
                            format!("{} KB", kb.round() as i64)
                        };
                        Some(t_fmt(
                            "targetSize.notReachedImage",
                            "This is as small as the image can be made without becoming too small. The target size was {{size}}.",
                            &[("size", &size_text)],
                        ))
                    } else {
                        None
                    }
                })
            } else {
                None
            };

        if self.watermark_drag.is_some() {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                app_move.update(cx, |this, cx| this.watermark_drag_move(pos, cx));
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| this.watermark_drag_end(cx));
            });
        }

        let preview_cell = self.preview_area_cell.clone();
        let app_for_measure = cx.entity().clone();
        let preview_measurer = canvas(
            move |b, w, cx| {
                let (pw, ph) = preview_cell.get();
                let nw = f32::from(b.size.width);
                let nh = f32::from(b.size.height);
                if (nw - pw).abs() > 0.5 || (nh - ph).abs() > 0.5 {
                    preview_cell.set((nw, nh));
                    let app_defer = app_for_measure.clone();
                    w.defer(cx, move |_w, cx| {
                        app_defer.update(cx, |_this, cx| cx.notify());
                    });
                }
                b
            },
            |_b, _pre, _w, _cx| {},
        )
        .absolute()
        .inset_0()
        .w_full()
        .h_full();

        let show_image_wm = !self.is_compressing
            && self.compression_output.is_none()
            // Never draw the watermark inside the transform editor.
            && !(self.transform_edit_mode && self.image_config.enable_transform)
            && (self.watermark_edit_mode
                || (self.image_config.enable_watermark && !self.image_show_original));
        let preview_box: AnyElement = if show_image_wm {
            match self.watermark_overlay(tokens, box_w, box_h, cx) {
                Some(overlay) => div()
                    .relative()
                    .child(preview_box)
                    .child(overlay)
                    .into_any_element(),
                None => preview_box,
            }
        } else {
            preview_box
        };

        let can_zoom = !self.is_compressing
            && !self.transform_edit_mode
            && !self.watermark_edit_mode
            && !self.image_preview_loading
            && !self.image_output_preview_loading;
        let preview_box: AnyElement = if can_zoom {
            div()
                .relative()
                .child(preview_box)
                .child(
                    div()
                        .id("img-zoom-btn")
                        .absolute()
                        .bottom(px(10.0))
                        .right(px(10.0))
                        .w(px(30.0))
                        .h(px(30.0))
                        .rounded(px(8.0))
                        .bg(rgba(0, 0, 0, 0.55))
                        .border_1()
                        .border_color(rgba(255, 255, 255, 0.14))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0, 0, 0, 0.78)))
                        .child(
                            CompressoIcon::new(CompressoIconName::Expand)
                                .size(14.0)
                                .color(rgb(255, 255, 255)),
                        )
                        .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.image_zoom_open = true;
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            preview_box
        };

        let mut preview_col = div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .overflow_hidden()
            .child(preview_measurer)
            .child(preview_box);
        if let Some(warning) = target_warning {
            preview_col = preview_col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(217, 119, 6))
                    .child(warning),
            );
        }

        let header_h_cell = window
            .use_keyed_state(
                ElementId::Name("img-left-header-nat-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(0.0_f32)),
            )
            .read(cx)
            .clone();
        let header_h_write = header_h_cell.clone();
        let measured_header = div()
            .relative()
            .w_full()
            .child(left_header)
            .child(
                canvas(
                    move |b, _w, _cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            header_h_write.set(h);
                        }
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        let show_header = !is_compressing && !editing;
        let header_h_read = header_h_cell.clone();
        let header_wrap = div()
            .w_full()
            .overflow_hidden()
            .child(measured_header)
            .with_spring(
                ElementId::Name("img-left-header-collapse".into()),
                spring_to(SPRING_GENTLE, if show_header { 1.0 } else { 0.0 }),
                move |el, val| {
                    let p = val.clamp(0.0, 1.0);
                    let nat_h = header_h_read.get();
                    let h_ref = if nat_h > 1.0 { nat_h } else { 32.0 };
                    if !show_header && p <= 0.002 {
                        el.h(px(0.0)).mb(px(0.0)).opacity(0.0).invisible()
                    } else if show_header && (p - 1.0).abs() < 0.002 {
                        el.mb(px(12.0)).opacity(1.0)
                    } else {
                        el.h(px(h_ref * p)).mb(px(12.0 * p)).opacity(p)
                    }
                },
            );

        let controls_h_cell = window
            .use_keyed_state(
                ElementId::Name("img-tf-controls-nat-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(0.0_f32)),
            )
            .read(cx)
            .clone();
        let controls_h_write = controls_h_cell.clone();
        let measured_controls = div()
            .relative()
            .w_full()
            .child(self.render_image_transform_controls(tokens, max_w, cx))
            .child(
                canvas(
                    move |b, _w, _cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            controls_h_write.set(h);
                        }
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        let controls_h_read = controls_h_cell.clone();
        let controls_wrap = div()
            .w_full()
            .overflow_hidden()
            .child(measured_controls)
            .with_spring(
                ElementId::Name("img-tf-controls-slide".into()),
                spring_to(SPRING_GENTLE, if editing { 1.0 } else { 0.0 }),
                move |el, val| {
                    let p = val.clamp(0.0, 1.0);
                    let nat_h = controls_h_read.get();
                    let h_ref = if nat_h > 1.0 { nat_h } else { 128.0 };
                    if !editing && p <= 0.002 {
                        el.h(px(0.0)).mt(px(0.0)).opacity(0.0).invisible()
                    } else if editing && (p - 1.0).abs() < 0.002 {
                        el.mt(px(12.0)).opacity(1.0)
                    } else {
                        el.h(px(h_ref * p))
                            .mt(px(12.0 * p))
                            .opacity(p)
                    }
                },
            );
        let left_panel = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .px(px(16.0))
            .py(px(18.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .child(header_wrap)
            .child(preview_col)
            .child(controls_wrap);

        // Right panel (mirrors the video screen's Output Settings).
        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new("standard", "Standard")];
            let store = &self.settings_state.read(cx).presets_store;
            for p in &store.presets {
                if p.media_type == "image" {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };
        let can_revert = self.image_preset_diverged();
        let a_preset = app.clone();
        let a_tabs = app.clone();
        let a_export = app.clone();
        let mut header_actions = div().flex().flex_row().items_center().gap(px(6.0));
        if !self.is_compressing {
            let a_export_save = a_export.clone();
            let a_export_copy = a_export.clone();
            header_actions = header_actions.child(
                crate::ui::Dropdown::new(
                    "img-export-dd",
                    Tooltip::new(
                        "img-export-tip",
                        t_or("contract.exportTooltip", "Export JSON contract"),
                        Button::new("img-export-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Light)
                            .radius(crate::ui::ButtonRadius::Full)
                            .icon_only()
                            .icon(CompressoIconName::Terminal, 18.0),
                    ),
                )
                .items(vec![
                    crate::ui::DropdownItem::new(
                        "save",
                        t_or("contract.saveFile", "Save contract as .json"),
                    )
                    .icon(CompressoIconName::Download),
                    crate::ui::DropdownItem::new(
                        "copy",
                        t_or("contract.copy", "Copy contract JSON"),
                    )
                    .icon(CompressoIconName::Copy),
                ])
                .on_action(move |key, _window, cx| {
                    let is_save: bool = key.as_ref() == "save";
                    let app_e = if is_save {
                        a_export_save.clone()
                    } else {
                        a_export_copy.clone()
                    };
                    app_e.update(cx, |this, cx| {
                        if is_save {
                            this.save_export_contract_json(cx);
                        } else {
                            this.copy_export_contract_json(cx);
                        }
                    });
                }),
            );
            if self.compression_output.is_some() {
                let replaced = self.output_replaced_original();
                let redo_tip = if replaced {
                    t_or(
                        "compression.reconfigureOriginalReplaced_one",
                        "The original was replaced, so it cannot be compressed again.",
                    )
                    .to_string()
                } else {
                    format!(
                        "{} (⌘⇧R)",
                        t_or("compression.reconfigure", "Reconfigure")
                    )
                };
                header_actions = header_actions.child(Tooltip::new(
                    "img-reconfigure-tip",
                    redo_tip,
                    Button::new("img-reconfigure-btn")
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .icon(CompressoIconName::Redo, 20.0)
                        .disabled(replaced)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.reconfigure_to_source(cx);
                        })),
                ));
            }
        }

        let right_header = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(fg)
                            .child(t_or("mediaConfig.outputSettings", "Output Settings")),
                    )
                    .child(header_actions),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_end()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                Select::new("img-preset-select", preset_options)
                                    .trigger_prefix(t_or("presets.label", "Preset:"))
                                    .selected_value(self.image_preset_applied_id.clone())
                                    .disabled(inputs_disabled)
                                    .on_change(move |v: SharedString, _w, cx| {
                                        a_preset.update(cx, |this, cx| {
                                            this.apply_image_preset(&v, cx);
                                        });
                                    }),
                            ),
                    )
                    .child({
                        let natural_w_cell = window.use_keyed_state(
                            ElementId::Name("img-preset-actions-w".into()),
                            cx,
                            |_w, _cx| Rc::new(Cell::new(0.0_f32)),
                        );
                        let w_cell = natural_w_cell.read(cx).clone();
                        let fallback_w: f32 = if self.image_preset_applied_id != "standard" {
                            114.0
                        } else {
                            76.0
                        };
                        let mut actions_row = div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .pl(px(6.0))
                            .gap(px(6.0));
                        if self.image_preset_applied_id != "standard" {
                            let upd_tip = t_fmt(
                                "presets.update",
                                "Update \"{{name}}\"",
                                &[("name", cfg.preset_name.as_str())],
                            );
                            actions_row = actions_row.child(div().flex_none().child(Tooltip::new(
                                "img-preset-update-tip",
                                upd_tip,
                                Button::new("img-preset-update")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Primary)
                                    .icon_only()
                                    .icon(CompressoIconName::Tick, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.update_image_preset(cx);
                                    })),
                            )));
                        }
                        actions_row = actions_row
                            .child(div().flex_none().child(Tooltip::new(
                                "img-preset-save-tip",
                                t_or("presets.saveAsNew", "Save as New Preset"),
                                Button::new("img-preset-save")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Primary)
                                    .icon_only()
                                    .icon(CompressoIconName::Plus, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.image_preset_save_open = true;
                                        cx.notify();
                                    })),
                            )))
                            .child(div().flex_none().child(Tooltip::new(
                                "img-preset-revert-tip",
                                t_or("presets.revert", "Revert"),
                                Button::new("img-preset-revert")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Default)
                                    .icon_only()
                                    .icon(CompressoIconName::Redo, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.revert_image_preset(cx);
                                    })),
                            )));
                        let w_write = w_cell.clone();
                        actions_row = actions_row
                            .child(
                                canvas(
                                    move |b, _w, _cx| {
                                        let w = f32::from(b.size.width);
                                        if w > 1.0 {
                                            w_write.set(w);
                                        }
                                    },
                                    |_b, (), _w, _cx| {},
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .absolute()
                            .left(px(0.0))
                            .top(px(8.0));

                        let w_read = w_cell.clone();
                        let target = if can_revert { 1.0_f32 } else { 0.0_f32 };
                        div()
                            .relative()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .child(actions_row)
                            .with_spring(
                                ElementId::Name("img-preset-actions-spring".into()),
                                spring_to(SPRING_CRISP, target),
                                move |el, val| {
                                    let nat = w_read.get();
                                    let natural_w = if nat > 1.0 { nat } else { fallback_w };
                                    if !can_revert && val <= 0.002 {
                                        return el
                                            .w(px(0.0))
                                            .h(px(32.0))
                                            .mt(px(0.0))
                                            .mb(px(0.0))
                                            .mr(px(0.0))
                                            .opacity(0.0)
                                            .invisible();
                                    }
                                    let opacity = val.clamp(0.0, 1.0);
                                    let disp_w = (natural_w * val).max(0.0);
                                    let shadow_pad = 8.0_f32;
                                    el.w(px(disp_w + shadow_pad))
                                        .h(px(32.0 + shadow_pad * 2.0))
                                        .mt(px(-shadow_pad))
                                        .mb(px(-shadow_pad))
                                        .mr(px(-shadow_pad))
                                        .opacity(opacity)
                                },
                            )
                    }),
            )
            .child(
                Tabs::new(
                    "img-settings-tabs",
                    vec![
                        TabItem::new("image", t_or("outputSettings.tabs.image", "Image")),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(self.image_settings_tab.clone())
                .on_change(move |k: SharedString, _w, cx| {
                    a_tabs.update(cx, |this, cx| {
                        this.image_settings_tab = k;
                        cx.notify();
                    });
                }),
            );

        let settings_body = match self.image_settings_tab.as_ref() {
            "others" => {
                self.render_image_others_tab(cfg, media, tokens, app.clone(), window, cx)
            }
            _ => self.render_image_main_tab(cfg, media, tokens, app.clone(), window, cx),
        };
        let bottom_actions = self.render_bottom_action_bar(tokens, window, cx);
        let right_panel = div()
            .w(px(if viewport.0 < 1050.0 { 280.0 } else { 330.0 }))
            .flex_shrink_0()
            .h_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(right_header)
            .child(
                div()
                    .id("img-settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .pr(px(2.0))
                    .child(settings_body),
            )
            .child(bottom_actions);

        let mut layout = div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .pt(px(34.0))
            .px(px(20.0))
            .pb(px(20.0))
            .flex()
            .flex_row()
            .gap(px(16.0))
            .child(left_panel)
            .child(right_panel);
        if Modal::should_mount("img-full-info-modal", self.show_full_info, window, cx) {
            layout =
                layout.child(self.render_image_info_modal(media, tokens, app.clone(), window, cx));
        }
        if Modal::should_mount("img-save-preset-modal", self.image_preset_save_open, window, cx) {
            layout = layout
                .child(self.render_image_preset_save_modal(tokens, app.clone(), window, cx));
        }
        if Modal::should_mount("img-zoom-lightbox", self.image_zoom_open, window, cx) {
            let vp = window.viewport_size();
            let lb_max_w = (f32::from(vp.width) * 0.88).max(360.0);
            let lb_max_h = (f32::from(vp.height) * 0.80).max(260.0);
            let aspect = if box_h > 1.0 { box_w / box_h } else { 1.0 };
            let (lb_w, lb_h) = if lb_max_w / aspect <= lb_max_h {
                (lb_max_w, lb_max_w / aspect)
            } else {
                (lb_max_h * aspect, lb_max_h)
            };
            let zoom_src: Option<PathBuf> = if let Some(ref out) = self.compression_output {
                self.image_output_preview_path
                    .clone()
                    .or_else(|| Some(out.temp_path.clone()))
            } else {
                self.image_preview_path
                    .clone()
                    .or_else(|| Some(media.path.clone()))
            };
            let app_close_lb = app.clone();
            let app_close_btn = app.clone();
            let zoom_body = div()
                .relative()
                .w(px(lb_w))
                .h(px(lb_h))
                .rounded(px(14.0))
                .overflow_hidden()
                .bg(rgb(12, 12, 14))
                .flex()
                .items_center()
                .justify_center()
                .when_some(zoom_src, |d, p| {
                    d.child(
                        Image::file(p)
                            .w(lb_w)
                            .h(lb_h)
                            .object_fit(ImageFit::Contain)
                            .radius(ImageRadius::None),
                    )
                })
                .child(
                    div()
                        .id("img-zoom-close-btn")
                        .absolute()
                        .top(px(12.0))
                        .right(px(12.0))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.65))
                        .border_1()
                        .border_color(rgba(255, 255, 255, 0.16))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                        .child(
                            CompressoIcon::new(CompressoIconName::Cross)
                                .size(15.0)
                                .color(rgb(255, 255, 255)),
                        )
                        .on_click(move |_ev, _w, cx| {
                            app_close_btn.update(cx, |this, cx| {
                                this.image_zoom_open = false;
                                cx.notify();
                            });
                        }),
                );
            layout = layout.child(
                Modal::new("img-zoom-lightbox", self.image_zoom_open)
                    .max_width(lb_w)
                    .raw_surface(true)
                    .priority(30)
                    .on_close(move |_w, cx| {
                        app_close_lb.update(cx, |this, cx| {
                            this.image_zoom_open = false;
                            cx.notify();
                        });
                    })
                    .child(zoom_body),
            );
        }
        layout.into_any_element()
    }

    pub(crate) fn render_image_main_tab(
        &self,
        cfg: &ImageUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.image_preview_loading;
        let svg_source = media.extension == "svg";
        // Tauri CompressionQuality: the whole card is disabled for SVGs.
        let quality_disabled = inputs_disabled || svg_source;
        let output_ext = cfg.resolved_extension(&media.extension);
        let dr_info = self
            .image_dr_info
            .as_ref()
            .filter(|i| i.supported);
        let (hdr_png_forced, hdr_jpeg) = cfg.has_hdr_output(dr_info, &output_ext);
        let effective_lossless = cfg.effective_lossless(dr_info, &output_ext);

        let a_mode = app.clone();
        let a_lossless = app.clone();
        let a_qual = app.clone();
        let a_target = app.clone();
        let a_unit = app.clone();

        // Lossless collapse (same animated pattern as the video card).
        let qual_state = window.use_keyed_state(
            ElementId::Name("img-quality-lossless-anim".into()),
            cx,
            |_w, _cx| RowAnimState {
                was_enabled: !effective_lossless,
                gen: 0,
                h: 0.0,
                natural: 0.0,
                animating: false,
            },
        );
        let qst = *qual_state.read(cx);
        let qual_expanded = !effective_lossless;
        let qual_flipped = qst.was_enabled != qual_expanded;
        let qual_natural = qst.natural;
        let qual_cur = if qst.animating {
            qst.h
        } else if qst.was_enabled {
            qual_natural
        } else {
            0.0
        };
        if qual_flipped {
            let gen = qst.gen + 1;
            let can_animate = !(qual_expanded && qual_natural <= 0.0);
            qual_state.update(cx, |st, _cx| {
                st.was_enabled = qual_expanded;
                st.gen = gen;
                st.h = qual_cur;
                st.animating = can_animate;
            });
            if can_animate {
                spawn_row_height_animator(
                    qual_state.clone(),
                    gen,
                    qual_cur,
                    if qual_expanded { qual_natural } else { 0.0 },
                    cx,
                );
            }
        }
        let qual_disp = if qual_flipped {
            qual_cur
        } else if qst.animating {
            qst.h
        } else if qual_expanded {
            qual_natural
        } else {
            0.0
        };
        let qual_gap = if qual_natural > 0.5 {
            10.0 * (qual_disp.max(0.0) / qual_natural).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let slider_body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                Slider::new("img-quality-slider")
                    .label(t_or("quality.title", "Quality"))
                    .min(1.0)
                    .max(100.0)
                    .step(1.0)
                    .ticks(false)
                    .value((cfg.quality.max(1)) as f64)
                    .disabled(quality_disabled || effective_lossless)
                    .value_text(format!("{:.0}%", cfg.quality))
                    .value_color(tokens.primary())
                    .on_change(move |v, _w, cx| {
                        a_qual.update(cx, |this, cx| {
                            let out = this
                                .image_config
                                .resolved_extension(&this.active_single_media().map(|m| m.extension.clone()).unwrap_or_default());
                            let info = this.image_dr_info.as_ref().filter(|i| i.supported);
                            if !this.image_config.effective_lossless(info, &out) {
                                this.image_config.quality =
                                    v.round().clamp(0.0, 100.0) as u16;
                                cx.notify();
                            }
                        });
                    }),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(t_or("svg.levels.low", "Low"))
                    .child(t_or("svg.levels.medium", "Medium"))
                    .child(t_or("svg.levels.high", "High")),
            );
        let qst_meas = qual_state.clone();
        let app_meas = cx.entity();
        let mut qual_body_div = div()
            .relative()
            .w_full()
            .child(slider_body)
            .child(
                canvas(
                    move |b, _w, cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            let changed = qst_meas.update(cx, |st, _cx| {
                                if (st.natural - h).abs() > 0.5 {
                                    st.natural = h;
                                    true
                                } else {
                                    false
                                }
                            });
                            if changed {
                                app_meas.update(cx, |_app, cx| {
                                    cx.notify();
                                });
                            }
                        }
                        b
                    },
                    |_b, _p, _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        if qual_disp <= 0.0 {
            qual_body_div = qual_body_div.invisible();
        }
        let mut lossless_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                Switch::new("img-lossless")
                    .checked(effective_lossless)
                    .disabled(quality_disabled || hdr_png_forced || hdr_jpeg)
                    .on_change(move |v, _w, cx| {
                        a_lossless.update(cx, |this, cx| {
                            this.image_config.lossless = v;
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(fg)
                    .child(t_or("quality.lossless", "Lossless Compression")),
            );
        if hdr_jpeg {
            lossless_row = lossless_row.child(
                InfoTooltip::new("img-lossless-info").content(t_or(
                    "dynamicRange.jpegLossy",
                    "HDR JPEG uses quality-based encoding. Choose PNG or JPEG XL for lossless output.",
                )),
            );
        }
        let quality_panel = div()
            .w_full()
            .flex()
            .flex_col()
            .child(lossless_row)
            .child(
                div()
                    .relative()
                    .w_full()
                    .mt(px(qual_gap))
                    .h(px(qual_disp.max(0.0)))
                    .overflow_hidden()
                    .child(qual_body_div),
            )
            .into_any_element();

        // Target size panel (KB/MB stepper + unsupported warning).
        let target_warning: Option<&'static str> =
            if crate::core::planning::supports_image_target_size(
                Some(&media.extension),
                Some(&output_ext),
            ) {
                None
            } else {
                Some(t_or(
                    "targetSize.notForSvgOrGif",
                    "SVGs and GIFs cannot be compressed to a size. Choose another format, or compress by quality.",
                ))
            };
        let target_supported = target_warning.is_none();
        let is_in_mb = self.image_target_in_mb;
        let unit_scale = if is_in_mb { 1000.0 } else { 1.0 };
        let target_panel = div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                StepperInput::new("img-target-kb", cfg.target_size_kb / unit_scale)
                    .disabled(inputs_disabled || !target_supported)
                    .min_value(10.0 / unit_scale)
                    .max_value(100000.0 / unit_scale)
                    .step(if is_in_mb { 0.5 } else { 50.0 })
                    .decimals(if is_in_mb { 2 } else { 0 })
                    .unit(
                        UnitSwitch::new("img-target-unit", "KB", "MB", is_in_mb)
                            .disabled(inputs_disabled || !target_supported)
                            .on_toggle(move |_w, cx| {
                                a_unit.update(cx, |this, cx| {
                                    this.image_target_in_mb = !this.image_target_in_mb;
                                    cx.notify();
                                });
                            }),
                    )
                    .on_change(move |v, _w, cx| {
                        a_target.update(cx, |this, cx| {
                            let scale = if this.image_target_in_mb { 1000.0 } else { 1.0 };
                            this.image_config.target_size_kb =
                                (v * scale).round();
                            cx.notify();
                        });
                    }),
            )
            .when(target_warning.is_some(), |d| {
                d.child(
                    div()
                        .mt(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(217, 119, 6))
                        .child(target_warning.unwrap_or_default()),
                )
            })
            .into_any_element();

        let mode_idx = if cfg.is_target_size_mode() { 1 } else { 0 };
        let quality_card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div().w_full().flex().justify_center().child(
                    GlidingToggle::new(
                        "img-mode-toggle",
                        vec![
                            GlidingToggleOption::text(
                                "quality",
                                t_or("targetSize.modes.quality", "Quality"),
                            ),
                            GlidingToggleOption::text(
                                "targetSize",
                                t_or("targetSize.modes.size", "Target Size"),
                            ),
                        ],
                    )
                    .value(cfg.mode.clone())
                    .disabled(quality_disabled)
                    .on_change(move |v, _w, cx| {
                        a_mode.update(cx, |this, cx| {
                            this.image_config.mode = v.to_string();
                            cx.notify();
                        });
                    }),
                ),
            )
            .child(SlidingPanels::new(
                "img-mode-panels",
                mode_idx,
                vec![quality_panel, target_panel],
            ));

        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(quality_card);

        // HDR Boost / Remove HDR (only when the source info is supported).
        let a_hdr = app.clone();
        let a_hdr_intensity = app.clone();
        if let Some(info) = dr_info {
            use crate::core::image_dynamic_range::ImageDynamicRangeMode;
            let mode_opt = ImageUiConfig::hdr_mode(info);
            col = col.child(Divider::horizontal());
            match mode_opt {
                None => {
                    col = col.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child(t_or(
                                "dynamicRange.unknown",
                                "The image’s dynamic range could not be determined.",
                            )),
                    );
                }
                Some(mode) => {
                    let unsupported = mode == ImageDynamicRangeMode::Boost
                        && !ImageUiConfig::supports_boost(Some(info), &output_ext);
                    let can_boost_jpeg = info.supports_hdr_jpeg;
                    let enabled =
                        !unsupported && cfg.dynamic_range.mode == mode;
                    let stored = cfg.dynamic_range.intensity;
                    let intensity = if stored.is_finite() {
                        stored.clamp(1.0, 8.0)
                    } else {
                        2.0
                    };
                    let label: &'static str = if mode == ImageDynamicRangeMode::Boost {
                        t_or("dynamicRange.boost", "HDR Boost")
                    } else {
                        t_or("dynamicRange.convert", "Remove HDR")
                    };
                    let info_text: Option<&'static str> = if unsupported {
                        Some(if can_boost_jpeg {
                            t_or(
                                "dynamicRange.formatsOnly",
                                "HDR Boost is only available for PNG, JPEG XL, and JPEG output.",
                            )
                        } else {
                            t_or(
                                "dynamicRange.formatsOnlyWithoutJpeg",
                                "HDR Boost is only available for PNG and JPEG XL output.",
                            )
                        })
                    } else {
                        None
                    };
                    let trailing: Option<AnyElement> = info_text.map(|text| {
                        InfoTooltip::new("img-hdr-info").content(text).into_any_element()
                    });
                    let body: AnyElement = if mode == ImageDynamicRangeMode::Boost {
                        div()
                            .w_full()
                            .child(
                                Slider::new("img-hdr-intensity")
                                    .label(t_or("dynamicRange.intensity", "Intensity"))
                                    .min(1.0)
                                    .max(8.0)
                                    .step(0.1)
                                    .ticks(false)
                                    .value(intensity as f64)
                                    .disabled(inputs_disabled)
                                    .value_text(format!("{intensity:.1}\u{00d7}"))
                                    .on_change(move |v, _w, cx| {
                                        a_hdr_intensity.update(cx, |this, cx| {
                                            this.image_config.dynamic_range =
                                                crate::core::image_dynamic_range::ImageDynamicRangeConfig {
                                                    mode: ImageDynamicRangeMode::Boost,
                                                    intensity: v.clamp(1.0, 8.0) as f32,
                                                };
                                            cx.notify();
                                        });
                                    }),
                            )
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    };
                    let mode_for_toggle = mode;
                    col = col.child(setting_toggle_row_ex(
                        window,
                        cx,
                        "img-sec-hdr",
                        label,
                        enabled,
                        inputs_disabled || unsupported,
                        tokens,
                        move |v, _w, cx| {
                            a_hdr.update(cx, |this, cx| {
                                let intensity = this
                                    .image_config
                                    .dynamic_range
                                    .intensity
                                    .clamp(1.0, 8.0);
                                this.image_config.dynamic_range =
                                    crate::core::image_dynamic_range::ImageDynamicRangeConfig {
                                        mode: if v {
                                            mode_for_toggle
                                        } else {
                                            ImageDynamicRangeMode::Original
                                        },
                                        intensity,
                                    };
                                cx.notify();
                            });
                        },
                        body,
                        trailing,
                    ));
                }
            }
        }

        // SVG scale factor (SVG source -> raster output only).
        let raster_outputs = ["png", "jpg", "jpeg", "webp", "avif", "jxl", "heic", "heif"];
        if svg_source && raster_outputs.contains(&output_ext.as_str()) {
            let a_svg_scale = app.clone();
            let marks: Vec<SliderMark> = (1..=8)
                .map(|v| SliderMark::new(v as f64, format!("{v}x")))
                .collect();
            col = col
                .child(Divider::horizontal())
                .child(
                    Slider::new("img-svg-scale")
                        .label(t_or("svg.scaleFactor", "Scale Factor"))
                        .min(1.0)
                        .max(8.0)
                        .step(1.0)
                        .marks(marks)
                        .value(cfg.svg_scale_factor as f64)
                        .disabled(inputs_disabled)
                        .value_text(format!("{}x", cfg.svg_scale_factor))
                        .on_change(move |v, _w, cx| {
                            a_svg_scale.update(cx, |this, cx| {
                                this.image_config.svg_scale_factor =
                                    (v.round() as i64).clamp(1, 8) as u32;
                                cx.notify();
                            });
                        }),
                );
        }

        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        // Resolution + Transform (raster sources, non-SVG output, single-image only).
        let raster_inputs = [
            "png", "jpg", "jpeg", "webp", "gif", "avif", "jxl", "heic", "heif", "bmp",
            "tiff", "tif",
        ];
        if !is_batch_ctx && raster_inputs.contains(&media.extension.as_str()) && output_ext != "svg" {
            col = col.child(Divider::horizontal());
            col = col.child(self.render_image_dimensions_section(
                cfg,
                media,
                tokens,
                app.clone(),
                window,
                cx,
            ));
            col = col.child(Divider::horizontal());
            // Transform section with Edit/Save trailing button.
            let a_tr = app.clone();
            let transform_trailing: Option<AnyElement> = if cfg.enable_transform {
                if self.transform_edit_mode {
                    Some(
                        Button::new("img-transform-save")
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Flat)
                            .color(ButtonColor::Success)
                            .label(t_or("common.save", "Save"))
                            .disabled(inputs_disabled)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.exit_transform_edit(cx);
                            }))
                            .into_any_element(),
                    )
                } else {
                    Some(
                        Button::new("img-transform-edit")
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Default)
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Pencil)
                                    .size(16.0)
                                    .color(fg),
                            )
                            .label(t_or("common.edit", "Edit"))
                            .disabled(inputs_disabled)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.enter_image_transform_edit(cx);
                            }))
                            .into_any_element(),
                    )
                }
            } else {
                None
            };
            let mut transform_row = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    Switch::new("img-sec-transform")
                        .checked(cfg.enable_transform)
                        .disabled(inputs_disabled)
                        .on_change(move |v, _w, cx| {
                            a_tr.update(cx, |this, cx| {
                                this.image_config.enable_transform = v;
                                if v {
                                    this.enter_image_transform_edit(cx);
                                } else {
                                    this.image_config.clear_transform();
                                    this.image_config.dimensions = None;
                                    this.transform_edit_mode = false;
                                    this.crop_drag = None;
                                    this.transform_still_path = None;
                                    this.transform_render_path = None;
                                    this.set_img_tf_render(None, cx);
                                    this.set_img_edited_render(None, cx);
                                    this.img_tf_anim_rotate = 0.0;
                                    this.img_tf_anim_flip_x = 1.0;
                                    this.img_tf_anim_flip_y = 1.0;
                                    this.img_tf_zoom = 1.0;
                                    this.img_tf_pan = (0.0, 0.0);
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .text_color(fg)
                        .child(t_or("transform.title", "Transform")),
                );
            if let Some(tr) = transform_trailing {
                transform_row = transform_row.child(tr);
            }
            col = col.child(transform_row);
        }

        // Advanced SVG settings (raster -> SVG conversion only, matching Tauri's
        // `convertToExtension === 'svg'`, not when an SVG uses "Same as input").
        if cfg.extension == "svg" {
            col = col.child(Divider::horizontal());
            col = col.child(self.render_image_svg_config_section(
                cfg,
                tokens,
                app.clone(),
                window,
                cx,
            ));
        }

        // Extension (always last).
        let a_ext = app.clone();
        let mut ext_options: Vec<SelectOption> =
            vec![SelectOption::new("same", t_or("extension.sameAsInput", "Same as input"))];
        for ext in ["png", "jpg", "jpeg", "webp", "svg", "avif", "jxl", "heic", "heif"] {
            ext_options.push(SelectOption::new(ext, ext.to_uppercase()));
        }
        let ext_select = Select::new("img-ext-sel", ext_options)
            .label(t_or("extension.label", "Extension:"))
            .selected_value(cfg.extension.clone())
            .disabled(inputs_disabled || media.extension == "gif")
            .on_change(move |v, _w, cx| {
                a_ext.update(cx, |this, cx| {
                    this.image_config.extension = v.to_string();
                    cx.notify();
                });
            });
        col = col
            .child(Divider::horizontal())
            .child(div().pt(px(4.0)).child(ext_select));
        col.into_any_element()
    }

    fn render_image_dimensions_section(
        &self,
        cfg: &ImageUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.image_preview_loading;
        let a_r1 = app.clone();
        let source_dims: Option<(u32, u32)> = match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        let shown_dims = cfg.displayed_dimensions(source_dims);
        let (disp_w, disp_h) = shown_dims.unwrap_or((0, 0));
        let can_revert_dims =
            cfg.enable_dimensions && !cfg.is_original_dimensions(source_dims) && !inputs_disabled;
        let revert_btn = Tooltip::new(
            "img-res-revert-tip",
            t_or("dimensions.revert", "Revert to original resolution"),
            Button::new("img-res-revert")
                .variant(ButtonVariant::Light)
                .icon_only()
                .icon(CompressoIconName::Redo, 18.0)
                .disabled(!can_revert_dims)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    // Tauri Dimensions parity: reset custom dimensions back to
                    // original while keeping the Resolution toggle ON.
                    this.image_config.dimensions = None;
                    cx.notify();
                })),
        );
        let revert_trailing = {
            let wrap = div().child(revert_btn);
            if can_revert_dims {
                wrap.into_any_element()
            } else {
                wrap.invisible().into_any_element()
            }
        };
        let mut chips_row = div().w_full().flex().flex_row().flex_wrap().gap(px(6.0));
        for (chip_id, chip_label, longer) in [
            ("img-res-chip-480", "480p", 854u32),
            ("img-res-chip-720", "720p", 1280),
            ("img-res-chip-1080", "1080p", 1920),
            ("img-res-chip-2k", "2k", 2560),
            ("img-res-chip-4k", "4k", 3840),
        ] {
            let is_active = shown_dims.map(|(w, h)| w.max(h)) == Some(longer);
            let a_chip = app.clone();
            let base_dims = shown_dims;
            let mut chip_btn = Button::new(chip_id)
                .size(ButtonSize::Xs)
                .min_w(0.0)
                .label(chip_label)
                .disabled(inputs_disabled)
                .on_click(move |_ev, _w, cx| {
                    a_chip.update(cx, |this, cx| {
                        let base = this
                            .image_config
                            .base_dimensions(source_dims)
                            .unwrap_or(base_dims.unwrap_or((0, 0)));
                        if base.0 > 0 && base.1 > 0 {
                            this.image_config.set_longer_side(longer, base);
                        }
                        cx.notify();
                    });
                });
            chip_btn = if is_active {
                chip_btn
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Primary)
            } else {
                chip_btn
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Default)
            };
            chips_row = chips_row.child(chip_btn);
        }

        // Typed W/H inputs with external-sync tracking (video pattern).
        let w_input = window.use_keyed_state(
            ElementId::Name("img-res-w-input".into()),
            cx,
            |w, cx| {
                gpui_kit::component::input::InputState::new(w, cx)
                    .default_value(disp_w.to_string())
            },
        );
        let h_input = window.use_keyed_state(
            ElementId::Name("img-res-h-input".into()),
            cx,
            |w, cx| {
                gpui_kit::component::input::InputState::new(w, cx)
                    .default_value(disp_h.to_string())
            },
        );
        let w_synced = window.use_keyed_state(
            ElementId::Name("img-res-w-synced".into()),
            cx,
            |_w, _cx| Rc::new(std::cell::RefCell::new(disp_w.to_string())),
        );
        let h_synced = window.use_keyed_state(
            ElementId::Name("img-res-h-synced".into()),
            cx,
            |_w, _cx| Rc::new(std::cell::RefCell::new(disp_h.to_string())),
        );
        let mut typed_w_val: Option<u32> = None;
        let mut typed_h_val: Option<u32> = None;
        for (state, synced, disp, is_width) in [
            (w_input.clone(), w_synced.clone(), disp_w, true),
            (h_input.clone(), h_synced.clone(), disp_h, false),
        ] {
            let synced_cell = synced.read(cx).clone();
            let cur = state.read(cx).value().trim().to_string();
            if cur != *synced_cell.borrow() {
                *synced_cell.borrow_mut() = cur.clone();
                if let Ok(v) = cur.parse::<f64>() {
                    if v >= 16.0 {
                        let iv = v.round().clamp(16.0, 16384.0) as u32;
                        if iv != disp {
                            if is_width {
                                typed_w_val = Some(iv);
                            } else {
                                typed_h_val = Some(iv);
                            }
                        }
                    }
                }
            } else if cur != disp.to_string() {
                let text = disp.to_string();
                *synced_cell.borrow_mut() = text.clone();
                state.update(cx, |st, cx| {
                    st.set_value(text, window, cx);
                });
            }
        }
        if typed_w_val.is_some() || typed_h_val.is_some() {
            let typed_w = typed_w_val;
            let typed_h = typed_h_val;
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Some(src) = this.source_dims() {
                        if let Some(iv) = typed_w {
                            let base = this
                                .image_config
                                .base_dimensions(Some(src))
                                .unwrap_or((disp_w, disp_h));
                            if iv != disp_w {
                                this.image_config.set_dimension(true, iv, base);
                            }
                        }
                        if let Some(iv) = typed_h {
                            let base = this
                                .image_config
                                .base_dimensions(Some(src))
                                .unwrap_or((disp_w, disp_h));
                            if iv != disp_h {
                                this.image_config.set_dimension(false, iv, base);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        let res_body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                NumberInput::new("img-res-w", w_input.clone())
                                    .label(t_or("dimensions.width", "Width"))
                                    .min(16.0)
                                    .max(16384.0)
                                    .step(1.0)
                                    .steppers(false)
                                    .disabled(inputs_disabled),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                NumberInput::new("img-res-h", h_input.clone())
                                    .label(t_or("dimensions.height", "Height"))
                                    .min(16.0)
                                    .max(16384.0)
                                    .step(1.0)
                                    .steppers(false)
                                    .disabled(inputs_disabled),
                            ),
                    ),
            )
            .child(chips_row)
            .into_any_element();
        setting_toggle_row_ex(
            window,
            cx,
            "img-sec-res",
            t_or("dimensions.resolution", "Resolution"),
            cfg.enable_dimensions,
            inputs_disabled,
            tokens,
            move |v, _w, cx| {
                a_r1.update(cx, |this, cx| {
                    this.image_config.enable_dimensions = v;
                    if v {
                        // Enabling Resolution with an active crop shows the
                        // crop size, not stale pre-crop dimensions (Tauri
                        // Dimensions follows the crop).
                        if let Some(src) = this.source_dims() {
                            this.image_config.sync_dimensions_from_crop(src);
                        }
                    }
                    cx.notify();
                });
            },
            res_body,
            Some(revert_trailing),
        )
    }

    fn render_image_svg_config_section(
        &self,
        cfg: &ImageUiConfig,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.image_preview_loading;
        let a_adv = app.clone();
        let (track_bg, track_border) = crate::ui::glass::glass_track(tokens.dark);

        let mk_slider = |id: &'static str,
                         title_key: &'static str,
                         title_fallback: &'static str,
                         tip_key: &'static str,
                         tip_fallback: &'static str,
                         min: f64,
                         max: f64,
                         step: f64,
                         mark_lo: (f64, &'static str),
                         mark_hi: (f64, &'static str),
                         value: f64,
                         value_text: String,
                         app_e: Entity<CompressoApp>,
                         apply: fn(&mut CompressoApp, f64)| {
            let row = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or(title_key, title_fallback)),
                        )
                        .child(
                            InfoTooltip::new(format!("{id}-info"))
                                .content(t_or(tip_key, tip_fallback)),
                        ),
                )
                .child(
                    Slider::new(id)
                        .min(min)
                        .max(max)
                        .step(step)
                        .marks(vec![
                            SliderMark::new(mark_lo.0, mark_lo.1),
                            SliderMark::new(mark_hi.0, mark_hi.1),
                        ])
                        .value(value)
                        .disabled(inputs_disabled)
                        .value_text(value_text)
                        .value_color(tokens.primary())
                        .on_change(move |v, _w, cx| {
                            app_e.update(cx, |this, cx| {
                                apply(this, v);
                                cx.notify();
                            });
                        }),
                );
            row.into_any_element()
        };

        let fmt_int = |v: f64| format!("{}", v.round() as i64);
        let fmt_step = |v: f64| {
            if (v - v.round()).abs() < 0.001 {
                format!("{}", v.round() as i64)
            } else {
                format!("{v:.1}")
            }
        };
        let body = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(mk_slider(
                "img-svg-filter-speckle",
                "svg.filterSpeckle.title",
                "Filter Speckle",
                "svg.filterSpeckle.tooltip",
                "Higher is cleaner/smoother",
                0.0,
                128.0,
                1.0,
                (0.0, "0"),
                (128.0, "128"),
                cfg.svg.filter_speckle as f64,
                fmt_int(cfg.svg.filter_speckle as f64),
                app.clone(),
                |this, v| {
                    this.image_config.svg.filter_speckle = v.round().max(0.0) as u32;
                },
            ))
            .child(mk_slider(
                "img-svg-color-precision",
                "svg.colorPrecision.title",
                "Color Precision",
                "svg.colorPrecision.tooltip",
                "Higher is more accurate but can over-saturate",
                1.0,
                8.0,
                1.0,
                (1.0, "1"),
                (8.0, "8"),
                cfg.svg.color_precision as f64,
                fmt_int(cfg.svg.color_precision as f64),
                app.clone(),
                |this, v| {
                    this.image_config.svg.color_precision =
                        (v.round() as i64).clamp(1, 8) as u32;
                },
            ))
            .child(mk_slider(
                "img-svg-layer-difference",
                "svg.layerDifference.title",
                "Layer Difference",
                "svg.layerDifference.tooltip",
                "Higher means less layers",
                0.0,
                128.0,
                1.0,
                (0.0, "0"),
                (128.0, "128"),
                cfg.svg.layer_difference as f64,
                fmt_int(cfg.svg.layer_difference as f64),
                app.clone(),
                |this, v| {
                    this.image_config.svg.layer_difference = v.round().max(0.0) as u32;
                },
            ))
            .child(mk_slider(
                "img-svg-corner-threshold",
                "svg.cornerThreshold.title",
                "Corner Threshold",
                "svg.cornerThreshold.tooltip",
                "Higher is smoother",
                0.0,
                180.0,
                1.0,
                (0.0, "0"),
                (180.0, "180"),
                cfg.svg.corner_threshold as f64,
                fmt_int(cfg.svg.corner_threshold as f64),
                app.clone(),
                |this, v| {
                    this.image_config.svg.corner_threshold = v.round().max(0.0) as u32;
                },
            ))
            .child(mk_slider(
                "img-svg-length-threshold",
                "svg.segmentLength.title",
                "Segment Length",
                "svg.segmentLength.tooltip",
                "Higher is more coarse",
                0.0,
                10.0,
                0.5,
                (0.0, "0"),
                (10.0, "10"),
                cfg.svg.length_threshold,
                fmt_step(cfg.svg.length_threshold),
                app.clone(),
                |this, v| {
                    this.image_config.svg.length_threshold = v.clamp(0.0, 10.0);
                },
            ))
            .child(mk_slider(
                "img-svg-splice-threshold",
                "svg.spliceThreshold.title",
                "Splice Threshold",
                "svg.spliceThreshold.tooltip",
                "Higher is less accurate",
                0.0,
                180.0,
                1.0,
                (0.0, "0"),
                (180.0, "180"),
                cfg.svg.splice_threshold as f64,
                fmt_int(cfg.svg.splice_threshold as f64),
                app.clone(),
                |this, v| {
                    this.image_config.svg.splice_threshold = v.round().max(0.0) as u32;
                },
            ))
            .child({
                let a_bw = app.clone();
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("img-svg-bw")
                            .checked(cfg.svg.is_bw)
                            .disabled(inputs_disabled)
                            .on_change(move |v, _w, cx| {
                                a_bw.update(cx, |this, cx| {
                                    this.image_config.svg.is_bw = v;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or("svg.blackAndWhite", "Black & White")),
                    )
                    .into_any_element()
            })
            .into_any_element();

        setting_toggle_row(
            window,
            cx,
            "img-sec-svgadv",
            t_or("svg.advanced", "Advanced SVG Settings"),
            cfg.enable_advanced_svg,
            inputs_disabled,
            tokens,
            move |v, _w, cx| {
                a_adv.update(cx, |this, cx| {
                    this.image_config.enable_advanced_svg = v;
                    if !v {
                        this.image_config.svg =
                            super::image_ui_config::SvgUiConfig::default();
                    }
                    cx.notify();
                });
            },
            body,
        )
    }

    pub(crate) fn render_image_others_tab(
        &self,
        cfg: &ImageUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.image_preview_loading;
        let output_ext = cfg.resolved_extension(&media.extension);
        let strip_disabled_source = ["gif", "svg", "webp", "avif", "bmp", "tiff", "tif"]
            .contains(&media.extension.as_str());
        let strip_disabled_output = ["svg", "webp", "avif"].contains(&output_ext.as_str());
        let a_strip = app.clone();
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("img-strip-metadata")
                            .checked(cfg.strip_metadata)
                            .disabled(inputs_disabled || strip_disabled_source || strip_disabled_output)
                            .on_change(move |v, _w, cx| {
                                a_strip.update(cx, |this, cx| {
                                    this.image_config.strip_metadata = v;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or("metadata.strip", "Strip Metadata")),
                    ),
            );

        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let show_watermark = !is_batch_ctx
            && output_ext != "svg"
            && !(media.extension == "svg" && cfg.extension == "same");
        if show_watermark {
            col = col
                .child(Divider::horizontal())
                .child(self.render_watermark_section(
                    super::watermark_ui::WatermarkTarget::Image,
                    tokens,
                    app.clone(),
                    window,
                    cx,
                    false,
                ));
        }
        col.into_any_element()
    }

    fn render_image_transform_canvas(
        &self,
        media: &ProbedMedia,
        max_size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cfg = &self.image_config;
        let src_dims = (
            media.width.unwrap_or(1280),
            media.height.unwrap_or(720),
        );
        let (dw, dh) = super::image_transform::warped_canvas_size(
            src_dims.0 as f32,
            src_dims.1 as f32,
            self.img_tf_anim_rotate,
            cfg.straighten as f32,
        );
        let scale = (max_size.0 / dw.max(1.0))
            .min(max_size.1.max(80.0) / dh.max(1.0))
            .max(0.01);
        let box_w = (dw * scale).max(40.0);
        let box_h = (dh * scale).max(40.0);
        let zoom = self.img_tf_zoom.clamp(1.0, 4.0);
        let view_w = box_w * zoom;
        let view_h = box_h * zoom;
        let crop = cfg.crop.unwrap_or(CropFractions::full());
        // Keep the zoomed image stationary while the user drags crop handles
        // or repositions the crop box (no auto-recentering jump).
        let view_off_x = if zoom > 1.001 {
            ((box_w - view_w) * 0.5 + self.img_tf_pan.0).clamp(box_w - view_w, 0.0)
        } else {
            0.0
        };
        let view_off_y = if zoom > 1.001 {
            ((box_h - view_h) * 0.5 + self.img_tf_pan.1).clamp(box_h - view_h, 0.0)
        } else {
            0.0
        };
        let (cx0, cy0) = (crop.left * view_w as f64, crop.top * view_h as f64);
        let (cw, ch) = (crop.width * view_w as f64, crop.height * view_h as f64);
        let dim_bg = rgba(0, 0, 0, 0.45);

        let sync_render = self
            .img_tf_render
            .clone()
            .or_else(|| self.img_decoded.as_ref().map(|d| d.full_render.clone()));
        let fallback_path = self.image_source_preview(media);
        let cell = self.transform_box_cell.clone();
        let mut inner = div()
            .relative()
            .left(px(view_off_x))
            .top(px(view_off_y))
            .w(px(view_w))
            .h(px(view_h))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                this.crop_drag_start(pos, cx);
            }));
        if let Some(render_img) = sync_render {
            inner = inner.child(
                Image::render_image(render_img)
                    .w(view_w)
                    .h(view_h)
                    .object_fit(ImageFit::Contain)
                    .radius(ImageRadius::None),
            );
        } else if let Some(ref path) = fallback_path {
            inner = inner.child(
                Image::file(path.clone())
                    .w(view_w)
                    .h(view_h)
                    .object_fit(ImageFit::Contain)
                    .radius(ImageRadius::None),
            );
        }
        inner = inner
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(view_w))
                    .h(px(cy0 as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px((cy0 + ch) as f32))
                    .w(px(view_w))
                    .h(px((view_h as f64 - cy0 - ch).max(0.0) as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(cy0 as f32))
                    .w(px(cx0 as f32))
                    .h(px(ch as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + cw) as f32))
                    .top(px(cy0 as f32))
                    .w(px((view_w as f64 - cx0 - cw).max(0.0) as f32))
                    .h(px(ch as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px(cy0 as f32))
                    .w(px(cw as f32))
                    .h(px(ch as f32))
                    .border_2()
                    .border_color(rgb(255, 255, 255)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + cw / 3.0) as f32))
                    .top(px(cy0 as f32))
                    .w(px(1.0))
                    .h(px(ch as f32))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + 2.0 * cw / 3.0) as f32))
                    .top(px(cy0 as f32))
                    .w(px(1.0))
                    .h(px(ch as f32))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px((cy0 + ch / 3.0) as f32))
                    .w(px(cw as f32))
                    .h(px(1.0))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px((cy0 + 2.0 * ch / 3.0) as f32))
                    .w(px(cw as f32))
                    .h(px(1.0))
                    .bg(rgba(255, 255, 255, 0.4)),
            );
        // Handle order: NW, N, NE, E, SE, S, SW, W — directional resize cursor per position.
        for (idx, (hx, hy)) in [
            (cx0, cy0),
            (cx0 + cw / 2.0, cy0),
            (cx0 + cw, cy0),
            (cx0 + cw, cy0 + ch / 2.0),
            (cx0 + cw, cy0 + ch),
            (cx0 + cw / 2.0, cy0 + ch),
            (cx0, cy0 + ch),
            (cx0, cy0 + ch / 2.0),
        ]
        .into_iter()
        .enumerate()
        {
            let mut handle = div()
                .absolute()
                .left(px((hx - 5.0) as f32))
                .top(px((hy - 5.0) as f32))
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(2.0))
                .bg(rgb(255, 255, 255));
            handle = match idx {
                0 | 4 => handle.cursor_nwse_resize(),
                2 | 6 => handle.cursor_nesw_resize(),
                1 | 5 => handle.cursor_ns_resize(),
                _ => handle.cursor_ew_resize(),
            };
            inner = inner.child(handle);
        }
        inner = inner.child(
            canvas(
                move |b, _w, _cx| {
                    cell.set((
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    ));
                    b
                },
                |_b, _p, _w, _cx| {},
            )
            .absolute()
            .inset_0(),
        );
        let frame = div()
            .id("img-transform-box")
            .relative()
            .w(px(box_w))
            .h(px(box_h))
            .overflow_hidden()
            .bg(rgb(18, 18, 22))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                if dy.abs() < 0.01 {
                    return;
                }
                let old_zoom = this.img_tf_zoom.clamp(1.0, 4.0);
                let factor = (1.0 + dy * 0.004).clamp(0.85, 1.18);
                let next_zoom = (old_zoom * factor).clamp(1.0, 4.0);
                if (next_zoom - old_zoom).abs() < 0.0005 {
                    return;
                }
                // Scale the crop box around its center so zooming in actually
                // crops to the zoomed region when saved (react-advanced-cropper parity).
                let ratio = (old_zoom / next_zoom) as f64;
                let cur = this.image_config.crop.unwrap_or(CropFractions::full());
                let cx_f = cur.left + cur.width * 0.5;
                let cy_f = cur.top + cur.height * 0.5;
                let new_w = (cur.width * ratio).clamp(0.05, 1.0);
                let new_h = (cur.height * ratio).clamp(0.05, 1.0);
                let new_left = (cx_f - new_w * 0.5).clamp(0.0, (1.0 - new_w).max(0.0));
                let new_top = (cy_f - new_h * 0.5).clamp(0.0, (1.0 - new_h).max(0.0));
                this.image_config.crop = Some(CropFractions {
                    left: new_left,
                    top: new_top,
                    width: new_w,
                    height: new_h,
                });
                if let Some(src) = this.source_dims() {
                    this.image_config.sync_dimensions_from_crop(src);
                }
                this.img_tf_zoom = if next_zoom <= 1.01 { 1.0 } else { next_zoom };
                if this.img_tf_zoom <= 1.0 {
                    this.img_tf_pan = (0.0, 0.0);
                }
                this.refresh_image_edited_preview(cx);
                cx.notify();
            }))
            .child(inner);

        frame.into_any_element()
    }

    fn render_image_transform_controls(
        &self,
        tokens: &ThemeTokens,
        max_w: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let border = tokens.border();
        let cfg = &self.image_config;
        let dis = self.is_compressing || self.compression_output.is_some();

        let mut chips_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_center()
            .gap(px(8.0));
        for (chip_id, chip_label, ratio) in [
            ("img-tf-aspect-free", t_or("transform.free", "Free"), None),
            ("img-tf-aspect-1-1", "1:1", Some("1:1")),
            ("img-tf-aspect-4-5", "4:5", Some("4:5")),
            ("img-tf-aspect-9-16", "9:16", Some("9:16")),
            ("img-tf-aspect-16-9", "16:9", Some("16:9")),
            ("img-tf-aspect-4-3", "4:3", Some("4:3")),
        ] {
            let is_active = cfg.crop_aspect.as_deref() == ratio;
            let mut chip_btn = Button::new(chip_id)
                .size(ButtonSize::Xs)
                .min_w(0.0)
                .label(chip_label)
                .disabled(dis)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.image_config.crop_aspect = ratio.map(str::to_string);
                    if ratio.is_some() {
                        if let Some(src) = this.source_dims() {
                            let crop = this.image_config.fitted_crop_for_current_state(src);
                            this.image_config.crop = Some(crop);
                            this.image_config.sync_dimensions_from_crop(src);
                            this.refresh_image_edited_preview(cx);
                        }
                    }
                    cx.notify();
                }));
            chip_btn = if is_active {
                chip_btn
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Primary)
            } else {
                chip_btn
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Default)
            };
            chips_row = chips_row.child(chip_btn);
        }

        let sep = || div().w(px(1.0)).h(px(20.0)).bg(border);
        let toolbar = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(Tooltip::new(
                "img-tf-rotate-tip",
                t_or("transform.rotateLeft", "Rotate Left"),
                Button::new("img-tf-rotate")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::RotateLeft, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.image_config.rotate_deg =
                            (this.image_config.rotate_deg + 270) % 360;
                        this.animate_image_transform_spring(-90.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "img-tf-flipv-tip",
                t_or("transform.flipVertical", "Flip Vertical"),
                Button::new("img-tf-flipv")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::FlipVertical, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.image_config.flip_v = !this.image_config.flip_v;
                        if this.image_config.straighten.abs() > 0.01 {
                            this.image_config.straighten = -this.image_config.straighten;
                        }
                        this.animate_image_transform_spring(0.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "img-tf-fliph-tip",
                t_or("transform.flipHorizontal", "Flip Horizontal"),
                Button::new("img-tf-fliph")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::FlipHorizontal, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.image_config.flip_h = !this.image_config.flip_h;
                        if this.image_config.straighten.abs() > 0.01 {
                            this.image_config.straighten = -this.image_config.straighten;
                        }
                        this.animate_image_transform_spring(0.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "img-tf-reset-zoom-tip",
                t_or("transform.resetZoom", "Reset Zoom"),
                Button::new("img-tf-reset-zoom")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Zoom, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        let old_zoom = this.img_tf_zoom.clamp(1.0, 4.0);
                        if old_zoom > 1.001 {
                            let cur = this.image_config.crop.unwrap_or(CropFractions::full());
                            let cx_f = cur.left + cur.width * 0.5;
                            let cy_f = cur.top + cur.height * 0.5;
                            let new_w = (cur.width * old_zoom as f64).clamp(0.05, 1.0);
                            let new_h = (cur.height * old_zoom as f64).clamp(0.05, 1.0);
                            let new_left = (cx_f - new_w * 0.5).clamp(0.0, (1.0 - new_w).max(0.0));
                            let new_top = (cy_f - new_h * 0.5).clamp(0.0, (1.0 - new_h).max(0.0));
                            this.image_config.crop = Some(CropFractions {
                                left: new_left,
                                top: new_top,
                                width: new_w,
                                height: new_h,
                            });
                            if let Some(src) = this.source_dims() {
                                this.image_config.sync_dimensions_from_crop(src);
                            }
                            this.refresh_image_edited_preview(cx);
                        }
                        this.img_tf_zoom = 1.0;
                        this.img_tf_pan = (0.0, 0.0);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "img-tf-expand-tip",
                t_or("transform.expand", "Expand"),
                Button::new("img-tf-expand")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Expand, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        if let Some(src) = this.source_dims() {
                            this.image_config.crop =
                                Some(this.image_config.fitted_crop_for_current_state(src));
                            this.image_config.sync_dimensions_from_crop(src);
                            this.refresh_image_edited_preview(cx);
                        }
                        cx.notify();
                    })),
            ));

        let straighten = cfg.straighten;
        let straighten_text = if (straighten - straighten.round()).abs() < 0.001 {
            format!("{}\u{00b0}", straighten.round() as i64)
        } else {
            format!("{straighten:.1}\u{00b0}")
        };
        let a_straighten = cx.entity().clone();
        let mut slider_row = div()
            .w(px(288.0))
            .max_w(px(max_w))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                div().flex_1().min_w(px(0.0)).child(
                    Slider::new("img-tf-straighten")
                        .label(t_or("transform.straighten", "Straighten"))
                        .min(-45.0)
                        .max(45.0)
                        .step(0.1)
                        .origin(0.0)
                        .reset_value(0.0)
                        .value(straighten)
                        .disabled(dis)
                        .value_text(straighten_text)
                        .on_change(move |v, _w, cx| {
                            a_straighten.update(cx, |this, cx| {
                                let clamped = v.clamp(-45.0, 45.0);
                                this.image_config.straighten = clamped;
                                if let Some(src) = this.source_dims() {
                                    this.image_config.crop =
                                        Some(this.image_config.fitted_crop_for_current_state(src));
                                }
                                this.render_image_transform_preview(cx);
                                cx.notify();
                            });
                        }),
                ),
            );
        if straighten.abs() >= 0.05 {
            slider_row = slider_row.child(Tooltip::new(
                "img-tf-straighten-reset-tip",
                t_or("common.reset", "Reset"),
                Button::new("img-tf-straighten-reset")
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Cross, 14.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.image_config.straighten = 0.0;
                        if let Some(src) = this.source_dims() {
                            this.image_config.crop =
                                Some(this.image_config.fitted_crop_for_current_state(src));
                        }
                        this.render_image_transform_preview(cx);
                        this.refresh_image_edited_preview(cx);
                        cx.notify();
                    })),
            ));
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(chips_row)
            .child(toolbar)
            .child(slider_row)
            .into_any_element()
    }

    pub(crate) fn render_image_preset_save_modal(
        &self,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let danger = tokens.danger();
        let name_input = window.use_keyed_state(
            ElementId::Name("img-save-preset-name".into()),
            cx,
            |window, cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .placeholder("Preset name")
                    .default_value("")
            },
        );
        let save_loc_state = window.use_keyed_state(
            ElementId::Name("img-save-preset-loc".into()),
            cx,
            |_w, _cx| String::from("standard"),
        );
        let save_folder_state = window.use_keyed_state(
            ElementId::Name("img-save-preset-folder".into()),
            cx,
            |_w, _cx| None::<String>,
        );
        let tpl_input = window.use_keyed_state(
            ElementId::Name("img-save-preset-tpl".into()),
            cx,
            |window, cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .placeholder(t_or(
                        "presets.output.templatePlaceholder",
                        "Inherit global template",
                    ))
                    .default_value("")
            },
        );

        let cur_name = name_input.read(cx).value().trim().to_string();
        let is_duplicate = !cur_name.is_empty()
            && (cur_name.eq_ignore_ascii_case("standard")
                || self
                    .settings_state
                    .read(cx)
                    .presets_store
                    .presets
                    .iter()
                    .any(|p| p.media_type == "image" && p.name.eq_ignore_ascii_case(&cur_name)));
        let save_loc = save_loc_state.read(cx).clone();
        let save_folder = save_folder_state.read(cx).clone();

        let a_close = app.clone();
        let name_for_save = name_input.clone();
        let loc_for_save = save_loc_state.clone();
        let folder_for_save = save_folder_state.clone();
        let tpl_for_save = tpl_input.clone();
        let loc_sel = save_loc_state.clone();
        let folder_pick = save_folder_state.clone();

        let mut body = ModalBody::new().child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(fg)
                        .child(t_or("presets.save.name", "Preset name")),
                )
                .child(TextInput::new("img-save-preset-input", name_input.clone())),
        );
        if is_duplicate {
            body = body.child(
                div()
                    .text_size(px(11.5))
                    .text_color(danger)
                    .child(t_or(
                        "presets.duplicateName",
                        "A preset with this name already exists.",
                    )),
            );
        }
        body = body.child(
            Select::new(
                "img-save-preset-loc-sel",
                vec![
                    SelectOption::new("standard", "Same as the Standard preset"),
                    SelectOption::new("sameFolder", "Same folder as original"),
                    SelectOption::new("fixedFolder", "Fixed folder"),
                    SelectOption::new("ask", "Ask every time"),
                ],
            )
            .label(t_or("presets.output.location", "Save location"))
            .selected_value(save_loc.clone())
            .on_change(move |v, _w, cx| {
                loc_sel.update(cx, |s, cx| {
                    *s = v.to_string();
                    cx.notify();
                });
            }),
        );
        if save_loc == "fixedFolder" {
            let folder_label = save_folder
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()))
                .unwrap_or("Choose folder…")
                .to_string();
            body = body.child(
                Button::new("img-save-preset-folder-btn")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .label(folder_label)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::WatchedFolder)
                            .size(14.0)
                            .color(muted),
                    )
                    .on_click(move |_ev, _w, cx| {
                        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Choose preset output folder".into()),
                        });
                        let fp = folder_pick.clone();
                        cx.spawn(async move |cx| {
                            if let Ok(Ok(Some(mut paths))) = rx.await {
                                if let Some(dir) = paths.pop() {
                                    let _ = cx.update(|cx| {
                                        fp.update(cx, |f, cx| {
                                            *f = Some(dir.to_string_lossy().to_string());
                                            cx.notify();
                                        });
                                    });
                                }
                            }
                        })
                        .detach();
                    }),
            );
        }
        if save_loc != "standard" {
            body = body.child(
                TextInput::new("img-save-preset-tpl-in", tpl_input.clone())
                    .label(t_or("presets.output.template", "File name")),
            );
        }

        Modal::new("img-save-preset-modal", self.image_preset_save_open)
            .max_width(440.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                a_close.update(cx, |this, cx| {
                    this.image_preset_save_open = false;
                    cx.notify();
                });
            })
            .child(
                ModalHeader::new().child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(t_or("presets.saveAsNew", "Save as New Preset")),
                ),
            )
            .child(body)
            .child(
                crate::ui::ModalFooter::new()
                    .child(
                        Button::new("img-preset-save-cancel")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("common.cancel", "Cancel"))
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.image_preset_save_open = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("img-preset-save-confirm")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Primary)
                            .disabled(cur_name.is_empty() || is_duplicate)
                            .label(t_or("common.save", "Save"))
                            .on_click(move |_ev, _w, cx| {
                                let name = name_for_save.read(cx).value().to_string();
                                let loc = loc_for_save.read(cx).clone();
                                let folder = folder_for_save.read(cx).clone();
                                let tpl = tpl_for_save.read(cx).value().trim().to_string();
                                app.update(cx, |this, cx| {
                                    this.save_image_as_preset(name, cx);
                                    let pid = this.image_preset_applied_id.clone();
                                    if pid != "standard" && loc != "standard" {
                                        this.settings_state.update(cx, |s, cx| {
                                            s.presets_store.set_save_location(&pid, &loc);
                                            if loc == "fixedFolder" {
                                                s.presets_store.set_save_folder(&pid, folder);
                                            }
                                            if !tpl.is_empty() {
                                                s.presets_store
                                                    .set_file_name_template(&pid, Some(tpl));
                                            }
                                            s.persist_presets();
                                            cx.notify();
                                        });
                                    }
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn image_info_tab_body(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        tab: &str,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        let info_row = |label: &str, value: String| {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(format!("{label}:")),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(fg)
                        .max_w(px(340.0))
                        .overflow_hidden()
                        .child(if value.is_empty() {
                            t_or("mediaInfo.notAvailable", "N/A").to_string()
                        } else {
                            value
                        }),
                )
                .into_any_element()
        };
        let section_title = |text: &'static str| {
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.primary())
                .child(text)
                .into_any_element()
        };

        let mut rows: Vec<AnyElement> = Vec::new();
        let mut push_row = |rows: &mut Vec<AnyElement>, label: &'static str, value: String| {
            if !value.is_empty() {
                rows.push(info_row(label, value));
                rows.push(Divider::horizontal().into_any_element());
            }
        };

        match tab {
            "color" => {
                if let Some(info) = &self.image_info_color {
                    push_row(&mut rows, t_or("mediaInfo.colorType", "Color Type"), info.color_type.clone());
                    if info.bit_depth > 0 {
                        push_row(&mut rows, t_or("mediaInfo.bitDepth", "Bit Depth"), format!("{}-bit", info.bit_depth));
                    }
                    push_row(
                        &mut rows,
                        t_or("mediaInfo.alphaChannel", "Alpha Channel"),
                        if info.has_alpha { "Yes" } else { "No" }.to_string(),
                    );
                    if let Some(cs) = &info.color_space {
                        push_row(&mut rows, t_or("mediaInfo.colorSpace", "Color Space"), cs.clone());
                    }
                    push_row(&mut rows, t_or("mediaInfo.pixelFormat", "Pixel Format"), info.pixel_format.clone());
                }
            }
            "exif" => {
                if let Some(exif) = &self.image_info_exif {
                    let has_camera = exif.make.is_some()
                        || exif.model.is_some()
                        || exif.lens_model.is_some()
                        || exif.software.is_some();
                    let has_shooting = exif.iso.is_some()
                        || exif.exposure_time.is_some()
                        || exif.f_number.is_some()
                        || exif.focal_length.is_some()
                        || exif.flash.is_some();
                    let has_date =
                        exif.date_time_original.is_some() || exif.date_time_digitized.is_some();
                    let has_copyright = exif.copyright.is_some() || exif.artist.is_some();
                    let has_gps = exif.gps_coordinates.is_some();
                    if !has_camera
                        && !has_shooting
                        && !has_date
                        && !has_copyright
                        && !has_gps
                        && exif.tags.is_empty()
                    {
                        rows.push(
                            div()
                                .w_full()
                                .py(px(32.0))
                                .flex()
                                .justify_center()
                                .text_size(px(13.0))
                                .text_color(muted)
                                .child(t_or("mediaInfo.noExif", "No EXIF data found"))
                                .into_any_element(),
                        );
                    }
                    if has_camera {
                        rows.push(section_title(t_or("mediaInfo.cameraInformation", "Camera Information")));
                        if let Some(v) = &exif.make {
                            push_row(&mut rows, t_or("mediaInfo.make", "Make"), v.clone());
                        }
                        if let Some(v) = &exif.model {
                            push_row(&mut rows, t_or("mediaInfo.model", "Model"), v.clone());
                        }
                        if let Some(v) = &exif.lens_model {
                            push_row(&mut rows, t_or("mediaInfo.lensModel", "Lens Model"), v.clone());
                        }
                        if let Some(v) = &exif.software {
                            push_row(&mut rows, t_or("mediaInfo.software", "Software"), v.clone());
                        }
                    }
                    if has_shooting {
                        rows.push(section_title(t_or("mediaInfo.shootingInformation", "Shooting Information")));
                        if let Some(v) = exif.iso {
                            push_row(&mut rows, t_or("mediaInfo.iso", "ISO"), format!("ISO {v}"));
                        }
                        if let Some(v) = &exif.exposure_time {
                            push_row(&mut rows, t_or("mediaInfo.exposureTime", "Exposure Time"), v.clone());
                        }
                        if let Some(v) = &exif.f_number {
                            push_row(&mut rows, t_or("mediaInfo.aperture", "Aperture"), format!("f/{v}"));
                        }
                        if let Some(v) = &exif.focal_length {
                            push_row(&mut rows, t_or("mediaInfo.focalLength", "Focal Length"), v.clone());
                        }
                        if let Some(v) = &exif.flash {
                            push_row(&mut rows, t_or("mediaInfo.flash", "Flash"), v.clone());
                        }
                    }
                    if has_date {
                        rows.push(section_title(t_or("mediaInfo.dateInformation", "Date Information")));
                        if let Some(v) = &exif.date_time_original {
                            push_row(&mut rows, t_or("mediaInfo.dateTaken", "Date Taken"), v.clone());
                        }
                        if let Some(v) = &exif.date_time_digitized {
                            push_row(&mut rows, t_or("mediaInfo.dateDigitized", "Date Digitized"), v.clone());
                        }
                    }
                    if has_copyright {
                        rows.push(section_title(t_or("mediaInfo.copyrightInformation", "Copyright Information")));
                        if let Some(v) = &exif.artist {
                            push_row(&mut rows, t_or("mediaInfo.artist", "Artist"), v.clone());
                        }
                        if let Some(v) = &exif.copyright {
                            push_row(&mut rows, t_or("mediaInfo.copyright", "Copyright"), v.clone());
                        }
                    }
                    if has_gps {
                        rows.push(section_title(t_or("mediaInfo.gpsInformation", "GPS Information")));
                        if let Some((lat, lon)) = exif.gps_coordinates {
                            push_row(
                                &mut rows,
                                t_or("mediaInfo.coordinates", "Coordinates"),
                                format!("{lat:.6}°, {lon:.6}°"),
                            );
                        }
                    }
                    if !exif.tags.is_empty() {
                        rows.push(section_title(t_or("mediaInfo.allTags", "All Tags")));
                        for tag in &exif.tags {
                            rows.push(info_row(&start_case(&tag.key), tag.value.clone()));
                            rows.push(Divider::horizontal().into_any_element());
                        }
                    }
                }
            }
            _ => {
                push_row(
                    &mut rows,
                    t_or("mediaInfo.fullPath", "Full Path"),
                    self.info_path
                        .clone()
                        .unwrap_or_else(|| media.path.clone())
                        .to_string_lossy()
                        .to_string(),
                );
                if let Some(info) = &self.image_info_basic {
                    push_row(&mut rows, t_or("mediaInfo.fileName", "File Name"), info.filename.clone());
                    push_row(&mut rows, t_or("mediaInfo.format", "Format"), info.format.clone());
                    push_row(&mut rows, t_or("mediaInfo.mimeType", "MIME Type"), info.mime_type.clone());
                    if info.size > 0 {
                        push_row(&mut rows, t_or("mediaInfo.size", "Size"), format_bytes(info.size));
                    }
                }
                if let Some(dims) = &self.image_info_dimensions {
                    rows.push(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(info_row(
                                        t_or("mediaInfo.width", "Width"),
                                        format!("{}px", dims.width),
                                    ))
                                    .child(Divider::horizontal()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(info_row(
                                        t_or("mediaInfo.height", "Height"),
                                        format!("{}px", dims.height),
                                    ))
                                    .child(Divider::horizontal()),
                            )
                            .into_any_element(),
                    );
                    push_row(&mut rows, t_or("mediaInfo.aspectRatio", "Aspect Ratio"), dims.aspect_ratio.clone());
                    if let Some(o) = dims.orientation {
                        push_row(&mut rows, t_or("mediaInfo.orientation", "Orientation"), format!("{o}°"));
                    }
                    if let Some((dx, dy)) = dims.dpi {
                        push_row(&mut rows, t_or("mediaInfo.dpi", "DPI"), format!("{dx} × {dy}"));
                    }
                    push_row(
                        &mut rows,
                        t_or("mediaInfo.megapixels", "Megapixels"),
                        format!("{:.2} MP", dims.megapixels),
                    );
                }
            }
        }

        let mut body_col = div().w_full().flex().flex_col().gap(px(14.0));
        for row in rows {
            body_col = body_col.child(row);
        }
        body_col.into_any_element()
    }

    fn render_image_info_modal(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Tab switching uses the same height-animated panel pattern as
        // the video Media Info modal (measured per-tab heights + fade):
        // pre-measure inactive tabs off-canvas, tween the body height
        // between tabs instead of jumping.
        const INFO_TABS: [&str; 3] = ["container", "color", "exif"];
        let tab = self.image_info_tab.to_string();
        let idx = INFO_TABS.iter().position(|t| *t == tab.as_str()).unwrap_or(0);

        let state_id = ElementId::NamedChild(
            Arc::new(ElementId::Name("img-full-info-modal".into())),
            "info-anim-state".into(),
        );
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| {
            super::video_screen::InfoAnimState {
                last_idx: idx,
                from_h: 0.0,
                gen: 0,
                heights: (0..INFO_TABS.len())
                    .map(|_| Rc::new(std::cell::Cell::new(0.0)))
                    .collect(),
            }
        });
        let (from_h, gen, heights) = state.update(cx, |st, _cx| {
            while st.heights.len() < INFO_TABS.len() {
                st.heights.push(Rc::new(std::cell::Cell::new(0.0)));
            }
            if st.last_idx != idx {
                st.from_h = st.heights.get(st.last_idx).map(|c| c.get()).unwrap_or(0.0);
                st.last_idx = idx;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.from_h, st.gen, st.heights.clone())
        });

        let measured = |panel: AnyElement, panel_idx: usize| {
            let h_cell = heights[panel_idx].clone();
            div()
                .relative()
                .w_full()
                .child(panel)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let h = f32::from(bounds.size.height);
                            if h > 1.0 {
                                h_cell.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        };

        let active_content: AnyElement = if self.image_info_loading {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(HeroSpinner::new("img-info-spinner").size_px(20.0))
                .into_any_element()
        } else {
            self.image_info_tab_body(media, tokens, &tab)
        };
        let active_el = measured(active_content, idx);

        let mut hidden_measurers: Vec<AnyElement> = Vec::new();
        for (i, t) in INFO_TABS.iter().enumerate() {
            if i == idx {
                continue;
            }
            hidden_measurers.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(10000.0))
                    .w_full()
                    .opacity(0.0)
                    .child(measured(self.image_info_tab_body(media, tokens, t), i))
                    .into_any_element(),
            );
        }

        let animated_body: AnyElement = if gen > 0 {
            let h_target_cell = heights[idx].clone();
            let fade_child = div()
                .w_full()
                .child(active_el)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("img-full-info-modal".into())),
                        format!("info-panel-x-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| el.opacity(delta),
                );
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(fade_child)
                .children(hidden_measurers)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("img-full-info-modal".into())),
                        format!("info-panel-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| {
                        let measured_h = h_target_cell.get();
                        let live_to = if measured_h > 1.0 {
                            measured_h.min(420.0)
                        } else {
                            from_h
                        };
                        if from_h > 1.0 && delta < 0.999 {
                            let h = from_h + (live_to - from_h) * delta;
                            el.h(px(h))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(active_el)
                .children(hidden_measurers)
                .into_any_element()
        };

        let body: AnyElement = div()
            .id("img-info-scroll")
            .w_full()
            .max_h(px(420.0))
            .overflow_y_scroll()
            .child(animated_body)
            .into_any_element();

        let app_for_tabs = app.clone();
        let tabs = Tabs::new(
            "img-info-tabs",
            vec![
                TabItem::new("container", t_or("mediaInfo.tabs.container", "Container")),
                TabItem::new("color", t_or("mediaInfo.tabs.color", "Color")),
                TabItem::new("exif", t_or("mediaInfo.tabs.exif", "EXIF")),
            ],
        )
        .selected_key(self.image_info_tab.clone())
        .on_change(move |key: SharedString, _w, cx| {
            app_for_tabs.update(cx, |this, cx| {
                this.image_info_tab = key.clone();
                this.fetch_image_info_tab(&key, cx);
            });
        });

        let a_close = app.clone();
        Modal::new("img-full-info-modal", self.show_full_info)
            .max_width(560.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                a_close.update(cx, |this, cx| {
                    this.show_full_info = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w_full()
                    .px(px(6.0))
                    .py(px(4.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(tabs),
                    )
                    .child(ModalBody::new().child(body)),
            )
            .into_any_element()
    }

}


/// lodash `startCase` approximation for EXIF tag keys
/// (`dateTimeOriginal` -> "Date Time Original").
fn start_case(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in key.chars() {
        if ch == '_' || ch == '-' || ch == ' ' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if ch.is_uppercase() && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
        .iter()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + cs.as_str()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

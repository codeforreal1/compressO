//! Watermark settings section, preview drag/resize overlay, dynamic-path
//! live preview, draggable `WatermarkBounds` frame, and SVG raster preview
//! (Tauri 5.0 `WatermarkSection.tsx` + `WatermarkOverlay/index.tsx` +
//! `src/utils/watermark.ts` parity). Video watermark time ranges are
//! edited on the timeline's overlay track, like Tauri's `watermark-trim` row.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    canvas, div, img, px, AnyElement, Context, ElementId, Entity, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ObjectFit, ParentElement, RenderImage, Styled, StyledImage,
    Window,
};

use crate::core::domain::{VideoTrimSegment as WatermarkTimeRange, WatermarkBounds};
use crate::core::host::AppHandle;
use crate::i18n::t_or;
use crate::ui::tokens::{rgba, ThemeTokens};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Divider,
    Image, ImageFit, OverlayRange, Select, SelectOption, Slider, SliderMark, Switch,
};

use super::video_screen::{spawn_row_height_animator, RowAnimState};
use super::video_ui_config::WatermarkUi;
use super::CompressoApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatermarkCorner {
    Nw,
    Ne,
    Sw,
    Se,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundsHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

#[derive(Debug, Clone)]
pub enum WatermarkDrag {
    MoveWatermark {
        grab_x: f64,
        grab_y: f64,
    },
    ResizeWatermark {
        corner: WatermarkCorner,
        start_pos: (f32, f32),
        start_x: f64,
        start_y: f64,
        start_w: f64,
        start_h_frac: f64,
        aspect: f64,
    },
    MoveBounds {
        start_pos: (f32, f32),
        start_bounds: WatermarkBounds,
    },
    ResizeBounds {
        handle: BoundsHandle,
        start_pos: (f32, f32),
        start_bounds: WatermarkBounds,
    },
}

const MIN_BOUNDS_SIZE: f64 = 0.10;
const MIN_WM_WIDTH: f64 = 0.05;

fn normalize_bounds(b: Option<&WatermarkBounds>) -> WatermarkBounds {
    let Some(b) = b else {
        return WatermarkBounds {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
    };
    let x = if b.x.is_finite() { b.x.clamp(0.0, 0.9) } else { 0.0 };
    let y = if b.y.is_finite() { b.y.clamp(0.0, 0.9) } else { 0.0 };
    let w = if b.width.is_finite() {
        b.width.clamp(MIN_BOUNDS_SIZE, (1.0 - x).max(MIN_BOUNDS_SIZE))
    } else {
        1.0 - x
    };
    let h = if b.height.is_finite() {
        b.height.clamp(MIN_BOUNDS_SIZE, (1.0 - y).max(MIN_BOUNDS_SIZE))
    } else {
        1.0 - y
    };
    WatermarkBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

fn fract_abs(v: f64) -> f64 {
    let a = v.abs();
    a - a.floor()
}

fn hash01(step: i64, factor: f64) -> f64 {
    fract_abs((((step + 1) as f64) * factor).sin() * 43758.5453)
}

/// 1:1 port of `separatedJumpPosition` in `src/utils/watermark.ts` (matches `core/ffmpeg.rs`).
fn separated_jump_position(step: i64, seed: f64, start_from_center: bool) -> (f64, f64) {
    if start_from_center && step == 0 {
        return (0.5, 0.5);
    }
    let group = if start_from_center {
        (step - 1).rem_euclid(3)
    } else {
        (step + seed.abs().floor() as i64).rem_euclid(3)
    };
    let pick = if hash01(step, 31.415 + seed * 1.73) >= 0.5 {
        1
    } else {
        0
    };
    let ux = hash01(step, 12.9898 + seed * 1.37);
    let uy = hash01(step, 78.233 + seed * 2.91);
    if group == 0 {
        let base = if pick == 0 { 0.0 } else { 0.72 };
        (base + 0.28 * ux, base + 0.28 * uy)
    } else if group == 1 {
        let rx = (if pick == 0 { 0.72 } else { 0.0 }) + 0.28 * ux;
        let ry = (if pick == 0 { 0.0 } else { 0.72 }) + 0.28 * uy;
        (rx, ry)
    } else {
        (0.42 + 0.16 * ux, 0.42 + 0.16 * uy)
    }
}

fn is_time_in_ranges(time_secs: f64, ranges: Option<&[WatermarkTimeRange]>) -> bool {
    let Some(ranges) = ranges else {
        return true;
    };
    if ranges.is_empty() {
        return true;
    }
    let valid: Vec<&WatermarkTimeRange> = ranges
        .iter()
        .filter(|r| r.start.is_finite() && r.end.is_finite() && r.end > r.start)
        .collect();
    if valid.is_empty() {
        return false;
    }
    let t = if time_secs.is_finite() {
        time_secs.max(0.0)
    } else {
        0.0
    };
    valid
        .iter()
        .any(|r| t >= r.start - 1e-4 && t <= r.end + 1e-4)
}

/// Whether `time_secs` falls in a trimmed-out gap (outside every kept
/// trim segment). Playback skips these regions, but a paused scrub can
/// park the playhead inside one — the watermark must not be drawn for
/// such times in either the resting preview or the watermark editor.
/// Same boundary tolerances as the trim-skip check in the playback
/// poll (`app/mod.rs`).
fn is_time_trimmed_out(time_secs: f64, segments: &[WatermarkTimeRange]) -> bool {
    if segments.is_empty() {
        return false;
    }
    let valid: Vec<&WatermarkTimeRange> = segments
        .iter()
        .filter(|s| s.start.is_finite() && s.end.is_finite() && s.end > s.start)
        .collect();
    if valid.is_empty() {
        return false;
    }
    let t = if time_secs.is_finite() {
        time_secs.max(0.0)
    } else {
        0.0
    };
    !valid
        .iter()
        .any(|s| t >= s.start - 0.05 && t <= s.end + 0.02)
}

struct EvaluatedWatermarkFrame {
    left_frac: f64,
    top_frac: f64,
    visible: bool,
}

/// 1:1 port of `evaluateWatermarkFrame` in `src/utils/watermark.ts`.
fn evaluate_watermark_frame(
    wm: &WatermarkUi,
    allow_dynamic: bool,
    time_secs: f64,
    width_frac: f64,
    height_frac: f64,
) -> EvaluatedWatermarkFrame {
    let clamped_w = width_frac.clamp(0.02, 1.0);
    let clamped_h = height_frac.clamp(0.01, 1.0);
    let in_range = if allow_dynamic {
        is_time_in_ranges(time_secs, wm.time_ranges.as_deref())
    } else {
        true
    };

    if !(allow_dynamic && wm.is_dynamic) {
        return EvaluatedWatermarkFrame {
            left_frac: wm.x.clamp(0.0, (1.0 - clamped_w).max(0.0)),
            top_frac: wm.y.clamp(0.0, (1.0 - clamped_h).max(0.0)),
            visible: in_range,
        };
    }

    let t = if time_secs.is_finite() {
        time_secs.max(0.0)
    } else {
        0.0
    };
    let interval = wm.dynamic_interval.clamp(1.0, 30.0);
    let speed = wm.dynamic_speed.clamp(0.2, 5.0);
    let seed = if wm.dynamic_seed.is_finite() {
        wm.dynamic_seed
    } else {
        1.0
    };
    let mode = if wm.dynamic_mode.is_empty() {
        "randomJump"
    } else {
        wm.dynamic_mode.as_str()
    };
    let start_center = wm.dynamic_start_from_center;

    let mut rx = 0.05;
    let mut ry = 0.05;
    let mut visible = true;

    match mode {
        "bounce" => {
            let px = 8.0 / speed;
            let py = 5.3 / speed;
            let seed_int = seed.abs().floor() as i64;
            let ox = if start_center {
                if seed_int % 2 == 0 { 0.25 } else { 0.75 }
            } else {
                fract_abs(seed * 0.173)
            };
            let oy = if start_center {
                if (seed_int / 2) % 2 == 0 { 0.25 } else { 0.75 }
            } else {
                fract_abs(seed * 0.317)
            };
            let vx = t / px + ox;
            let vy = t / py + oy;
            rx = (2.0 * (vx - (vx + 0.5).floor())).abs();
            ry = (2.0 * (vy - (vy + 0.5).floor())).abs();
        }
        "cornerHop" => {
            let step = (t / interval).floor() as i64;
            if start_center && step == 0 {
                rx = 0.5;
                ry = 0.5;
            } else {
                let col = (hash01(step, 39.346 + seed * 1.93) * 3.0).floor() as i64;
                let is_bottom = (step + seed.abs().floor() as i64).rem_euclid(2) == 1;
                rx = match col {
                    0 => 0.04,
                    1 => 0.5,
                    _ => 0.96,
                };
                ry = if is_bottom { 0.96 } else { 0.04 };
            }
        }
        "pulse" => {
            let step = (t / interval).floor() as i64;
            (rx, ry) = separated_jump_position(step, seed, start_center);
            let cycle_frac = (t % interval) / interval;
            let start_frac = if step == 0 {
                0.0
            } else {
                0.55 * hash01(step, 51.17 + seed * 3.13)
            };
            visible = cycle_frac >= start_frac && cycle_frac <= start_frac + 0.35;
        }
        _ => {
            // randomJump
            let step = (t / interval).floor() as i64;
            (rx, ry) = separated_jump_position(step, seed, start_center);
        }
    }

    let bounds = normalize_bounds(wm.dynamic_bounds.as_ref());
    let eff_w = clamped_w.min(bounds.width);
    let eff_h = clamped_h.min(bounds.height);
    EvaluatedWatermarkFrame {
        left_frac: bounds.x + rx * (bounds.width - eff_w).max(0.0),
        top_frac: bounds.y + ry * (bounds.height - eff_h).max(0.0),
        visible: in_range && visible,
    }
}

/// Decode a raster image (or rasterized SVG PNG) to a bounded <=512px RGBA buffer for fast live saturation preview.
fn decode_watermark_rgba(path: &std::path::Path) -> Option<(Vec<u8>, u32, u32)> {
    let dyn_img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let resized = if w > 512 || h > 512 {
        dyn_img.resize(512, 512, image::imageops::FilterType::Triangle)
    } else {
        dyn_img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    Some((rgba.into_raw(), rw, rh))
}

/// Build a BGRA `RenderImage` with BT.709 luminance saturation (`sat_pct`: 0 = B&W, 100 = normal, 200 = vivid).
fn build_saturated_render_image(rgba: &[u8], w: u32, h: u32, sat_pct: i32) -> Option<Arc<RenderImage>> {
    let sat = (sat_pct.clamp(0, 200) as f32) / 100.0;
    let mut bgra = Vec::with_capacity(rgba.len());
    for px_rgba in rgba.chunks_exact(4) {
        let a = px_rgba[3];
        if a == 0 {
            bgra.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let r = px_rgba[0] as f32;
        let g = px_rgba[1] as f32;
        let b = px_rgba[2] as f32;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let nr = (luma + (r - luma) * sat).clamp(0.0, 255.0) as u8;
        let ng = (luma + (g - luma) * sat).clamp(0.0, 255.0) as u8;
        let nb = (luma + (b - luma) * sat).clamp(0.0, 255.0) as u8;
        bgra.extend_from_slice(&[nb, ng, nr, a]);
    }
    let frame = image::Frame::new(image::RgbaImage::from_raw(w, h, bgra)?);
    Some(Arc::new(RenderImage::new(vec![frame])))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WatermarkTarget {
    Video,
    Image,
}

impl WatermarkTarget {
    pub(crate) fn key(self) -> &'static str {
        match self {
            WatermarkTarget::Video => "video",
            WatermarkTarget::Image => "image",
        }
    }

    pub(crate) fn from_media_kind(kind: crate::core::probe::MediaKind) -> Option<Self> {
        match kind {
            crate::core::probe::MediaKind::Video | crate::core::probe::MediaKind::Audio => {
                Some(WatermarkTarget::Video)
            }
            crate::core::probe::MediaKind::Image => Some(WatermarkTarget::Image),
            crate::core::probe::MediaKind::Document => None,
        }
    }
}

use crate::core::contract::spec::IMAGE_INPUT_EXTENSIONS;

impl CompressoApp {
    fn watermark_get(&self, target: WatermarkTarget) -> Option<&WatermarkUi> {
        match target {
            WatermarkTarget::Video => self.video_config.watermark.as_ref(),
            WatermarkTarget::Image => self.image_config.watermark.as_ref(),
        }
    }

    fn watermark_ensure(&mut self, target: WatermarkTarget) -> &mut WatermarkUi {
        match target {
            WatermarkTarget::Video => self
                .video_config
                .watermark
                .get_or_insert_with(WatermarkUi::default),
            WatermarkTarget::Image => {
                let wm = self
                    .image_config
                    .watermark
                    .get_or_insert_with(WatermarkUi::default);
                wm.is_dynamic = false;
                wm
            }
        }
    }

    pub(crate) fn watermark_enabled(&self, target: WatermarkTarget) -> bool {
        match target {
            WatermarkTarget::Video => self.video_config.enable_watermark,
            WatermarkTarget::Image => self.image_config.enable_watermark,
        }
    }

    /// Show/hide the timeline overlay track carrying the video watermark
    /// time ranges (Tauri's `watermark-trim` row inside the one timeline).
    /// On entry the ranges are seeded from the saved config; the timeline
    /// observer in `mod.rs` writes edits back to
    /// `video_config.watermark.time_ranges`.
    pub(crate) fn sync_watermark_overlay_track(&self, cx: &mut Context<Self>) {
        let is_video_media = self
            .media
            .first()
            .is_some_and(|m| matches!(m.kind, crate::core::probe::MediaKind::Video));
        let desired = self.watermark_edit_mode
            && self.video_config.enable_watermark
            && is_video_media
            && !self.video_config.is_audio_output()
            && !self.is_compressing
            && self.compression_output.is_none();
        let saved_ranges = self
            .video_config
            .watermark
            .as_ref()
            .and_then(|w| w.time_ranges.clone());
        self.timeline_state.update(cx, |tl, cx| {
            if desired && !tl.show_overlay_track {
                let dur = tl.duration.max(0.1);
                let mut seeded: Vec<(f64, f64)> = saved_ranges
                    .unwrap_or_default()
                    .iter()
                    .map(|r| (r.start.clamp(0.0, dur), r.end.clamp(0.0, dur)))
                    .filter(|(s, e)| *e > *s + 0.05)
                    .collect();
                seeded.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                // Clamp overlaps left by duration changes so the model's
                // non-overlap invariant holds from the first edit.
                let mut overlays: Vec<OverlayRange> = Vec::new();
                let mut prev_end = 0.0_f64;
                for (s, e) in seeded {
                    let s = s.max(prev_end);
                    if e <= s + 0.05 {
                        continue;
                    }
                    overlays.push(OverlayRange {
                        id: tl.gen_id("wm"),
                        label: String::new(),
                        start: s,
                        end: e,
                        color_rgb: None,
                    });
                    prev_end = e;
                }
                if overlays.is_empty() {
                    overlays.push(OverlayRange {
                        id: tl.gen_id("wm"),
                        label: String::new(),
                        start: 0.0,
                        end: dur,
                        color_rgb: None,
                    });
                }
                tl.overlays = overlays;
                tl.show_overlay_track = true;
                cx.notify();
            } else if !desired && tl.show_overlay_track {
                tl.show_overlay_track = false;
                cx.notify();
            }
        });
    }

    fn set_watermark_enabled(&mut self, target: WatermarkTarget, v: bool, cx: &mut Context<Self>) {
        match target {
            WatermarkTarget::Video => {
                self.video_config.enable_watermark = v;
            }
            WatermarkTarget::Image => {
                self.image_config.enable_watermark = v;
            }
        }
        if v {
            self.watermark_ensure(target);
            self.set_watermark_edit_mode(target, true, cx);
        } else {
            self.watermark_edit_mode = false;
            self.watermark_drag = None;
            if target == WatermarkTarget::Video {
                if let Some(wm) = self.video_config.watermark.as_mut() {
                    wm.time_ranges = None;
                    wm.dynamic_bounds = None;
                }
                self.sync_watermark_overlay_track(cx);
            }
        }
        cx.notify();
    }

    fn set_watermark_edit_mode(
        &mut self,
        target: WatermarkTarget,
        v: bool,
        cx: &mut Context<Self>,
    ) {
        self.watermark_edit_mode = v;
        if v {
            // Tauri: entering watermark edit exits transform and trim edit modes.
            self.transform_edit_mode = false;
            self.trim_edit_mode = false;
            self.crop_drag = None;
        }
        if target == WatermarkTarget::Video {
            // The watermark editor always previews the transformed frame
            // (no toggle there); re-sync the player filter on enter/exit.
            self.trim_show_transform = true;
            self.sync_video_player_transform();
        }
        self.sync_watermark_overlay_track(cx);
        cx.notify();
    }

    fn pick_watermark_image(&mut self, target: WatermarkTarget, cx: &mut Context<Self>) {
        let exts: Vec<&str> = IMAGE_INPUT_EXTENSIONS
            .iter()
            .copied()
            .filter(|ext| !(target == WatermarkTarget::Image && *ext == "gif"))
            .collect();
        let rx = Self::prompt_filtered_paths(
            t_or("watermark.select", "Select watermark image."),
            true,
            false,
            false,
            &exts,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            let ok = IMAGE_INPUT_EXTENSIONS.contains(&ext.as_str())
                && !(target == WatermarkTarget::Image && ext == "gif");
            let _ = this.update(cx, |app, cx| {
                if !ok {
                    crate::ui::toast::error(
                        cx,
                        t_or("watermark.selectFailed", "Could not select watermark image."),
                    );
                    return;
                }
                let path_str = path.to_string_lossy().to_string();
                app.watermark_ensure(target).image_path = Some(path_str.clone());
                app.set_watermark_edit_mode(target, true, cx);
                app.watermark_dims = None;
                app.watermark_dims_for = String::new();
                app.watermark_svg_preview = None;
                app.watermark_decoded = None;
                if let Some((_, _, old_img)) = app.watermark_sat_render.take() {
                    cx.drop_image(old_img, None);
                }
                // Probe the watermark's dimensions, rasterize SVG if needed, and decode <=512px RGBA for live saturation.
                let bg = cx.background_executor().clone();
                let path_bg = path.clone();
                let is_svg = ext == "svg";
                cx.spawn(async move |this, cx| {
                    let (dims, svg_png, decoded) = bg
                        .spawn(async move {
                            let path_s = path_bg.to_string_lossy().to_string();
                            if is_svg {
                                let dims = crate::sys::fs::get_svg_dimension(&path_s).ok();
                                let png = crate::core::paths::app_cache_dir().and_then(|cache| {
                                    let assets = cache.join("assets");
                                    let _ = std::fs::create_dir_all(&assets);
                                    let mut hasher = DefaultHasher::new();
                                    path_s.hash(&mut hasher);
                                    let out = assets.join(format!(
                                        "wm-svg-preview-{:016x}.png",
                                        hasher.finish()
                                    ));
                                    let comp = crate::core::image::ImageCompressor::new(
                                        &AppHandle::default(),
                                    )
                                    .ok()?;
                                    comp.rasterize_svg_watermark_png(
                                        &path_s,
                                        &out.to_string_lossy(),
                                    )
                                    .ok()
                                    .map(|_| out)
                                });
                                let dec = png.as_deref().and_then(decode_watermark_rgba);
                                (dims, png, dec)
                            } else {
                                let dims = crate::sys::fs::get_image_dimension(&path_s).ok();
                                let dec = decode_watermark_rgba(&path_bg);
                                (dims, None, dec)
                            }
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        let current = match target {
                            WatermarkTarget::Video => app
                                .video_config
                                .watermark
                                .as_ref()
                                .and_then(|w| w.image_path.clone()),
                            WatermarkTarget::Image => app
                                .image_config
                                .watermark
                                .as_ref()
                                .and_then(|w| w.image_path.clone()),
                        };
                        if current == Some(path_str.clone()) {
                            if let Some(d) = dims {
                                app.watermark_dims = Some(d);
                                app.watermark_dims_for = path_str.clone();
                            }
                            if let Some(png) = svg_png {
                                app.watermark_svg_preview = Some((path_str.clone(), png));
                            }
                            if let Some((rgba, dw, dh)) = decoded {
                                app.watermark_decoded = Some((path_str, rgba, dw, dh));
                                app.rebuild_watermark_saturation_render(target, cx);
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn watermark_drag_move(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        let Some(drag) = self.watermark_drag.clone() else {
            return;
        };
        let Some(target) = self
            .media
            .first()
            .and_then(|m| WatermarkTarget::from_media_kind(m.kind))
        else {
            return;
        };
        let (bx, by, bw, bh) = self.watermark_box_cell.get();
        if bw < 10.0 || bh < 10.0 {
            return;
        }
        match drag {
            WatermarkDrag::MoveWatermark { grab_x, grab_y } => {
                let fx = ((pos.0 - bx) / bw) as f64;
                let fy = ((pos.1 - by) / bh) as f64;
                let dims = self.watermark_dims;
                let cur_width = self
                    .watermark_get(target)
                    .map(|w| w.width)
                    .unwrap_or(0.2);
                let h_frac = match dims {
                    Some((iw, ih)) if iw > 0 && ih > 0 => {
                        cur_width * (bw as f64) * (ih as f64 / iw as f64) / bh as f64
                    }
                    _ => cur_width * (bw as f64) * 0.5 / bh as f64,
                };
                let wm = self.watermark_ensure(target);
                wm.x = (fx - grab_x).clamp(0.0, (1.0 - wm.width).max(0.0));
                wm.y = (fy - grab_y).clamp(0.0, (1.0 - h_frac).max(0.0));
            }
            WatermarkDrag::ResizeWatermark {
                corner,
                start_pos,
                start_x,
                start_y,
                start_w,
                start_h_frac,
                aspect,
            } => {
                let dx = ((pos.0 - start_pos.0) / bw) as f64;
                let dy = ((pos.1 - start_pos.1) / bh) as f64;
                let container_aspect = bw as f64 / bh as f64;
                let w_to_h = container_aspect / aspect.max(0.05);
                let is_left = matches!(corner, WatermarkCorner::Nw | WatermarkCorner::Sw);
                let is_top = matches!(corner, WatermarkCorner::Nw | WatermarkCorner::Ne);
                let anchor_r = start_x + start_w;
                let anchor_b = start_y + start_h_frac;
                let max_w_x = if is_left { anchor_r } else { 1.0 - start_x };
                let max_h_y = if is_top { anchor_b } else { 1.0 - start_y };
                let max_w = max_w_x.min(max_h_y / w_to_h).clamp(MIN_WM_WIDTH, 1.0);
                let cand_x = if is_left { start_w - dx } else { start_w + dx };
                let cand_y = if is_top {
                    start_w - dy / w_to_h
                } else {
                    start_w + dy / w_to_h
                };
                let new_w = if dx.abs() >= dy.abs() { cand_x } else { cand_y }
                    .clamp(MIN_WM_WIDTH, max_w);
                let new_h = new_w * w_to_h;
                let new_x = if is_left {
                    (anchor_r - new_w).clamp(0.0, (1.0 - new_w).max(0.0))
                } else {
                    start_x.clamp(0.0, (1.0 - new_w).max(0.0))
                };
                let new_y = if is_top {
                    (anchor_b - new_h).clamp(0.0, (1.0 - new_h).max(0.0))
                } else {
                    start_y.clamp(0.0, (1.0 - new_h).max(0.0))
                };
                let wm = self.watermark_ensure(target);
                wm.width = new_w;
                wm.x = new_x;
                wm.y = new_y;
            }
            WatermarkDrag::MoveBounds {
                start_pos,
                start_bounds,
            } => {
                let dx = ((pos.0 - start_pos.0) / bw) as f64;
                let dy = ((pos.1 - start_pos.1) / bh) as f64;
                let nx = (start_bounds.x + dx).clamp(0.0, (1.0 - start_bounds.width).max(0.0));
                let ny = (start_bounds.y + dy).clamp(0.0, (1.0 - start_bounds.height).max(0.0));
                let wm = self.watermark_ensure(target);
                wm.dynamic_bounds = Some(WatermarkBounds {
                    x: nx,
                    y: ny,
                    width: start_bounds.width,
                    height: start_bounds.height,
                });
            }
            WatermarkDrag::ResizeBounds {
                handle,
                start_pos,
                start_bounds,
            } => {
                let dx = ((pos.0 - start_pos.0) / bw) as f64;
                let dy = ((pos.1 - start_pos.1) / bh) as f64;
                let mut l = start_bounds.x;
                let mut r = start_bounds.x + start_bounds.width;
                let mut t = start_bounds.y;
                let mut b = start_bounds.y + start_bounds.height;
                if matches!(
                    handle,
                    BoundsHandle::W | BoundsHandle::Nw | BoundsHandle::Sw
                ) {
                    l = (start_bounds.x + dx).clamp(0.0, (r - MIN_BOUNDS_SIZE).max(0.0));
                }
                if matches!(
                    handle,
                    BoundsHandle::E | BoundsHandle::Ne | BoundsHandle::Se
                ) {
                    r = (start_bounds.x + start_bounds.width + dx)
                        .clamp((l + MIN_BOUNDS_SIZE).min(1.0), 1.0);
                }
                if matches!(
                    handle,
                    BoundsHandle::N | BoundsHandle::Nw | BoundsHandle::Ne
                ) {
                    t = (start_bounds.y + dy).clamp(0.0, (b - MIN_BOUNDS_SIZE).max(0.0));
                }
                if matches!(
                    handle,
                    BoundsHandle::S | BoundsHandle::Sw | BoundsHandle::Se
                ) {
                    b = (start_bounds.y + start_bounds.height + dy)
                        .clamp((t + MIN_BOUNDS_SIZE).min(1.0), 1.0);
                }
                let wm = self.watermark_ensure(target);
                wm.dynamic_bounds = Some(WatermarkBounds {
                    x: l,
                    y: t,
                    width: (r - l).max(MIN_BOUNDS_SIZE),
                    height: (b - t).max(MIN_BOUNDS_SIZE),
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn watermark_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.watermark_drag.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn rebuild_watermark_saturation_render(
        &mut self,
        target: WatermarkTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(wm) = self.watermark_get(target) else {
            return;
        };
        let Some(path) = wm.image_path.clone() else {
            if let Some((_, _, old_img)) = self.watermark_sat_render.take() {
                cx.drop_image(old_img, None);
            }
            return;
        };
        let sat_pct = wm.saturation.round().clamp(0.0, 200.0) as i32;
        if let Some((ref cached_p, cached_sat, _)) = self.watermark_sat_render {
            if cached_p == &path && cached_sat == sat_pct {
                return;
            }
        }
        let next = self
            .watermark_decoded
            .as_ref()
            .filter(|(p, _, _, _)| p == &path)
            .and_then(|(_, rgba, w, h)| build_saturated_render_image(rgba, *w, *h, sat_pct));
        if let Some(new_img) = next {
            if let Some((_, _, old_img)) =
                self.watermark_sat_render.replace((path, sat_pct, new_img))
            {
                cx.drop_image(old_img, None);
            }
        }
    }

    /// Preview overlay for the watermark (both read-only preview when enabled +
    /// interactive drag/resize + `WatermarkBounds` frame in edit mode).
    pub(crate) fn watermark_overlay(
        &self,
        tokens: &ThemeTokens,
        box_w: f32,
        box_h: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let target = self
            .media
            .first()
            .and_then(|m| WatermarkTarget::from_media_kind(m.kind))?;
        if !self.watermark_enabled(target) {
            return None;
        }
        let wm = self.watermark_get(target)?;
        // Never show any watermark box or boundary frame until an image is selected.
        let image_path = wm.image_path.as_ref()?;
        let editing = self.watermark_edit_mode;
        let allow_dynamic = target == WatermarkTarget::Video;
        let is_dynamic = allow_dynamic && wm.is_dynamic;
        let width_frac = wm.width.clamp(MIN_WM_WIDTH, 1.0);
        let wm_w = (box_w * width_frac as f32).max(1.0);
        let aspect = match self.watermark_dims {
            Some((iw, ih)) if iw > 0 && ih > 0 => iw as f64 / ih as f64,
            _ => 2.0,
        };
        let wm_h = (wm_w / aspect as f32).max(1.0);
        let h_frac = (wm_h as f64 / box_h.max(1.0) as f64).clamp(0.01, 1.0);

        let playhead = if allow_dynamic {
            self.timeline_state.read(cx).current_time
        } else {
            0.0
        };
        let frame = evaluate_watermark_frame(wm, allow_dynamic, playhead, width_frac, h_frac);
        // Trimmed-out times are not in the output, so the watermark must
        // not show there — in the resting preview or the editor. (In
        // static edit the box/handles stay so position can still be
        // adjusted; only the image is suppressed, like dynamic mode.)
        let trimmed_out = allow_dynamic
            && self.video_config.enable_trim
            && self.compression_output.is_none()
            && !self.video_show_original
            && is_time_trimmed_out(playhead, &self.video_config.trim_segments);
        let frame = EvaluatedWatermarkFrame {
            visible: frame.visible && !trimmed_out,
            ..frame
        };
        let left = (frame.left_frac as f32 * box_w).clamp(0.0, (box_w - wm_w).max(0.0));
        let top = (frame.top_frac as f32 * box_h).clamp(0.0, (box_h - wm_h).max(0.0));
        let opacity_f = (wm.opacity / 100.0).clamp(0.0, 1.0) as f32;
        let primary = tokens.primary();

        // Prefer the saturated RenderImage when available (live saturation preview 0..200%);
        // fall back to rasterized SVG PNG or original file path while decoding.
        let sat_render: Option<Arc<RenderImage>> = self
            .watermark_sat_render
            .as_ref()
            .filter(|(p, _, _)| p == image_path)
            .map(|(_, _, img)| img.clone());

        let display_path: Option<PathBuf> = {
            let is_svg = image_path
                .rsplit('.')
                .next()
                .map(|e| e.eq_ignore_ascii_case("svg"))
                .unwrap_or(false);
            if is_svg {
                self.watermark_svg_preview
                    .as_ref()
                    .filter(|(src, png)| src == image_path && png.is_file())
                    .map(|(_, png)| png.clone())
            } else {
                Some(PathBuf::from(image_path))
            }
        };

        let render_wm_content = || -> AnyElement {
            if let Some(ref ri) = sat_render {
                img(ri.clone())
                    .w(px(wm_w))
                    .h(px(wm_h))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else if let Some(ref p) = display_path {
                Image::file(p.clone())
                    .w(wm_w)
                    .h(wm_h)
                    .object_fit(ImageFit::Contain)
                    .into_any_element()
            } else {
                div().w_full().h_full().into_any_element()
            }
        };

        let img_box = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(wm_w))
            .h(px(wm_h))
            .rounded(px(4.0))
            .overflow_hidden()
            .opacity(opacity_f)
            .child(render_wm_content());

        // Read-only preview mode (outside edit mode): just render the watermark cleanly.
        if !editing {
            if !frame.visible {
                return None;
            }
            return Some(
                div()
                    .absolute()
                    .inset_0()
                    .child(img_box)
                    .into_any_element(),
            );
        }

        let cell = self.watermark_box_cell.clone();
        let measurer = canvas(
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
        .inset_0();

        let mut root = div().absolute().inset_0().child(measurer);

        if is_dynamic {
            // Dynamic mode: live animated watermark + Transform-matching crop boundary frame
            // (dimmed outside scrim, crisp 2px white border, rule-of-thirds lines, 8 white handles).
            if frame.visible {
                root = root.child(img_box);
            }
            let bounds = normalize_bounds(wm.dynamic_bounds.as_ref());
            let b_left = (bounds.x as f32 * box_w).clamp(0.0, box_w);
            let b_top = (bounds.y as f32 * box_h).clamp(0.0, box_h);
            let b_w = (bounds.width as f32 * box_w).clamp(16.0, (box_w - b_left).max(16.0));
            let b_h = (bounds.height as f32 * box_h).clamp(16.0, (box_h - b_top).max(16.0));
            let dim_bg = rgba(0, 0, 0, 0.50);
            let white = rgba(255, 255, 255, 1.0);
            let grid_line = rgba(255, 255, 255, 0.40);

            // 4 dimmed scrim panels outside the active boundary (matches Transform crop editor)
            root = root
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w(px(box_w))
                        .h(px(b_top))
                        .bg(dim_bg),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(b_top + b_h))
                        .w(px(box_w))
                        .h(px((box_h - b_top - b_h).max(0.0)))
                        .bg(dim_bg),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(b_top))
                        .w(px(b_left))
                        .h(px(b_h))
                        .bg(dim_bg),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(b_left + b_w))
                        .top(px(b_top))
                        .w(px((box_w - b_left - b_w).max(0.0)))
                        .h(px(b_h))
                        .bg(dim_bg),
                );

            let b_move = bounds.clone();
            let mut bounds_frame = div()
                .id("wm-bounds-frame")
                .absolute()
                .left(px(b_left))
                .top(px(b_top))
                .w(px(b_w))
                .h(px(b_h))
                .border_2()
                .border_color(white)
                .cursor_grab()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.watermark_drag = Some(WatermarkDrag::MoveBounds {
                            start_pos: (f32::from(ev.position.x), f32::from(ev.position.y)),
                            start_bounds: b_move.clone(),
                        });
                        cx.notify();
                    }),
                )
                // Rule-of-thirds grid lines (identical to Transform crop editor)
                .child(
                    div()
                        .absolute()
                        .left(px(b_w / 3.0))
                        .top(px(0.0))
                        .w(px(1.0))
                        .h(px(b_h))
                        .bg(grid_line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(2.0 * b_w / 3.0))
                        .top(px(0.0))
                        .w(px(1.0))
                        .h(px(b_h))
                        .bg(grid_line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(b_h / 3.0))
                        .w(px(b_w))
                        .h(px(1.0))
                        .bg(grid_line),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(2.0 * b_h / 3.0))
                        .w(px(b_w))
                        .h(px(1.0))
                        .bg(grid_line),
                );

            // 8 white square handles (identical to Transform crop editor)
            let handles: [(BoundsHandle, &str, f32, f32); 8] = [
                (BoundsHandle::Nw, "wm-bh-nw", -5.0, -5.0),
                (BoundsHandle::N, "wm-bh-n", b_w * 0.5 - 5.0, -5.0),
                (BoundsHandle::Ne, "wm-bh-ne", b_w - 5.0, -5.0),
                (BoundsHandle::E, "wm-bh-e", b_w - 5.0, b_h * 0.5 - 5.0),
                (BoundsHandle::Se, "wm-bh-se", b_w - 5.0, b_h - 5.0),
                (BoundsHandle::S, "wm-bh-s", b_w * 0.5 - 5.0, b_h - 5.0),
                (BoundsHandle::Sw, "wm-bh-sw", -5.0, b_h - 5.0),
                (BoundsHandle::W, "wm-bh-w", -5.0, b_h * 0.5 - 5.0),
            ];
            for (h_kind, h_id, hx, hy) in handles {
                let b_start = bounds.clone();
                let mut handle_el = div()
                    .id(h_id)
                    .absolute()
                    .left(px(hx))
                    .top(px(hy))
                    .w(px(10.0))
                    .h(px(10.0))
                    .rounded(px(2.0))
                    .bg(white)
                    .border_1()
                    .border_color(rgba(0, 0, 0, 0.35))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.watermark_drag = Some(WatermarkDrag::ResizeBounds {
                                handle: h_kind,
                                start_pos: (
                                    f32::from(ev.position.x),
                                    f32::from(ev.position.y),
                                ),
                                start_bounds: b_start.clone(),
                            });
                            cx.notify();
                        }),
                    );
                // Directional resize cursor per handle position.
                handle_el = match h_kind {
                    BoundsHandle::Nw | BoundsHandle::Se => handle_el.cursor_nwse_resize(),
                    BoundsHandle::Ne | BoundsHandle::Sw => handle_el.cursor_nesw_resize(),
                    BoundsHandle::N | BoundsHandle::S => handle_el.cursor_ns_resize(),
                    BoundsHandle::E | BoundsHandle::W => handle_el.cursor_ew_resize(),
                };
                bounds_frame = bounds_frame.child(handle_el);
            }

            root = root.child(bounds_frame);
            return Some(root.into_any_element());
        }

        // Static edit mode: draggable watermark + 4 corner resize handles.
        let mut wm_edit_box = div()
            .id("wm-static-box")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(wm_w))
            .h(px(wm_h))
            .border_1()
            .border_color(primary)
            .rounded(px(4.0))
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    let (bx, by, bw, bh) = this.watermark_box_cell.get();
                    if bw < 10.0 || bh < 10.0 {
                        return;
                    }
                    let fx = ((f32::from(ev.position.x) - bx) / bw) as f64;
                    let fy = ((f32::from(ev.position.y) - by) / bh) as f64;
                    let (wx, wy) = this
                        .watermark_get(target)
                        .map(|w| (w.x, w.y))
                        .unwrap_or((0.05, 0.05));
                    this.watermark_drag = Some(WatermarkDrag::MoveWatermark {
                        grab_x: (fx - wx).max(0.0),
                        grab_y: (fy - wy).max(0.0),
                    });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w_full()
                    .h_full()
                    .rounded(px(4.0))
                    .overflow_hidden()
                    .opacity(opacity_f)
                    // No image outside the watermark ranges (or in trimmed-out
                    // gaps) — `frame.visible` covers both; the box/handles
                    // stay so the watermark can still be positioned there.
                    .child(if frame.visible {
                        render_wm_content()
                    } else {
                        div().into_any_element()
                    }),
            );

        let corners: [(WatermarkCorner, &str, f32, f32); 4] = [
            (WatermarkCorner::Nw, "wm-ch-nw", -5.0, -5.0),
            (WatermarkCorner::Ne, "wm-ch-ne", wm_w - 5.0, -5.0),
            (WatermarkCorner::Sw, "wm-ch-sw", -5.0, wm_h - 5.0),
            (WatermarkCorner::Se, "wm-ch-se", wm_w - 5.0, wm_h - 5.0),
        ];
        let start_x = frame.left_frac;
        let start_y = frame.top_frac;
        for (c_kind, c_id, cx_p, cy_p) in corners {
            let mut corner_el = div()
                .id(c_id)
                .absolute()
                .left(px(cx_p))
                .top(px(cy_p))
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .bg(rgba(255, 255, 255, 0.96))
                .border_2()
                .border_color(primary)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.watermark_drag = Some(WatermarkDrag::ResizeWatermark {
                            corner: c_kind,
                            start_pos: (
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            ),
                            start_x,
                            start_y,
                            start_w: width_frac,
                            start_h_frac: h_frac,
                            aspect,
                        });
                        cx.notify();
                    }),
                );
            // Directional resize cursor per corner.
            corner_el = match c_kind {
                WatermarkCorner::Nw | WatermarkCorner::Se => corner_el.cursor_nwse_resize(),
                WatermarkCorner::Ne | WatermarkCorner::Sw => corner_el.cursor_nesw_resize(),
            };
            wm_edit_box = wm_edit_box.child(corner_el);
        }

        root = root.child(wm_edit_box);
        Some(root.into_any_element())
    }

    pub(crate) fn render_watermark_section(
        &self,
        target: WatermarkTarget,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
        extra_disabled: bool,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || extra_disabled;
        let enabled = self.watermark_enabled(target);
        let editing = enabled && self.watermark_edit_mode;
        let wm = self.watermark_get(target);
        let file_name: Option<String> = wm.and_then(|w| {
            w.image_path.as_ref().map(|p| {
                p.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(p.as_str())
                    .to_string()
            })
        });
        let width_percent = wm.map(|w| (w.width * 100.0).round() as i64).unwrap_or(20);
        let opacity = wm.map(|w| w.opacity.round() as i64).unwrap_or(100);
        let saturation = wm.map(|w| w.saturation.round() as i64).unwrap_or(100);
        // Settings controls stay disabled until a watermark image is
        // chosen (the enable switch, Edit/Save, and Choose/Change/Clear
        // above them remain governed by `inputs_disabled` only).
        let controls_disabled =
            inputs_disabled || !wm.is_some_and(|w| w.has_image());
        let is_dynamic = target == WatermarkTarget::Video
            && wm.map(|w| w.is_dynamic).unwrap_or(false);
        let dynamic_mode = wm
            .map(|w| w.dynamic_mode.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "randomJump".to_string());
        let dynamic_interval = wm.map(|w| w.dynamic_interval).unwrap_or(3.0);
        let dynamic_speed = wm.map(|w| w.dynamic_speed).unwrap_or(1.0);
        let start_from_center = wm.map(|w| w.dynamic_start_from_center).unwrap_or(true);
        let has_custom_boundary = wm
            .and_then(|w| w.dynamic_bounds.as_ref())
            .is_some_and(|b| b.x > 0.0 || b.y > 0.0 || b.width < 1.0 || b.height < 1.0);

        let a_toggle = app.clone();
        let mut header_row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                Switch::new(
                    match target {
                        WatermarkTarget::Video => "vid-wm-switch",
                        WatermarkTarget::Image => "img-wm-switch",
                    },
                )
                .checked(enabled)
                .disabled(inputs_disabled)
                .on_change(move |v, _w, cx| {
                    a_toggle.update(cx, |this, cx| {
                        this.set_watermark_enabled(target, v, cx);
                    });
                }),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(fg)
                    .flex_1()
                    .min_w(px(0.0))
                    .child(t_or("watermark.title", "Watermark")),
            );
        if enabled {
            let a_edit = app.clone();
            if editing {
                header_row = header_row.child(
                    Button::new(match target {
                        WatermarkTarget::Video => "vid-wm-save",
                        WatermarkTarget::Image => "img-wm-save",
                    })
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Success)
                    .label(t_or("common.save", "Save"))
                    .disabled(inputs_disabled)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.set_watermark_edit_mode(target, false, cx);
                    })),
                );
            } else {
                header_row = header_row.child(
                    Button::new(match target {
                        WatermarkTarget::Video => "vid-wm-edit",
                        WatermarkTarget::Image => "img-wm-edit",
                    })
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
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.set_watermark_edit_mode(target, true, cx);
                    })),
                );
            }
            let _ = a_edit;
        }

        // Collapsible card body (shown only while enabled && editing),
        // using the shared row-height animator pattern.
        let anim_id = match target {
            WatermarkTarget::Video => "wm-sec-anim-video",
            WatermarkTarget::Image => "wm-sec-anim-image",
        };
        let state = window.use_keyed_state(
            ElementId::Name(anim_id.into()),
            cx,
            |_w, _cx| RowAnimState {
                was_enabled: editing,
                gen: 0,
                h: 0.0,
                natural: 0.0,
                animating: false,
            },
        );
        let st = *state.read(cx);
        let flipped = st.was_enabled != editing;
        let natural = if st.natural > 8.5 { st.natural } else { 0.0 };
        let cur_h = if st.animating {
            st.h
        } else if st.was_enabled {
            natural
        } else {
            0.0
        };
        if flipped {
            let gen = st.gen + 1;
            let can_animate = !(editing && natural <= 0.0);
            state.update(cx, |s, _cx| {
                s.was_enabled = editing;
                s.gen = gen;
                s.h = cur_h;
                s.animating = can_animate;
            });
            if can_animate {
                spawn_row_height_animator(
                    state.clone(),
                    gen,
                    cur_h,
                    if editing { natural } else { 0.0 },
                    cx,
                );
            }
        }
        let disp_h = if flipped {
            cur_h
        } else if st.animating {
            st.h
        } else if editing {
            natural
        } else {
            0.0
        };

        let (track_bg, track_border) = crate::ui::glass::glass_track(tokens.dark);
        let a_pick = app.clone();
        let a_clear = app.clone();
        let mut buttons_row = div().w_full().flex().flex_row().gap(px(8.0));
        match &file_name {
            None => {
                buttons_row = buttons_row.child(
                    Button::new("wm-choose-btn")
                        .size(ButtonSize::Xs)
                        .full_width()
                        .label(t_or("watermark.choose", "Choose"))
                        .end_content(
                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                .size(13.0)
                                .color(fg),
                        )
                        .disabled(inputs_disabled)
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.pick_watermark_image(target, cx);
                        })),
                );
            }
            Some(_) => {
                buttons_row = buttons_row
                    .child(
                        div().flex_1().min_w(px(0.0)).child(
                            Button::new("wm-change-btn")
                                .size(ButtonSize::Xs)
                                .full_width()
                                .label(t_or("watermark.change", "Change"))
                                .end_content(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(13.0)
                                        .color(fg),
                                )
                                .disabled(inputs_disabled)
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    this.pick_watermark_image(target, cx);
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().min_w(px(0.0)).child(
                            Button::new("wm-clear-btn")
                                .size(ButtonSize::Xs)
                                .variant(ButtonVariant::Flat)
                                .color(ButtonColor::Danger)
                                .full_width()
                                .label(t_or("queue.clear", "Clear"))
                                .disabled(inputs_disabled)
                                .on_click(move |_ev, _w, cx| {
                                    a_clear.update(cx, |this, cx| {
                                        match target {
                                            WatermarkTarget::Video => {
                                                if let Some(w) =
                                                    this.video_config.watermark.as_mut()
                                                {
                                                    w.image_path = None;
                                                }
                                            }
                                            WatermarkTarget::Image => {
                                                if let Some(w) =
                                                    this.image_config.watermark.as_mut()
                                                {
                                                    w.image_path = None;
                                                }
                                            }
                                        }
                                        this.watermark_dims = None;
                                        this.watermark_dims_for = String::new();
                                        this.watermark_svg_preview = None;
                                        this.watermark_decoded = None;
                                        if let Some((_, _, old_img)) =
                                            this.watermark_sat_render.take()
                                        {
                                            cx.drop_image(old_img, None);
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    );
            }
        }
        let _ = a_pick;

        let a_size = app.clone();
        let a_opacity = app.clone();
        let a_saturation = app.clone();
        let mut card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(px(32.0))
                    .px(px(10.0))
                    .mb(px(12.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(track_border)
                    .bg(track_bg)
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(fg)
                    .child(
                        file_name
                            .clone()
                            .unwrap_or_else(|| {
                                t_or("watermark.noneSelected", "No watermark selected")
                                    .to_string()
                            }),
                    ),
            )
            .child(buttons_row)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(24.0))
                    .pt(px(14.0))
                    .pb(px(12.0))
                    .child(
                        Slider::new("wm-size-slider")
                            .label(t_or("watermark.size", "Size"))
                            .min(5.0)
                            .max(100.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(5.0, "5%"),
                                SliderMark::new(50.0, "50%"),
                                SliderMark::new(100.0, "100%"),
                            ])
                            .value(width_percent as f64)
                            .disabled(controls_disabled)
                            .value_text(format!("{width_percent}%"))
                            .on_change(move |v, _w, cx| {
                                a_size.update(cx, |this, cx| {
                                    let w = this.watermark_ensure(target);
                                    w.width = (v / 100.0).clamp(0.05, 1.0);
                                    w.x = w.x.min((1.0 - w.width).max(0.0));
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Slider::new("wm-opacity-slider")
                            .label(t_or("watermark.opacity", "Opacity"))
                            .min(0.0)
                            .max(100.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(0.0, "0%"),
                                SliderMark::new(50.0, "50%"),
                                SliderMark::new(100.0, "100%"),
                            ])
                            .value(opacity as f64)
                            .disabled(controls_disabled)
                            .value_text(format!("{opacity}%"))
                            .on_change(move |v, _w, cx| {
                                a_opacity.update(cx, |this, cx| {
                                    this.watermark_ensure(target).opacity =
                                        v.round().clamp(0.0, 100.0);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Slider::new("wm-saturation-slider")
                            .label(t_or("watermark.saturation", "Saturation"))
                            .min(0.0)
                            .max(200.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(0.0, t_or("watermark.bw", "B&W")),
                                SliderMark::new(100.0, "100%"),
                                SliderMark::new(200.0, "200%"),
                            ])
                            .value(saturation as f64)
                            .disabled(controls_disabled)
                            .value_text(format!("{saturation}%"))
                            .on_change(move |v, _w, cx| {
                                a_saturation.update(cx, |this, cx| {
                                    this.watermark_ensure(target).saturation =
                                        v.round().clamp(0.0, 200.0);
                                    this.rebuild_watermark_saturation_render(target, cx);
                                    cx.notify();
                                });
                            }),
                    ),
            );

        if target == WatermarkTarget::Video {
            let a_dyn = app.clone();
            let a_dyn_mode = app.clone();
            let a_dyn_speed = app.clone();
            let a_dyn_interval = app.clone();
            let a_dyn_center = app.clone();
            let a_reroll = app.clone();
            let a_reset_bounds = app.clone();

            let mut dyn_body = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .pt(px(12.0));
            if is_dynamic {
                let pattern_options: Vec<SelectOption> = [
                    ("randomJump", "Random Jump", "Jumps to a random position every few seconds"),
                    ("bounce", "Bounce", "Glides smoothly and bounces off video edges"),
                    ("cornerHop", "Corner Hop", "Rotates randomly across edge & corner safe zones"),
                    ("pulse", "Pulse", "Flashes briefly at random times and positions"),
                ]
                .iter()
                .map(|(v, name, desc)| {
                    let key = format!("watermark.patterns.{v}");
                    let dkey = format!("watermark.patternDescriptions.{v}");
                    SelectOption::new(
                        *v,
                        t_or(Box::leak(key.into_boxed_str()), name),
                    )
                    .description(t_or(Box::leak(dkey.into_boxed_str()), desc))
                })
                .collect();
                dyn_body = dyn_body.child(
                    Select::new("wm-dynamic-mode", pattern_options)
                        .label(t_or("watermark.dynamicPattern", "Pattern"))
                        .selected_value(dynamic_mode.clone())
                        .disabled(controls_disabled)
                        .on_change(move |v, _w, cx| {
                            a_dyn_mode.update(cx, |this, cx| {
                                this.watermark_ensure(WatermarkTarget::Video)
                                    .dynamic_mode = v.to_string();
                                cx.notify();
                            });
                        }),
                );
                if dynamic_mode == "bounce" {
                    dyn_body = dyn_body.child(
                        Slider::new("wm-dynamic-speed")
                            .label(t_or("watermark.dynamicSpeed", "Speed"))
                            .min(0.2)
                            .max(3.0)
                            .step(0.1)
                            .marks(vec![
                                SliderMark::new(0.2, "0.2x"),
                                SliderMark::new(1.0, "1x"),
                                SliderMark::new(3.0, "3x"),
                            ])
                            .value(dynamic_speed)
                            .disabled(controls_disabled)
                            .value_text(format!("{dynamic_speed:.1}x"))
                            .on_change(move |v, _w, cx| {
                                a_dyn_speed.update(cx, |this, cx| {
                                    this.watermark_ensure(WatermarkTarget::Video)
                                        .dynamic_speed = v.clamp(0.2, 3.0);
                                    cx.notify();
                                });
                            }),
                    );
                } else {
                    dyn_body = dyn_body.child(
                        Slider::new("wm-dynamic-interval")
                            .label(t_or("watermark.dynamicInterval", "Interval"))
                            .min(1.0)
                            .max(30.0)
                            .step(0.5)
                            .marks(vec![
                                SliderMark::new(1.0, "1s"),
                                SliderMark::new(15.0, "15s"),
                                SliderMark::new(30.0, "30s"),
                            ])
                            .value(dynamic_interval)
                            .disabled(controls_disabled)
                            .value_text(format!(
                                "{}s",
                                if (dynamic_interval - dynamic_interval.round()).abs() < 0.001 {
                                    format!("{}", dynamic_interval.round() as i64)
                                } else {
                                    format!("{dynamic_interval}")
                                }
                            ))
                            .on_change(move |v, _w, cx| {
                                a_dyn_interval.update(cx, |this, cx| {
                                    this.watermark_ensure(WatermarkTarget::Video)
                                        .dynamic_interval = v.clamp(1.0, 30.0);
                                    cx.notify();
                                });
                            }),
                    );
                }
                dyn_body = dyn_body
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Switch::new("wm-dynamic-center")
                                    .size(crate::ui::SwitchSize::Xs)
                                    .checked(start_from_center)
                                    .disabled(controls_disabled)
                                    .on_change(move |v, _w, cx| {
                                        a_dyn_center.update(cx, |this, cx| {
                                            this.watermark_ensure(WatermarkTarget::Video)
                                                .dynamic_start_from_center = v;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(t_or(
                                        "watermark.startFromCenter",
                                        "Start from center",
                                    )),
                            ),
                    )
                    .child({
                        let mut btns = div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                Button::new("wm-reroll-btn")
                                    .size(ButtonSize::Xs)
                                    .variant(ButtonVariant::Flat)
                                    .full_width()
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::Redo)
                                            .size(13.0)
                                            .color(muted),
                                    )
                                    .label(t_or("watermark.reroll", "New random path"))
                                    .disabled(controls_disabled)
                                    .on_click(move |_ev, _w, cx| {
                                        a_reroll.update(cx, |this, cx| {
                                            let w = this
                                                .watermark_ensure(WatermarkTarget::Video);
                                            let prev = w.dynamic_seed;
                                            let nanos = SystemTime::now()
                                                .duration_since(UNIX_EPOCH)
                                                .map(|d| d.subsec_nanos() as f64)
                                                .unwrap_or(1.0);
                                            let mut next = (nanos % 10000.0).floor() + 1.0;
                                            if next == prev {
                                                next = (next % 10000.0) + 1.0;
                                            }
                                            w.dynamic_seed = next;
                                            cx.notify();
                                        });
                                    }),
                            );
                        if has_custom_boundary {
                            btns = btns.child(
                                Button::new("wm-reset-boundary-btn")
                                    .size(ButtonSize::Xs)
                                    .variant(ButtonVariant::Flat)
                                    .color(ButtonColor::Danger)
                                    .full_width()
                                    .label(t_or("watermark.resetBoundary", "Reset boundary"))
                                    .disabled(controls_disabled)
                                    .on_click(move |_ev, _w, cx| {
                                        a_reset_bounds.update(cx, |this, cx| {
                                            this.watermark_ensure(WatermarkTarget::Video)
                                                .dynamic_bounds = None;
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        btns
                    });
            }
            card = card
                .child(Divider::horizontal())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(12.0))
                        .child(
                            Switch::new("wm-dynamic-switch")
                                .size(crate::ui::SwitchSize::Xs)
                                .checked(is_dynamic)
                                .disabled(controls_disabled)
                                .on_change(move |v, _w, cx| {
                                    a_dyn.update(cx, |this, cx| {
                                        let w = this
                                            .watermark_ensure(WatermarkTarget::Video);
                                        w.is_dynamic = v;
                                        if v && w.dynamic_mode.is_empty() {
                                            w.dynamic_mode = "randomJump".to_string();
                                        }
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or(
                                    "watermark.dynamicTitle",
                                    "Dynamic watermark",
                                )),
                        ),
                )
                .child(dyn_body);
        }

        // Animated body wrapper (always mounted, invisible-collapsed).
        let st_meas = state.clone();
        let app_meas = cx.entity();
        let mut body_div = div()
            .relative()
            .w_full()
            .child(card)
            .child(
                canvas(
                    move |b, _w, cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            let changed = st_meas.update(cx, |st, _cx| {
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
        if disp_h <= 0.0 {
            body_div = body_div.invisible();
        }
        let body_gap = if natural > 0.5 {
            8.0 * (disp_h.max(0.0) / natural).clamp(0.0, 1.0)
        } else {
            0.0
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(header_row)
            .child(
                div()
                    .relative()
                    .w_full()
                    .mt(px(body_gap))
                    .h(px(disp_h.max(0.0)))
                    .overflow_hidden()
                    .child(body_div),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: f64, end: f64) -> WatermarkTimeRange {
        WatermarkTimeRange { start, end }
    }

    #[test]
    fn trimmed_out_gaps_hide_watermark_times() {
        // No trim segments -> nothing is trimmed out.
        assert!(!is_time_trimmed_out(15.0, &[]));
        // Full-range single segment -> nothing trimmed out.
        assert!(!is_time_trimmed_out(15.0, &[seg(0.0, 30.0)]));
        assert!(!is_time_trimmed_out(0.0, &[seg(0.0, 30.0)]));

        let segs = [seg(0.0, 10.0), seg(20.0, 30.0)];
        // Kept regions (incl. playback-tolerance edges) are not trimmed out.
        assert!(!is_time_trimmed_out(5.0, &segs));
        assert!(!is_time_trimmed_out(10.01, &segs));
        assert!(!is_time_trimmed_out(19.99, &segs));
        assert!(!is_time_trimmed_out(25.0, &segs));
        // The gap between segments is trimmed out.
        assert!(is_time_trimmed_out(15.0, &segs));
        assert!(is_time_trimmed_out(19.9, &segs));
        // Before the first / after the last kept segment too.
        assert!(is_time_trimmed_out(35.0, &segs));
        let leading = [seg(10.0, 30.0)];
        assert!(is_time_trimmed_out(5.0, &leading));
        assert!(!is_time_trimmed_out(12.0, &leading));
    }
}

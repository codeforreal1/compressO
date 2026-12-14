//! Real-time in-memory BGRA image preview & affine transform engine.
//!
//! Eliminates both the "black flash on open" (caused by GPUI asynchronously
//! decoding full-resolution 12MP+ JPEGs on every new file path) and the
//! "black flash on Straighten / Rotate / Flip" (caused by spawning FFmpeg to
//! write temp files on every slider tick).
//!
//! Instead:
//! - Source images are decoded once on a background thread (respecting EXIF
//!   orientation), downscaled to a crisp preview size (`MAX_PREVIEW_SIDE = 1200`)
//!   and a fast interactive working copy (`MAX_WORK_SIDE = 560`), and converted
//!   to GPUI's native BGRA byte order.
//! - Interactive Straighten, animated Rotate 90°, animated Flip H/V, and
//!   Edited (cropped) previews warp directly in memory using a scanline-stepped
//!   2×2 inverse affine matrix and produce `Arc<gpui_kit::RenderImage>` which
//!   GPUI paints synchronously on the very next frame — zero latency, zero flash.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbaImage};

use super::video_ui_config::CropFractions;

/// Maximum longer side for the crisp resting preview & settled transform.
pub const MAX_PREVIEW_SIDE: u32 = 1200;
/// Maximum longer side for interactive 60-120fps drag / animations.
/// Kept high (`960px`) so Straighten, Rotate, and Flip stay sharp with no
/// visible blurry-to-sharp pop on settle.
pub const MAX_WORK_SIDE: u32 = 960;

/// Pre-decoded source buffers (already in GPUI's BGRA pixel order).
#[derive(Clone)]
pub struct DecodedPreview {
    pub full_bgra: Arc<RgbaImage>,
    pub work_bgra: Arc<RgbaImage>,
    pub full_render: Arc<RenderImage>,
}

/// Parameters for `warp_bgra_to_render`.
#[derive(Clone, Copy, Debug)]
pub struct TransformWarpParams {
    /// Base clockwise rotation in degrees (e.g. `0.0`, `90.0`, `180.0`, `270.0`,
    /// or intermediate animated angles during a 90° rotation spring).
    pub rotate_deg: f32,
    /// Horizontal flip scale (`+1.0` normal, `-1.0` flipped, intermediate during animation).
    pub flip_x: f32,
    /// Vertical flip scale (`+1.0` normal, `-1.0` flipped, intermediate during animation).
    pub flip_y: f32,
    /// Straighten clockwise tilt in degrees (`-45.0..=45.0`).
    pub straighten_deg: f32,
    /// Optional crop inside the rotated+straightened bounding box.
    /// `None` renders the full rotated+straightened canvas (Transform Editor).
    /// `Some(c)` renders the cropped sub-region (Edited Preview).
    pub crop: Option<CropFractions>,
    /// `true` for bilinear filtering (settled crisp frame), `false` for fast
    /// nearest-neighbor during active drag/animation.
    pub bilinear: bool,
}

impl Default for TransformWarpParams {
    fn default() -> Self {
        Self {
            rotate_deg: 0.0,
            flip_x: 1.0,
            flip_y: 1.0,
            straighten_deg: 0.0,
            crop: None,
            bilinear: true,
        }
    }
}

/// Convert an RGBA `RgbaImage` in-place to GPUI's BGRA byte order, clearing
/// RGB channels on fully-transparent pixels (`a == 0`) so GPU linear filtering
/// never bleeds hidden garbage RGB values into semi-transparent edges.
fn rgba_to_bgra_in_place(img: &mut RgbaImage) {
    for px in img.chunks_exact_mut(4) {
        if px[3] == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else {
            px.swap(0, 2);
        }
    }
}

/// Wrap a BGRA `RgbaImage` into an `Arc<RenderImage>` for synchronous GPUI painting.
pub fn bgra_to_render_image(bgra: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]))
}

/// Decode a local image file (applying EXIF orientation if present) into
/// `full_bgra` (<= 1200px), `work_bgra` (<= 560px), and `full_render`.
pub fn load_decoded_preview(path: &Path) -> Option<DecodedPreview> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder).ok();
    let mut dyn_img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(ori) = orientation {
        dyn_img.apply_orientation(ori);
    }

    let (w, h) = dyn_img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }

    let full_dyn = if w.max(h) > MAX_PREVIEW_SIDE {
        dyn_img.resize(MAX_PREVIEW_SIDE, MAX_PREVIEW_SIDE, FilterType::Triangle)
    } else {
        dyn_img
    };

    let (fw, fh) = full_dyn.dimensions();
    let work_dyn = if fw.max(fh) > MAX_WORK_SIDE {
        full_dyn.resize(MAX_WORK_SIDE, MAX_WORK_SIDE, FilterType::Triangle)
    } else {
        full_dyn.clone()
    };

    let mut full_rgba = full_dyn.into_rgba8();
    rgba_to_bgra_in_place(&mut full_rgba);
    let full_render = bgra_to_render_image(full_rgba.clone());

    let mut work_rgba = work_dyn.into_rgba8();
    rgba_to_bgra_in_place(&mut work_rgba);

    Some(DecodedPreview {
        full_bgra: Arc::new(full_rgba),
        work_bgra: Arc::new(work_rgba),
        full_render,
    })
}

/// Compute the rotated+straightened bounding box dimensions matching
/// `ImageUiConfig::displayed_frame_dimensions` and FFmpeg's `rotate=ow=rotw:oh=roth`.
pub fn warped_canvas_size(src_w: f32, src_h: f32, rotate_deg: f32, straighten_deg: f32) -> (f32, f32) {
    let r = rotate_deg.to_radians();
    let (rs, rc) = (r.sin().abs(), r.cos().abs());
    let rw = (src_w * rc + src_h * rs).max(1.0);
    let rh = (src_w * rs + src_h * rc).max(1.0);

    if straighten_deg.abs() < 0.005 {
        return (rw, rh);
    }
    let s = straighten_deg.to_radians();
    let (ss, sc) = (s.sin().abs(), s.cos().abs());
    let bw = (rw * sc + rh * ss).max(1.0);
    let bh = (rw * ss + rh * sc).max(1.0);
    (bw, bh)
}

/// Warp a BGRA source image with exact FFmpeg filter order:
/// `rotate_deg -> flip (flip_x, flip_y) -> straighten_deg -> optional crop`.
///
/// Uses a scanline-stepped 2×2 inverse affine matrix (2 float additions per pixel)
/// so interactive Straighten, Rotate 90° spring, and Flip H/V spring run smoothly
/// at 60–120fps with zero allocations beyond the output frame buffer.
pub fn warp_bgra_to_image(src: &RgbaImage, params: TransformWarpParams) -> RgbaImage {
    let sw = src.width() as f32;
    let sh = src.height() as f32;
    let (bw, bh) = warped_canvas_size(sw, sh, params.rotate_deg, params.straighten_deg);

    // Determine output region in straightened-canvas coordinates [0..bw, 0..bh].
    let (off_x, off_y, out_w_f, out_h_f) = if let Some(c) = params.crop {
        let ox = (c.left as f32 * bw).clamp(0.0, (bw - 1.0).max(0.0));
        let oy = (c.top as f32 * bh).clamp(0.0, (bh - 1.0).max(0.0));
        let ow = (c.width as f32 * bw).clamp(1.0, (bw - ox).max(1.0));
        let oh = (c.height as f32 * bh).clamp(1.0, (bh - oy).max(1.0));
        (ox, oy, ow, oh)
    } else {
        (0.0, 0.0, bw, bh)
    };

    let out_w = (out_w_f.round() as u32).clamp(1, MAX_PREVIEW_SIDE * 2);
    let out_h = (out_h_f.round() as u32).clamp(1, MAX_PREVIEW_SIDE * 2);
    let mut dst_buf = vec![0u8; (out_w as usize) * (out_h as usize) * 4];

    // If a flip animation is momentarily edge-on (|scale| < 0.02), return transparent frame.
    if params.flip_x.abs() < 0.02 || params.flip_y.abs() < 0.02 {
        return RgbaImage::from_raw(out_w, out_h, dst_buf).unwrap();
    }

    // Build inverse 2x2 matrix: M = R(-rotate) * diag(1/flip_x, 1/flip_y) * R(-straighten)
    // Forward rotation in screen coords (y-down, clockwise positive):
    //   x' = x cos(a) - y sin(a)
    //   y' = x sin(a) + y cos(a)
    // Inverse rotation by -a:
    //   x = x' cos(a) + y' sin(a)
    //   y = -x' sin(a) + y' cos(a)
    let sr = params.straighten_deg.to_radians();
    let (ss, sc) = sr.sin_cos();
    let rr = params.rotate_deg.to_radians();
    let (rs, rc) = rr.sin_cos();

    let inv_fx = 1.0 / params.flip_x;
    let inv_fy = 1.0 / params.flip_y;

    // Step 1: A = diag(inv_fx, inv_fy) * R(-straighten)
    let a00 = inv_fx * sc;
    let a01 = inv_fx * ss;
    let a10 = -inv_fy * ss;
    let a11 = inv_fy * sc;

    // Step 2: M = R(-rotate) * A
    let m00 = rc * a00 + rs * a10;
    let m01 = rc * a01 + rs * a11;
    let m10 = -rs * a00 + rc * a10;
    let m11 = -rs * a01 + rc * a11;

    let half_bw = bw * 0.5;
    let half_bh = bh * 0.5;
    let half_sw = sw * 0.5;
    let half_sh = sh * 0.5;
    let scale_x = out_w_f / out_w as f32;
    let scale_y = out_h_f / out_h as f32;

    let step_sx = m00 * scale_x;
    let step_sy = m10 * scale_x;

    let src_raw = src.as_raw();
    let src_w_i = src.width() as i32;
    let src_h_i = src.height() as i32;
    let src_stride = (src_w_i as usize) * 4;

    if !params.bilinear {
        for y in 0..out_h {
            let uy = off_y + (y as f32 + 0.5) * scale_y - half_bh;
            let ux0 = off_x + 0.5 * scale_x - half_bw;
            let mut sx = m00 * ux0 + m01 * uy + half_sw;
            let mut sy = m10 * ux0 + m11 * uy + half_sh;
            let row_offset = (y as usize) * (out_w as usize) * 4;

            for x in 0..out_w as usize {
                let ix = sx.floor() as i32;
                let iy = sy.floor() as i32;
                if ix >= 0 && ix < src_w_i && iy >= 0 && iy < src_h_i {
                    let s_idx = (iy as usize) * src_stride + (ix as usize) * 4;
                    let d_idx = row_offset + x * 4;
                    dst_buf[d_idx..d_idx + 4].copy_from_slice(&src_raw[s_idx..s_idx + 4]);
                }
                sx += step_sx;
                sy += step_sy;
            }
        }
    } else {
        let max_x = src_w_i - 1;
        let max_y = src_h_i - 1;
        for y in 0..out_h {
            let uy = off_y + (y as f32 + 0.5) * scale_y - half_bh;
            let ux0 = off_x + 0.5 * scale_x - half_bw;
            let mut sx = m00 * ux0 + m01 * uy + half_sw - 0.5;
            let mut sy = m10 * ux0 + m11 * uy + half_sh - 0.5;
            let row_offset = (y as usize) * (out_w as usize) * 4;

            for x in 0..out_w as usize {
                if sx >= -0.5 && sx <= max_x as f32 + 0.5 && sy >= -0.5 && sy <= max_y as f32 + 0.5
                {
                    let x0 = sx.floor() as i32;
                    let y0 = sy.floor() as i32;
                    let fx = (sx - x0 as f32).clamp(0.0, 1.0);
                    let fy = (sy - y0 as f32).clamp(0.0, 1.0);
                    let cx0 = x0.clamp(0, max_x) as usize;
                    let cx1 = (x0 + 1).clamp(0, max_x) as usize;
                    let cy0 = y0.clamp(0, max_y) as usize;
                    let cy1 = (y0 + 1).clamp(0, max_y) as usize;

                    let i00 = cy0 * src_stride + cx0 * 4;
                    let i10 = cy0 * src_stride + cx1 * 4;
                    let i01 = cy1 * src_stride + cx0 * 4;
                    let i11 = cy1 * src_stride + cx1 * 4;

                    let w00 = (1.0 - fx) * (1.0 - fy);
                    let w10 = fx * (1.0 - fy);
                    let w01 = (1.0 - fx) * fy;
                    let w11 = fx * fy;

                    let d_idx = row_offset + x * 4;
                    for c in 0..4 {
                        let v = src_raw[i00 + c] as f32 * w00
                            + src_raw[i10 + c] as f32 * w10
                            + src_raw[i01 + c] as f32 * w01
                            + src_raw[i11 + c] as f32 * w11;
                        dst_buf[d_idx + c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                }
                sx += step_sx;
                sy += step_sy;
            }
        }
    }

    RgbaImage::from_raw(out_w, out_h, dst_buf).unwrap()
}

pub fn warp_bgra_to_render(src: &RgbaImage, params: TransformWarpParams) -> Arc<RenderImage> {
    bgra_to_render_image(warp_bgra_to_image(src, params))
}

/// Warp a BGRA source image, swap channels back to RGBA, and save as a PNG file
/// on disk so resting "Show edits" previews stay 100% file-based with 0 RAM buffers.
pub fn save_warped_bgra_as_png(
    src: &RgbaImage,
    params: TransformWarpParams,
    dst_path: &Path,
) -> Result<(), String> {
    let mut img = warp_bgra_to_image(src, params);
    for px in img.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    if let Some(parent) = dst_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    img.save(dst_path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warped_canvas_size_swaps_on_90_and_expands_on_straighten() {
        let (w90, h90) = warped_canvas_size(400.0, 200.0, 90.0, 0.0);
        assert!((w90 - 200.0).abs() < 0.5);
        assert!((h90 - 400.0).abs() < 0.5);

        let (ws, hs) = warped_canvas_size(400.0, 200.0, 0.0, 45.0);
        let expected = (400.0 + 200.0) * std::f32::consts::FRAC_1_SQRT_2;
        assert!((ws - expected).abs() < 1.0);
        assert!((hs - expected).abs() < 1.0);
    }

    #[test]
    fn warp_bgra_identity_and_crop_produce_valid_render_image() {
        let src = RgbaImage::from_pixel(100, 60, image::Rgba([255, 128, 64, 255]));
        let full = warp_bgra_to_render(&src, TransformWarpParams::default());
        assert_eq!(full.size(0).width.0, 100);
        assert_eq!(full.size(0).height.0, 60);

        let cropped = warp_bgra_to_render(
            &src,
            TransformWarpParams {
                rotate_deg: 90.0,
                crop: Some(CropFractions {
                    left: 0.25,
                    top: 0.25,
                    width: 0.5,
                    height: 0.5,
                }),
                ..Default::default()
            },
        );
        assert_eq!(cropped.size(0).width.0, 30);
        assert_eq!(cropped.size(0).height.0, 50);
    }
}

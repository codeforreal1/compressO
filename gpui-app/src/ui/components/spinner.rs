//! CompressO Spinner (`src/components/Spinner/index.tsx` + HeroUI `Spinner`).
//!
//! Smooth continuous 750ms rotating arc drawn via `PathBuilder::stroke` in `Sm` (20px),
//! `Md` (28px), and `Lg` (36px) sizes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gpui_kit::{
    canvas, div, img, px, Animation, AnimationExt, ElementId, Hsla, ImageSource, IntoElement,
    ParentElement, RenderImage, RenderOnce, Styled, Window,
};

use super::progress::paint_arc;
use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpinnerSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl SpinnerSize {
    fn diameter_px(self) -> f32 {
        match self {
            Self::Xs => 14.0,
            Self::Sm => 20.0,
            Self::Md => 28.0,
            Self::Lg => 36.0,
        }
    }

    fn stroke_px(self) -> f32 {
        match self {
            Self::Xs => 1.8,
            Self::Sm => 2.2,
            Self::Md => 2.8,
            Self::Lg => 3.2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum SpinnerColor {
    #[default]
    Primary,
    Default,
    White,
    Danger,
}

impl SpinnerColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Default => tokens.muted_foreground(),
            Self::White => rgba(255, 255, 255, 1.0),
            Self::Danger => tokens.danger(),
        }
    }
}

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: SpinnerSize,
    color: SpinnerColor,
    custom_color: Option<Hsla>,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: SpinnerSize::Md,
            color: SpinnerColor::Primary,
            custom_color: None,
        }
    }

    pub fn size(mut self, size: SpinnerSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: SpinnerColor) -> Self {
        self.color = color;
        self
    }

    pub fn custom_color(mut self, color: Hsla) -> Self {
        self.custom_color = Some(color);
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let side = self.size.diameter_px();
        let stroke_w = self.size.stroke_px();
        let color = self.custom_color.unwrap_or_else(|| self.color.resolve(&tokens));

        div()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(750)).repeat(),
                move |el, delta| {
                    let start = -FRAC_PI_2 + delta * TAU;
                    el.child(
                        canvas(
                            |_b, _w, _cx| {},
                            move |bounds, (), window, _cx| {
                                let cx_p = f32::from(bounds.origin.x)
                                    + f32::from(bounds.size.width) * 0.5;
                                let cy_p = f32::from(bounds.origin.y)
                                    + f32::from(bounds.size.height) * 0.5;
                                let r = (f32::from(bounds.size.width)
                                    .min(f32::from(bounds.size.height))
                                    * 0.5)
                                    - stroke_w * 0.5
                                    - 1.0;
                                // HeroUI spinner: primary arc sweeping ~145 deg
                                paint_arc(
                                    window,
                                    cx_p,
                                    cy_p,
                                    r,
                                    start,
                                    TAU * 0.40,
                                    stroke_w,
                                    color,
                                );
                            },
                        )
                        .size_full(),
                    )
                },
            )
    }
}

/// Size presets for [`CompressionBars`] (3D Voxel Pack compression loader).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum CompressionBarsSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl CompressionBarsSize {
    fn side_px(self) -> f32 {
        match self {
            Self::Sm => 36.0,
            Self::Md => 56.0,
            Self::Lg => 112.0,
        }
    }
}

/// Brand-native indeterminate compression loader ("Voxel Pack"): 8 3D sub-cubes
/// shaded in the app's primary color that smoothly rotate and pack tightly into
/// a dense glowing core, pre-baked into a seamless 60-frame `RenderImage` loop
/// (~0% runtime CPU, 60/120fps silky motion).
#[derive(IntoElement)]
pub struct CompressionBars {
    id: ElementId,
    size: CompressionBarsSize,
    custom_color: Option<Hsla>,
}

impl CompressionBars {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: CompressionBarsSize::Md,
            custom_color: None,
        }
    }

    pub fn size(mut self, size: CompressionBarsSize) -> Self {
        self.size = size;
        self
    }

    #[allow(dead_code)]
    pub fn custom_color(mut self, color: Hsla) -> Self {
        self.custom_color = Some(color);
        self
    }
}

fn hsla_to_rgb_u8(c: Hsla) -> (u8, u8, u8) {
    let rgba = c.to_rgb();
    (
        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

const VOXEL_FRAMES: usize = 60;
const VOXEL_TEX_SIZE: usize = 160;

struct VoxelFrameCache {
    color: (u8, u8, u8),
    frames: Arc<Vec<Arc<RenderImage>>>,
}

static VOXEL_CACHE: OnceLock<Mutex<Option<VoxelFrameCache>>> = OnceLock::new();

fn voxel_frames_for_color(color: (u8, u8, u8)) -> Arc<Vec<Arc<RenderImage>>> {
    let lock = VOXEL_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(ref cached) = *guard {
            if cached.color == color {
                return Arc::clone(&cached.frames);
            }
        }
    }
    let frames: Vec<Arc<RenderImage>> = (0..VOXEL_FRAMES)
        .map(|i| render_voxel_frame(i as f32 / VOXEL_FRAMES as f32, color))
        .collect();
    let frames = Arc::new(frames);
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(VoxelFrameCache {
            color,
            frames: Arc::clone(&frames),
        });
    }
    frames
}

fn render_voxel_frame(t: f32, primary_rgb: (u8, u8, u8)) -> Arc<RenderImage> {
    let w = VOXEL_TEX_SIZE;
    let h = VOXEL_TEX_SIZE;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;
    let scale = w as f32 / 180.0;

    let pr = primary_rgb.0 as f32;
    let pg = primary_rgb.1 as f32;
    let pb = primary_rgb.2 as f32;

    // 0 = expanded, 1 = tightly packed; rotY sweeps 90 deg (exact cube symmetry)
    // so frame N wraps seamlessly back to frame 0 with directional world lighting.
    let pack = 0.5 - 0.5 * (t * TAU).cos();
    let rot_y = t * FRAC_PI_2;
    let rot_x = 0.62 + (t * TAU).sin() * 0.12;
    let (sin_y, cos_y) = rot_y.sin_cos();
    let (sin_x, cos_x) = rot_x.sin_cos();

    // Floating-point RGBA accumulator (straight alpha, converted to BGRA at end).
    let mut buf = vec![0.0f32; w * h * 4];

    // Soft radial ambient glow in primary color behind the voxel cube.
    let glow_r = 56.0 * scale;
    let glow_a = 0.22 + pack * 0.34;
    for y in 0..h {
        let dy = y as f32 + 0.5 - cy;
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < glow_r {
                let u = 1.0 - dist / glow_r;
                let a = glow_a * u * u;
                let idx = (y * w + x) * 4;
                buf[idx] = (pr + 18.0).min(255.0);
                buf[idx + 1] = (pg + 22.0).min(255.0);
                buf[idx + 2] = (pb + 12.0).min(255.0);
                buf[idx + 3] = a;
            }
        }
    }

    let proj = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
        let x1 = x * cos_y - z * sin_y;
        let z1 = x * sin_y + z * cos_y;
        let y2 = y * cos_x - z1 * sin_x;
        let z2 = y * sin_x + z1 * cos_x;
        let s = 260.0 / (260.0 - z2);
        (cx + x1 * s * scale, cy + y2 * s * scale, z2)
    };
    let rot_normal = |nx: f32, ny: f32, nz: f32| -> (f32, f32, f32) {
        let x1 = nx * cos_y - nz * sin_y;
        let z1 = nx * sin_y + nz * cos_y;
        let y2 = ny * cos_x - z1 * sin_x;
        let z2 = ny * sin_x + z1 * cos_x;
        (x1, y2, z2)
    };

    // Fixed world-space directional light (top-front-right) so 90-degree loop is seamless.
    let light = (0.34f32, -0.78f32, 0.52f32);
    let l_len = (light.0 * light.0 + light.1 * light.1 + light.2 * light.2).sqrt();
    let (lx, ly, lz) = (light.0 / l_len, light.1 / l_len, light.2 / l_len);

    const FACE_DEFS: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
        ([0.0, 0.0, -1.0], [[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]]),
        ([1.0, 0.0, 0.0], [[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]]),
        ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]]),
        ([0.0, 1.0, 0.0], [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]]),
    ];

    struct Face {
        pts: [(f32, f32); 4],
        avg_z: f32,
        shade: f32,
    }

    let gap = 22.0 - pack * 11.4;
    let half = 9.6;
    let mut faces: Vec<Face> = Vec::with_capacity(24);

    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0f32, 1.0] {
            for sz in [-1.0f32, 1.0] {
                let (bx, by, bz) = (sx * gap, sy * gap, sz * gap);
                for &(n, verts) in &FACE_DEFS {
                    let p0 = proj(bx + verts[0][0] * half, by + verts[0][1] * half, bz + verts[0][2] * half);
                    let p1 = proj(bx + verts[1][0] * half, by + verts[1][1] * half, bz + verts[1][2] * half);
                    let p2 = proj(bx + verts[2][0] * half, by + verts[2][1] * half, bz + verts[2][2] * half);
                    let p3 = proj(bx + verts[3][0] * half, by + verts[3][1] * half, bz + verts[3][2] * half);
                    let cross = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
                    if cross <= 0.0 {
                        continue;
                    }
                    let (rnx, rny, rnz) = rot_normal(n[0], n[1], n[2]);
                    let ndotl = (rnx * lx + rny * ly + rnz * lz).clamp(-1.0, 1.0);
                    let shade = 0.46 + 0.68 * (ndotl * 0.5 + 0.5);
                    faces.push(Face {
                        pts: [(p0.0, p0.1), (p1.0, p1.1), (p2.0, p2.1), (p3.0, p3.1)],
                        avg_z: (p0.2 + p1.2 + p2.2 + p3.2) * 0.25,
                        shade,
                    });
                }
            }
        }
    }

    faces.sort_by(|a, b| a.avg_z.partial_cmp(&b.avg_z).unwrap_or(std::cmp::Ordering::Equal));

    // Rasterize each quad with analytical sub-pixel anti-aliasing + crisp specular rim.
    for face in &faces {
        let pts = face.pts;
        let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
        let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil().min((w - 1) as f32) as usize;
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil().min((h - 1) as f32) as usize;

        // Precompute inward-pointing unit edge normals (screen-space CW winding).
        let mut edges = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 4];
        for i in 0..4 {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % 4];
            let ex = x1 - x0;
            let ey = y1 - y0;
            let len = (ex * ex + ey * ey).sqrt().max(1e-5);
            // Inward normal for CW screen coordinates (+Y down): (-ey, ex) / len
            edges[i] = (x0, y0, -ey / len, ex / len);
        }

        // Base face color derived from primary RGB; brightens warmly as cubes pack tight.
        let heat = pack * 0.22;
        let fr = (pr * face.shade + (255.0 - pr) * heat).clamp(0.0, 255.0);
        let fg = (pg * face.shade + (240.0 - pg) * heat).clamp(0.0, 255.0);
        let fb = (pb * face.shade + (210.0 - pb) * heat).clamp(0.0, 255.0);

        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px_f = x as f32 + 0.5;
                let mut min_d = f32::INFINITY;
                for &(x0, y0, nx, ny) in &edges {
                    let d = (px_f - x0) * nx + (py - y0) * ny;
                    if d < min_d {
                        min_d = d;
                    }
                }
                if min_d <= -0.75 {
                    continue;
                }
                let cov = (min_d + 0.5).clamp(0.0, 1.0);
                // Crisp warm rim highlight along cube edges.
                let rim = (1.0 - (min_d.max(0.0) / 1.15).clamp(0.0, 1.0)) * 0.28;
                let sr = fr + (255.0 - fr) * rim;
                let sg = fg + (242.0 - fg) * rim;
                let sb = fb + (215.0 - fb) * rim;
                let sa = 0.96 * cov;

                let idx = (y * w + x) * 4;
                let da = buf[idx + 3];
                let out_a = sa + da * (1.0 - sa);
                if out_a > 1e-5 {
                    buf[idx] = (sr * sa + buf[idx] * da * (1.0 - sa)) / out_a;
                    buf[idx + 1] = (sg * sa + buf[idx + 1] * da * (1.0 - sa)) / out_a;
                    buf[idx + 2] = (sb * sa + buf[idx + 2] * da * (1.0 - sa)) / out_a;
                    buf[idx + 3] = out_a;
                }
            }
        }
    }

    // Pack to BGRA for GPUI RenderImage.
    let mut bgra = vec![0u8; w * h * 4];
    for i in 0..(w * h) {
        let s = i * 4;
        bgra[s] = buf[s + 2].round().clamp(0.0, 255.0) as u8;     // B
        bgra[s + 1] = buf[s + 1].round().clamp(0.0, 255.0) as u8; // G
        bgra[s + 2] = buf[s].round().clamp(0.0, 255.0) as u8;     // R
        bgra[s + 3] = (buf[s + 3].clamp(0.0, 1.0) * 255.0).round() as u8; // A
    }
    let rgba_img = image::RgbaImage::from_raw(w as u32, h as u32, bgra).unwrap();
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba_img)]))
}

impl RenderOnce for CompressionBars {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let base_color = self.custom_color.unwrap_or_else(|| tokens.primary());
        let side = self.size.side_px();
        let frames = voxel_frames_for_color(hsla_to_rgb_u8(base_color));

        div()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(2200)).repeat(),
                move |el, delta| {
                    let idx = ((delta * VOXEL_FRAMES as f32).floor() as usize) % VOXEL_FRAMES;
                    el.child(
                        img(ImageSource::Render(Arc::clone(&frames[idx])))
                            .w(px(side))
                            .h(px(side)),
                    )
                },
            )
    }
}

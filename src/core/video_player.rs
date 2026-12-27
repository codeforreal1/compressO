//! Standalone bundled-FFmpeg streaming video player engine for native GPUI.
//!
//! Architecture:
//! - Streams downscaled NV12 or BGRA frames (capped at 1920px long
//!   side and `<= 30fps`) directly from bundled `ffmpeg` into a single latest-frame slot
//!   (`Arc<RenderImage>`), keeping RAM constant and eliminating proxy transcode waits.
//! - Uses `-map 0:V:0` (never `v:0`) so attached cover-art streams are always skipped.
//! - Streams stereo `f32le` PCM audio from bundled `ffmpeg` through native PipeWire or CPAL with
//!   instant atomic mute/unmute.
//! - Coalesced single-worker seek queue (`pending_seek`) so fast timeline scrubbing never spawns
//!   process storms and always lands on the exact final frame when released.
//! - Every lifecycle transition (load, play, pause, seek, EOF, stop, audio fallback, FFmpeg errors)
//!   is logged with the `[video-player]` prefix to `CompressO.log`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod pipewire;
pub(crate) mod packed;

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gpui_kit::RenderImage;

use super::domain::VideoSequenceConfig;
use super::sequence::{build_concat_list, sequence_input_args};

const MAX_PREVIEW_LONG_SIDE: u32 = 1920;
const MAX_PREVIEW_FPS: f64 = 30.0;
const AUDIO_SAMPLE_RATE: u32 = 48_000;
const AUDIO_CHANNELS: usize = 2;

// ---------------------------------------------------------------------------
// NV12 + CVPixelBuffer surface path (macOS default; env overrides for A/B):
// FFmpeg outputs NV12 instead of BGRA; frames are copied into IOSurface-backed
// CVPixelBuffers and painted with gpui-fast's `surface()` element (GPU-side
// YUV conversion/scaling, no sprite-atlas upload, reused read buffer).
// `COMPRESSO_NV12_SPIKE` semantics:
//   unset or =2 → NV12 + VideoToolbox stream decode (default)
//   =1          → NV12 + software decode
//   =0          → legacy BGRA pipe (pre-spike behavior)
// The BGRA latest-frame slot stays empty in NV12 mode; its consumers
// (transform canvas stills, watermark math) do not depend on live BGRA
// frames. Measured on the 4K AV1 test file (15s CPU-time deltas, cap=1600):
// software BGRA ~91% total vs NV12+VT ~72% (child decode 85%→54%).
// ---------------------------------------------------------------------------

fn nv12_spike_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::sync::OnceLock;
        static ENABLED: OnceLock<bool> = OnceLock::new();
        *ENABLED.get_or_init(|| {
            std::env::var_os("COMPRESSO_NV12_SPIKE").map_or(true, |v| v != "0")
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Try VideoToolbox for playback. If device scaling fails, retry with
/// the CPU scaler, then the default decoder. Seeks stay unchanged. Default
/// on macOS; `COMPRESSO_NV12_SPIKE=0` or `=1` disables it.
fn nv12_hw_vt_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("COMPRESSO_NV12_SPIKE").map_or(true, |v| v != "0" && v != "1")
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn frame_buffer_bytes(w: u32, h: u32, nv12: bool) -> usize {
    let px = w as usize * h as usize;
    if nv12 { px * 3 / 2 } else { px * 4 }
}

/// Latest NV12 frame as an IOSurface-backed `CVPixelBuffer` (macOS).
#[cfg(target_os = "macos")]
#[derive(Clone)]
pub struct Nv12Frame {
    pub buffer: objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>,
    pub timestamp_secs: f64,
    pub seq: u64,
    /// Buffer dimensions (pool reuse key; also the published frame size).
    pub w: u32,
    pub h: u32,
}

// CVPixelBuffers are thread-safe reference-counted CF objects.
#[cfg(target_os = "macos")]
unsafe impl Send for Nv12Frame {}
#[cfg(target_os = "macos")]
unsafe impl Sync for Nv12Frame {}

#[cfg(target_os = "macos")]
struct SharedPixelBufferAttrs(
    objc2_core_foundation::CFRetained<
        objc2_core_foundation::CFDictionary<
            objc2_core_foundation::CFString,
            objc2_core_foundation::CFType,
        >,
    >,
);
// CF dictionaries are thread-safe reference-counted objects.
#[cfg(target_os = "macos")]
unsafe impl Sync for SharedPixelBufferAttrs {}
#[cfg(target_os = "macos")]
unsafe impl Send for SharedPixelBufferAttrs {}

#[cfg(target_os = "macos")]
fn nv12_pixel_buffer_attrs() -> &'static objc2_core_foundation::CFDictionary {
    use objc2_core_foundation::{CFDictionary, CFRetained, CFType, Type};
    use std::sync::OnceLock;
    static ATTRS: OnceLock<SharedPixelBufferAttrs> = OnceLock::new();
    let shared = ATTRS.get_or_init(|| {
        let empty_dict: CFRetained<CFDictionary<objc2_core_foundation::CFString, CFType>> =
            CFDictionary::empty();
        let ios_props: CFRetained<CFType> = unsafe { CFRetained::cast_unchecked(empty_dict) };
        let metal_true: CFRetained<CFType> = unsafe {
            CFRetained::cast_unchecked(
                objc2_core_foundation::kCFBooleanTrue
                    .expect("kCFBooleanTrue must exist on macOS")
                    .retain(),
            )
        };
        // SAFETY: these are immutable CFString constants.
        let metal_key = unsafe { objc2_core_video::kCVPixelBufferMetalCompatibilityKey };
        let ios_key = unsafe { objc2_core_video::kCVPixelBufferIOSurfacePropertiesKey };
        SharedPixelBufferAttrs(CFDictionary::from_slices(
            &[metal_key, ios_key],
            &[&*metal_true, &*ios_props],
        ))
    });
    shared.0.as_opaque()
}

#[cfg(target_os = "macos")]
fn create_nv12_pixel_buffer(
    w: u32,
    h: u32,
) -> Option<objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>> {
    use objc2_core_foundation::CFRetained;
    use objc2_core_video::{
        CVPixelBuffer, CVPixelBufferCreate, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    };
    use std::ptr::NonNull;

    let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
    let rc = unsafe {
        CVPixelBufferCreate(
            None,
            w as usize,
            h as usize,
            kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
            Some(nv12_pixel_buffer_attrs()),
            NonNull::new(&mut out)?,
        )
    };
    if rc != 0 || out.is_null() {
        return None;
    }
    Some(unsafe { CFRetained::from_raw(NonNull::new(out)?) })
}

/// Copy NV12 planes from `data` into `pb` (created at the same size).
/// Returns false if the buffer could not be locked for writing.
#[cfg(target_os = "macos")]
fn fill_nv12_pixel_buffer(
    pb: &objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>,
    data: &[u8],
    w: u32,
    h: u32,
) -> bool {
    use objc2_core_video::{
        CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
        CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    };

    let y_size = w as usize * h as usize;
    if data.len() < y_size * 3 / 2 {
        return false;
    }
    let lock_rc = unsafe { CVPixelBufferLockBaseAddress(pb, CVPixelBufferLockFlags(0)) };
    if lock_rc != 0 {
        return false;
    }
    // Plane 0 (Y): rows of `w` bytes from `data[0..y_size]`.
    // Plane 1 (UV interleaved): rows of `w` bytes from `data[y_size..]`.
    for plane in 0..2usize {
        let base = unsafe { CVPixelBufferGetBaseAddressOfPlane(pb, plane) };
        if base.is_null() {
            continue;
        }
        let stride = unsafe { CVPixelBufferGetBytesPerRowOfPlane(pb, plane) };
        let rows = if plane == 0 { h as usize } else { h as usize / 2 };
        let src_off = if plane == 0 { 0 } else { y_size };
        for row in 0..rows {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr().add(src_off + row * w as usize),
                    base.cast::<u8>().add(row * stride),
                    w as usize,
                );
            }
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(pb, CVPixelBufferLockFlags(0)) };
    true
}

/// Latest decoded frame ready for zero-copy GPUI `img(frame.image.clone())` rendering.
#[derive(Clone)]
pub struct VideoFrame {
    pub image: Arc<RenderImage>,
    pub timestamp_secs: f64,
    pub seq: u64,
}

/// Optional live FFmpeg transform filter applied to preview playback & seeks
/// (Rotate, Flip, Straighten, Crop) so `Show edits` plays the transformed video
/// live inside the exact cropped area.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewTransform {
    pub vf_prefix: String,
    pub out_w: u32,
    pub out_h: u32,
}

/// Computes even-aligned preview dimensions capped at `max_long_side` without upscaling.
pub fn compute_preview_dimensions(src_w: u32, src_h: u32, max_long_side: u32) -> (u32, u32) {
    let w = src_w.max(2);
    let h = src_h.max(2);
    let long_side = w.max(h);
    let (scaled_w, scaled_h) = if long_side > max_long_side {
        let scale = f64::from(max_long_side) / f64::from(long_side);
        (
            (f64::from(w) * scale).round() as u32,
            (f64::from(h) * scale).round() as u32,
        )
    } else {
        (w, h)
    };
    let even_w = (scaled_w & !1).max(2);
    let even_h = (scaled_h & !1).max(2);
    (even_w, even_h)
}

fn resolve_bundled_ffmpeg() -> Result<PathBuf, String> {
    crate::core::tool_bundle::resolve_tool_path("ffmpeg")
}

struct ActiveChildren {
    video: Option<Child>,
    audio: Option<Child>,
}

impl ActiveChildren {
    fn kill_all(&mut self) {
        if let Some(mut c) = self.video.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(mut c) = self.audio.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// FFmpeg input description for previewing a folded image sequence instead of
/// its first still frame. Keeping the concat list alive for the engine's
/// lifetime lets every seek/play spawn reuse the same temporary manifest.
#[derive(Clone)]
pub(crate) struct SequencePreviewInput {
    /// Input options preceding `-i`, e.g. `-framerate 30 -start_number 1`
    /// or `-f concat -safe 0`.
    pub(crate) args: Vec<String>,
    /// Actual FFmpeg input: `<dir>/<pattern>` or the temp concat manifest.
    pub(crate) input: PathBuf,
    _concat_guard: Option<Arc<RemoveTempFile>>,
}

struct RemoveTempFile(PathBuf);

impl Drop for RemoveTempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl SequencePreviewInput {
    pub(crate) fn from_config(sequence: &VideoSequenceConfig) -> Option<Self> {
        let (concat_guard, concat_path) = if sequence.input_mode == "concat" {
            let frames = sequence.frames.as_deref()?;
            let dir = super::paths::app_cache_dir()?;
            std::fs::create_dir_all(&dir).ok()?;
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos();
            let path = dir.join(format!(
                "preview-concat-{}-{nanos}.txt",
                std::process::id()
            ));
            std::fs::write(&path, build_concat_list(frames, &sequence.fps)).ok()?;
            let display = path.to_string_lossy().to_string();
            (Some(Arc::new(RemoveTempFile(path))), Some(display))
        } else {
            (None, None)
        };
        let args = sequence_input_args(sequence, concat_path.as_deref());
        let dash_i = args.iter().position(|arg| arg == "-i")?;
        let input = args.get(dash_i + 1)?.clone();
        Some(Self {
            args: args[..dash_i].to_vec(),
            input: PathBuf::from(input),
            _concat_guard: concat_guard,
        })
    }
}

struct SharedPlayer {
    path: PathBuf,
    /// Set when the media is a folded image sequence; overrides `-i <path>` for
    /// both seek and playback streams so the preview animates all frames.
    sequence_input: Mutex<Option<SequencePreviewInput>>,
    duration_secs: f64,
    source_size: (u32, u32),
    preview_cap: AtomicU32,
    visible: AtomicBool,
    preview_fps: f64,
    has_audio: bool,
    audio_only: bool,
    generation: AtomicU64,
    is_playing: AtomicBool,
    is_muted: AtomicBool,
    /// True when no audio stream is active for the current generation (either
    /// the media has no audio, playback isn't running, or `run_audio_stream`
    /// has finished draining its channel and device buffer).
    audio_done: AtomicBool,
    /// A/V sync gate: set once the current generation's first video frame
    /// is stored. The audio thread waits for it (bounded) before starting
    /// the audio stream, so audio cannot lead video by the first-frame
    /// decode latency (notably ~100-300ms with VideoToolbox).
    video_ready: AtomicBool,
    frame_seq: AtomicU64,
    frame_ready: tokio::sync::Notify,
    latest_frame: Mutex<Option<VideoFrame>>,
    /// NV12 path (macOS default): stream NV12 + CVPixelBuffer surfaces instead of BGRA.
    nv12: bool,
    // Cache unsupported paths per source. One incompatible file must not
    // disable acceleration for the next video.
    hw_vt: AtomicBool,
    hw_scale_failed: AtomicBool,
    packed_matrix: Mutex<Option<packed::Matrix>>,
    packed_renderer: std::sync::OnceLock<bool>,
    #[cfg(target_os = "macos")]
    latest_nv12: Mutex<Option<Nv12Frame>>,
    /// FIFO pool of evicted CVPixelBuffers (size-keyed, capped at 6):
    /// buffers return here when evicted from `latest_nv12` and are
    /// reused oldest-first, so a buffer is only refilled several frames
    /// after eviction — long after the renderer consumed it. Avoids an
    /// IOSurface allocation per frame.
    #[cfg(target_os = "macos")]
    nv12_pool: Mutex<std::collections::VecDeque<Nv12Frame>>,
    playback_clock: Mutex<(f64, Option<Instant>)>,
    children: Mutex<ActiveChildren>,
    pending_seek: Mutex<Option<f64>>,
    seek_worker_running: AtomicBool,
    transform: Mutex<Option<PreviewTransform>>,
}

impl SharedPlayer {
    fn current_time_secs(&self) -> f64 {
        let Ok(guard) = self.playback_clock.lock() else {
            return 0.0;
        };
        let (base, started) = *guard;
        let t = match started {
            Some(inst) if self.is_playing.load(Ordering::SeqCst) => {
                base + inst.elapsed().as_secs_f64()
            }
            _ => base,
        };
        t.clamp(0.0, self.duration_secs)
    }

    fn set_clock(&self, time_secs: f64, running: bool) {
        if let Ok(mut guard) = self.playback_clock.lock() {
            *guard = (
                time_secs.clamp(0.0, self.duration_secs),
                if running { Some(Instant::now()) } else { None },
            );
        }
    }

    fn active_dims_and_vf(&self) -> (u32, u32, Option<String>) {
        let cap = self.preview_cap.load(Ordering::Relaxed);
        if let Ok(g) = self.transform.lock() {
            if let Some(ref tf) = *g {
                let (w, h) = compute_preview_dimensions(tf.out_w, tf.out_h, cap);
                return (w, h, Some(tf.vf_prefix.clone()));
            }
        }
        let (width, height) = self.source_size;
        let (w, h) = compute_preview_dimensions(width, height, cap);
        (w, h, None)
    }

    fn store_frame(&self, bytes: Vec<u8>, w: u32, h: u32, timestamp_secs: f64, matrix: Option<packed::Matrix>) {
        let (w, h) = if matrix.is_some() {
            packed::dimensions(w, h).expect("checked before starting stream")
        } else {
            (w, h)
        };
        let Some(buffer) = image::RgbaImage::from_raw(w, h, bytes) else {
            log::warn!("[video-player] Frame buffer size mismatch for {w}x{h}");
            return;
        };
        let mut image = RenderImage::new(vec![image::Frame::new(buffer)]);
        if let Some(matrix) = matrix {
            packed::tag(&mut image, matrix);
        }
        let image = Arc::new(image);
        let seq = self.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut slot) = self.latest_frame.lock() {
            *slot = Some(VideoFrame {
                image,
                timestamp_secs,
                seq,
            });
        }
    }

    /// NV12 store: copy planes into a pooled CVPixelBuffer and publish
    /// it, returning the evicted buffer to the pool for reuse. Borrows
    /// the read buffer so the stream loop can reuse one allocation.
    fn store_frame_nv12(&self, nv12: &[u8], w: u32, h: u32, timestamp_secs: f64) {
        #[cfg(target_os = "macos")]
        {
            // Acquire: oldest pooled buffer at this size, else create.
            let pooled = if let Ok(mut pool) = self.nv12_pool.lock() {
                pool.iter()
                    .position(|f| f.w == w && f.h == h)
                    .and_then(|i| pool.remove(i))
                    .map(|f| f.buffer)
            } else {
                None
            };
            let buffer = match pooled {
                Some(b) => Some(b),
                None => create_nv12_pixel_buffer(w, h),
            };
            let Some(buffer) = buffer else {
                log::warn!("[video-player] NV12 CVPixelBuffer creation failed for {w}x{h}");
                return;
            };
            if !fill_nv12_pixel_buffer(&buffer, nv12, w, h) {
                log::warn!("[video-player] NV12 CVPixelBuffer fill failed for {w}x{h}");
                return;
            }
            let seq = self.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
            if let Ok(mut slot) = self.latest_nv12.lock() {
                let old = slot.replace(Nv12Frame {
                    buffer,
                    timestamp_secs,
                    seq,
                    w,
                    h,
                });
                if let Some(old) = old {
                    if let Ok(mut pool) = self.nv12_pool.lock() {
                        pool.push_back(old);
                        while pool.len() > 6 {
                            pool.pop_front();
                        }
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (nv12, w, h, timestamp_secs);
        }
    }

    fn kill_children(&self) {
        if let Ok(mut ch) = self.children.lock() {
            ch.kill_all();
        }
    }
}

/// Handle to a native FFmpeg streaming video player.
/// Cheap to clone; dropping the last handle automatically kills any active FFmpeg streams.
#[derive(Clone)]
pub struct VideoPlayerEngine {
    shared: Arc<SharedPlayer>,
}

impl VideoPlayerEngine {
    pub fn new(
        path: PathBuf,
        src_w: u32,
        src_h: u32,
        duration_secs: f64,
        src_fps: f64,
        has_audio: bool,
        // Display-tied static cap (caller's measured pane physical size,
        // clamped here to [320, MAX_PREVIEW_LONG_SIDE]; 0 = full cap).
        // Re-measured on play. Live resizes never respawn the stream.
        max_long_side: u32,
    ) -> Self {
        let cap = if max_long_side == 0 {
            MAX_PREVIEW_LONG_SIDE
        } else {
            max_long_side.clamp(320, MAX_PREVIEW_LONG_SIDE)
        };
        let (preview_w, preview_h) = compute_preview_dimensions(src_w, src_h, cap);
        let preview_fps = src_fps.clamp(1.0, MAX_PREVIEW_FPS);
        let duration_secs = duration_secs.max(0.1);
        log::info!(
            "[video-player] Initialized for {} ({}x{} -> preview {}x{} @ {:.1}fps, duration={:.2}s, audio={}, nv12={}, hw_vt={}, cap={})",
            path.display(),
            src_w,
            src_h,
            preview_w,
            preview_h,
            preview_fps,
            duration_secs,
            has_audio,
            nv12_spike_enabled(),
            nv12_hw_vt_enabled(),
            cap
        );
        let engine = Self {
            shared: Arc::new(SharedPlayer {
                path,
                sequence_input: Mutex::new(None),
                duration_secs,
                source_size: (src_w, src_h),
                preview_cap: AtomicU32::new(cap),
                visible: AtomicBool::new(true),
                preview_fps,
                has_audio,
                audio_only: false,
                generation: AtomicU64::new(0),
                is_playing: AtomicBool::new(false),
                is_muted: AtomicBool::new(false),
                audio_done: AtomicBool::new(true),
                video_ready: AtomicBool::new(false),
                frame_seq: AtomicU64::new(0),
                frame_ready: tokio::sync::Notify::new(),
                latest_frame: Mutex::new(None),
                nv12: nv12_spike_enabled(),
                hw_vt: AtomicBool::new(nv12_hw_vt_enabled()),
                hw_scale_failed: AtomicBool::new(false),
                packed_matrix: Mutex::new(None),
                packed_renderer: std::sync::OnceLock::new(),
                #[cfg(target_os = "macos")]
                latest_nv12: Mutex::new(None),
                #[cfg(target_os = "macos")]
                nv12_pool: Mutex::new(std::collections::VecDeque::new()),
                playback_clock: Mutex::new((0.0, None)),
                children: Mutex::new(ActiveChildren {
                    video: None,
                    audio: None,
                }),
                pending_seek: Mutex::new(None),
                seek_worker_running: AtomicBool::new(false),
                transform: Mutex::new(None),
            }),
        };
        // Decode frame 0 up front (paused seek) so the player shows a
        // sharp preview-resolution frame immediately instead of the
        // 480px probe poster stretched to the full player size until
        // playback starts. The poster only covers the brief decode.
        engine.seek_to(0.0);
        engine
    }

    /// Audio-only engine (single audio file preview): no video stream
    /// is spawned; the playback clock runs on wall time from the seek
    /// position while the audio thread streams PCM.
    pub fn audio_only(path: PathBuf, duration_secs: f64) -> Self {
        let duration_secs = duration_secs.max(0.1);
        log::info!(
            "[video-player] Audio-only initialized for {} (duration={:.2}s)",
            path.display(),
            duration_secs
        );
        Self {
            shared: Arc::new(SharedPlayer {
                path,
                sequence_input: Mutex::new(None),
                duration_secs,
                source_size: (1280, 720),
                preview_cap: AtomicU32::new(1280),
                visible: AtomicBool::new(true),
                preview_fps: 30.0,
                has_audio: true,
                audio_only: true,
                generation: AtomicU64::new(0),
                is_playing: AtomicBool::new(false),
                is_muted: AtomicBool::new(false),
                audio_done: AtomicBool::new(true),
                video_ready: AtomicBool::new(false),
                frame_seq: AtomicU64::new(0),
                frame_ready: tokio::sync::Notify::new(),
                latest_frame: Mutex::new(None),
                nv12: false,
                hw_vt: AtomicBool::new(false),
                hw_scale_failed: AtomicBool::new(false),
                packed_matrix: Mutex::new(None),
                packed_renderer: std::sync::OnceLock::new(),
                #[cfg(target_os = "macos")]
                latest_nv12: Mutex::new(None),
                #[cfg(target_os = "macos")]
                nv12_pool: Mutex::new(std::collections::VecDeque::new()),
                playback_clock: Mutex::new((0.0, None)),
                children: Mutex::new(ActiveChildren {
                    video: None,
                    audio: None,
                }),
                pending_seek: Mutex::new(None),
                seek_worker_running: AtomicBool::new(false),
                transform: Mutex::new(None),
            }),
        }
    }

    /// Update the live preview transform (Rotate / Flip / Straighten / Crop).
    /// When `seed_frame` is provided, immediately swaps `latest_frame` on frame 0
    /// so the UI never flashes a stretched previous-aspect frame while FFmpeg seeks.
    pub fn set_transform(
        &self,
        transform: Option<PreviewTransform>,
        seed_frame: Option<Arc<RenderImage>>,
    ) {
        let changed = if let Ok(mut g) = self.shared.transform.lock() {
            if *g != transform {
                *g = transform;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed && !self.shared.audio_only {
            let t = self.shared.current_time_secs();
            if let Some(image) = seed_frame {
                let seq = self.shared.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
                if let Ok(mut slot) = self.shared.latest_frame.lock() {
                    *slot = Some(VideoFrame {
                        image,
                        timestamp_secs: t,
                        seq,
                    });
                }
            }
            if self.shared.is_playing.load(Ordering::SeqCst) {
                self.play_from(t);
            } else {
                self.seek_to(t);
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.shared.path
    }

    pub fn duration_secs(&self) -> f64 {
        self.shared.duration_secs
    }

    pub fn is_playing(&self) -> bool {
        self.shared.is_playing.load(Ordering::SeqCst)
    }

    /// True once the audio stream has finished draining (or if the media has no audio).
    /// Used by the UI poll loop so reaching `duration_secs` on the wall clock does not
    /// call `pause()` and kill CoreAudio while the final 0.5–1.5s of audio is still playing.
    pub fn is_audio_done(&self) -> bool {
        self.shared.audio_done.load(Ordering::SeqCst)
    }

    pub fn is_audio_only(&self) -> bool {
        self.shared.audio_only
    }

    pub fn is_muted(&self) -> bool {
        self.shared.is_muted.load(Ordering::SeqCst)
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.is_muted.store(muted, Ordering::SeqCst);
        log::info!("[video-player] Audio muted={muted}");
    }

    pub fn current_time_secs(&self) -> f64 {
        self.shared.current_time_secs()
    }

    /// Snapshot the measured size on play. Never resize a raw pipe mid-frame.
    pub fn set_preview_cap(&self, cap: u32) {
        self.shared.preview_cap.store(cap.clamp(320, MAX_PREVIEW_LONG_SIDE), Ordering::Relaxed);
    }

    pub fn set_visible(&self, visible: bool) {
        self.shared.visible.store(visible, Ordering::Release);
    }

    pub fn is_visible(&self) -> bool {
        self.shared.visible.load(Ordering::Acquire)
    }

    pub(crate) fn with_preview_format(self, media: &super::probe::ProbedMedia) -> Self {
        if cfg!(any(windows, target_os = "linux")) && self.shared.path == media.path {
            *self.shared.packed_matrix.lock().unwrap() = media.preview_matrix;
        }
        if let Some(sequence) = media.sequence.as_ref() {
            match SequencePreviewInput::from_config(sequence) {
                Some(input) => {
                    log::info!(
                        "[video-player] Sequence preview input ({}) args={:?} input={}",
                        sequence.input_mode,
                        input.args,
                        input.input.display()
                    );
                    *self.shared.sequence_input.lock().unwrap() = Some(input);
                    // `new()` already decoded frame 0 from the first still; redo the
                    // initial seek with the sequence input so playback and seek agree.
                    self.seek_to(0.0);
                }
                None => {
                    log::warn!("[video-player] Failed to configure sequence preview input");
                }
            }
        }
        self
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn configure_renderer(&self, window: &gpui_kit::Window) {
        self.shared.packed_renderer.get_or_init(|| {
            std::env::var_os("COMPRESSO_NV12_SPIKE").is_none_or(|v| v != "0")
                && window.gpu_specs().is_some_and(|gpu| !gpu.is_software_emulated)
        });
    }

    pub fn same_engine(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    /// One pending wake at most, just like the single latest-frame slot.
    pub async fn wait_for_frame(&self) {
        self.shared.frame_ready.notified().await;
    }

    pub fn frame_seq(&self) -> u64 {
        self.shared.frame_seq.load(Ordering::SeqCst)
    }

    pub fn latest_frame(&self) -> Option<VideoFrame> {
        self.shared.latest_frame.lock().ok().and_then(|g| g.clone())
    }

    /// Whether this engine streams NV12/CVPixelBuffer surfaces.
    pub fn nv12_enabled(&self) -> bool {
        self.shared.nv12
    }

    /// Latest CVPixelBuffer surface frame (macOS only).
    #[cfg(target_os = "macos")]
    pub fn latest_nv12_frame(&self) -> Option<Nv12Frame> {
        self.shared.latest_nv12.lock().ok().and_then(|g| g.clone())
    }

    /// Take the last cached frame so the caller can drop its GPU texture via `cx.drop_image`.
    pub fn take_latest_frame(&self) -> Option<Arc<RenderImage>> {
        self.shared
            .latest_frame
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .map(|f| f.image)
    }

    /// Starts streaming video (and audio if present) from `start_secs`.
    pub fn play_from(&self, start_secs: f64) {
        let start = if start_secs >= self.shared.duration_secs - 0.05 {
            0.0
        } else {
            start_secs.clamp(0.0, self.shared.duration_secs)
        };
        if let Ok(mut pending) = self.shared.pending_seek.lock() {
            *pending = None;
        }
        let gen = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.shared.kill_children();
        self.shared.is_playing.store(true, Ordering::SeqCst);
        self.shared
            .audio_done
            .store(!self.shared.has_audio, Ordering::SeqCst);
        // Re-arm the A/V sync gate for this generation (audio-only engines
        // have no video thread, so they start ready).
        self.shared
            .video_ready
            .store(self.shared.audio_only, Ordering::SeqCst);
        // Hold clock at `start` until frame 0 lands so the opening frames don't burst/skip
        // (audio-only: run the wall clock immediately, nobody sets it per frame)
        self.shared.set_clock(start, self.shared.audio_only);

        let ffmpeg = match resolve_bundled_ffmpeg() {
            Ok(p) => p,
            Err(err) => {
                log::error!("[video-player] Bundled ffmpeg unavailable: {err}");
                self.shared.is_playing.store(false, Ordering::SeqCst);
                self.shared.set_clock(start, false);
                return;
            }
        };

        let (width, height, _) = self.shared.active_dims_and_vf();
        log::info!(
            "[video-player] Play start gen={gen} at {:.2}s ({}x{} @ {:.1}fps)",
            start,
            width,
            height,
            self.shared.preview_fps
        );

        if !self.shared.audio_only {
            let shared_v = self.shared.clone();
            let ffmpeg_v = ffmpeg.clone();
            std::thread::Builder::new()
                .name(format!("compresso-vid-{gen}"))
                .spawn(move || run_video_stream(shared_v, ffmpeg_v, gen, start))
                .ok();
        }

        if self.shared.has_audio {
            let shared_a = self.shared.clone();
            let ffmpeg_a = ffmpeg;
            std::thread::Builder::new()
                .name(format!("compresso-aud-{gen}"))
                .spawn(move || run_audio_stream(shared_a, ffmpeg_a, gen, start))
                .ok();
        }
    }

    /// Pauses playback immediately and kills active FFmpeg stream processes (0% idle CPU).
    pub fn pause(&self) {
        let cur = self.shared.current_time_secs();
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.is_playing.store(false, Ordering::SeqCst);
        self.shared.audio_done.store(true, Ordering::SeqCst);
        self.shared.set_clock(cur, false);
        self.shared.kill_children();
        log::info!("[video-player] Paused at {:.2}s", cur);
    }

    /// Stops playback completely (called when clearing selection or starting compression).
    pub fn stop(&self) {
        if let Ok(mut pending) = self.shared.pending_seek.lock() {
            *pending = None;
        }
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.is_playing.store(false, Ordering::SeqCst);
        self.shared.audio_done.store(true, Ordering::SeqCst);
        self.shared.set_clock(0.0, false);
        self.shared.kill_children();
        log::info!("[video-player] Stopped");
    }

    /// Coalesced seek: pauses active playback and schedules a single-worker frame decode at
    /// `time_secs`. Rapid timeline scrubbing never spawns multiple concurrent FFmpeg processes
    /// and always finishes on the exact final timestamp.
    pub fn seek_to(&self, time_secs: f64) {
        let target = time_secs.clamp(0.0, self.shared.duration_secs);
        if self.shared.audio_only {
            // No frame to decode: restart the audio stream at the
            // target when playing, otherwise just move the clock.
            if self.is_playing() {
                self.play_from(target);
            } else {
                self.shared.set_clock(target, false);
            }
            return;
        }
        if self.is_playing() {
            self.shared.generation.fetch_add(1, Ordering::SeqCst);
            self.shared.is_playing.store(false, Ordering::SeqCst);
            self.shared.kill_children();
        }
        self.shared.set_clock(target, false);
        if let Ok(mut pending) = self.shared.pending_seek.lock() {
            *pending = Some(target);
        }

        // Only one seek worker thread ever runs at a time
        if self
            .shared
            .seek_worker_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let ffmpeg = match resolve_bundled_ffmpeg() {
            Ok(p) => p,
            Err(err) => {
                self.shared.seek_worker_running.store(false, Ordering::SeqCst);
                log::error!("[video-player] Seek failed (bundled ffmpeg unavailable): {err}");
                return;
            }
        };

        let shared = self.shared.clone();
        std::thread::Builder::new()
            .name("compresso-seek-worker".to_string())
            .spawn(move || run_seek_worker(shared, ffmpeg))
            .ok();
    }
}

impl Drop for SharedPlayer {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.is_playing.store(false, Ordering::SeqCst);
        self.kill_children();
        log::info!("[video-player] Engine dropped for {}", self.path.display());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewBackend {
    Default,
    VideoToolbox,
    VideoToolboxScale,
    D3D11Scale,
    #[cfg(target_os = "linux")]
    Vaapi(linux::Device),
}

impl SharedPlayer {
    fn preview_backend(&self, _ffmpeg: &Path, width: u32, height: u32, transformed: bool) -> PreviewBackend {
        let (src_w, src_h) = self.source_size;
        let downscale = !transformed
            && src_w.max(src_h) > width.max(height)
            && !self.hw_scale_failed.load(Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        if downscale {
            return linux::backend(_ffmpeg);
        }
        if cfg!(windows) && downscale {
            PreviewBackend::D3D11Scale
        } else if !self.hw_vt.load(Ordering::Relaxed) {
            PreviewBackend::Default
        } else if self.nv12 && downscale {
            PreviewBackend::VideoToolboxScale
        } else {
            PreviewBackend::VideoToolbox
        }
    }

    fn disable_backend(&self, backend: PreviewBackend) {
        match backend {
            PreviewBackend::VideoToolboxScale | PreviewBackend::D3D11Scale => {
                self.hw_scale_failed.store(true, Ordering::Relaxed);
            }
            #[cfg(target_os = "linux")]
            PreviewBackend::Vaapi(_) => self.hw_scale_failed.store(true, Ordering::Relaxed),
            PreviewBackend::VideoToolbox => self.hw_vt.store(false, Ordering::Relaxed),
            PreviewBackend::Default => {}
        }
    }
}

fn spawn_video_ffmpeg(
    ffmpeg: &Path,
    path: &Path,
    start_secs: f64,
    w: u32,
    h: u32,
    fps: f64,
    vf_prefix: Option<&str>,
    single_frame: bool,
    nv12: bool,
    backend: PreviewBackend,
    sequence_input: Option<&SequencePreviewInput>,
) -> std::io::Result<Child> {
    let mut cmd = super::tools::command_for_path(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    // Image sequences are decoded by the image2 / concat demuxer; hardware
    // decoders (D3D11Scale / VideoToolbox) have no format to accelerate there.
    if sequence_input.is_none() {
        cmd.arg("-hwaccel");
        match backend {
            // Avoid auto on Linux. Unavailable driver libraries can abort FFmpeg.
            PreviewBackend::Default => {
                cmd.arg(if cfg!(target_os = "linux") { "none" } else { "auto" });
            }
            PreviewBackend::VideoToolbox => {
                cmd.arg("videotoolbox");
            }
            PreviewBackend::VideoToolboxScale => {
                cmd.args(["videotoolbox", "-hwaccel_output_format", "videotoolbox_vld"]);
            }
            PreviewBackend::D3D11Scale => {
                cmd.args(["d3d11va", "-hwaccel_output_format", "d3d11"]);
            }
            #[cfg(target_os = "linux")]
            PreviewBackend::Vaapi(device) => {
                device.configure(&mut cmd);
                // Stop on the first decode error instead of scanning an unsupported file.
                cmd.args([
                    "vaapi", "-hwaccel_device", &device.path(),
                    "-hwaccel_output_format", "vaapi", "-xerror",
                ]);
            }
        }
    }
    cmd.args(["-threads", "2"]);
    if let Some(seq) = sequence_input {
        // Sequence input options must precede `-i`; `-ss` after `-i` performs
        // an accurate decode-and-discard seek on image2 / concat demuxers.
        cmd.args(&seq.args);
        cmd.args(["-i"]);
        cmd.arg(&seq.input);
        cmd.args(["-ss", &format!("{start_secs:.3}")]);
    } else {
        cmd.args(["-ss", &format!("{start_secs:.3}"), "-i"]);
        cmd.arg(path);
    }
    cmd.args(["-map", "0:V:0", "-an", "-sn", "-dn"]);
    let scale_part = match backend {
        PreviewBackend::VideoToolboxScale => format!("scale_vt=w={w}:h={h},hwdownload,format=nv12"),
        PreviewBackend::D3D11Scale => {
            format!("scale_d3d11=width={w}:height={h}:format=nv12,hwdownload,format=nv12")
        }
        #[cfg(target_os = "linux")]
        PreviewBackend::Vaapi(_) => linux::scale(w, h, nv12),
        _ => format!("scale={w}:{h}:flags=fast_bilinear"),
    };
    let scale_part = if !nv12 && matches!(backend, PreviewBackend::D3D11Scale) {
        format!("{scale_part},format=bgra")
    } else {
        scale_part
    };
    // fps-drop BEFORE scaling: on >30fps sources this halves the number
    // of frames the CPU scaler touches (no-op at <=30fps).
    let vf = match (vf_prefix.filter(|s| !s.is_empty()), single_frame) {
        (Some(p), true) => format!("{p},{scale_part}"),
        (Some(p), false) => format!("{p},fps={fps:.3},{scale_part}"),
        (None, true) => scale_part,
        (None, false) => format!("fps={fps:.3},{scale_part}"),
    };
    if single_frame {
        cmd.args(["-frames:v", "1", "-vf", &vf]);
    } else {
        cmd.args(["-vf", &vf]);
    }
    cmd.args([
        "-f",
        "rawvideo",
        "-pix_fmt",
        if nv12 { "nv12" } else { "bgra" },
        "pipe:1",
    ]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if single_frame { Stdio::null() } else { Stdio::piped() });
    cmd.spawn()
}

fn run_seek_worker(shared: Arc<SharedPlayer>, ffmpeg: PathBuf) {
    loop {
        let next_time = shared.pending_seek.lock().ok().and_then(|mut g| g.take());
        let Some(time_secs) = next_time else {
            shared.seek_worker_running.store(false, Ordering::SeqCst);
            // Re-check in case a seek arrived right before clearing the flag
            let raced = shared
                .pending_seek
                .lock()
                .ok()
                .is_some_and(|g| g.is_some());
            if raced
                && shared
                    .seek_worker_running
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                continue;
            }
            break;
        };

        if shared.is_playing.load(Ordering::SeqCst) {
            continue;
        }

        let started = Instant::now();
        let (w, h, vf_prefix) = shared.active_dims_and_vf();
        let sequence_input = shared.sequence_input.lock().unwrap().clone();
        let mut child = match spawn_video_ffmpeg(
            &ffmpeg,
            &shared.path,
            time_secs,
            w,
            h,
            shared.preview_fps,
            vf_prefix.as_deref(),
            true,
            shared.nv12,
            // Seeks always decode in software. VT session setup +
            // decode-from-keyframe made single-frame seeks ~3-25x slower
            // (measured 986ms mid-file vs ~38ms SW at t=0); one frame in
            // software is cheap, and playback (the long-running stream)
            // keeps the VT savings.
            PreviewBackend::Default,
            sequence_input.as_ref(),
        ) {
            Ok(c) => c,
            Err(err) => {
                log::error!("[video-player] Failed to spawn seek ffmpeg: {err}");
                continue;
            }
        };

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        };
        let mut reader = BufReader::with_capacity(256 * 1024, stdout);
        let frame_bytes = frame_buffer_bytes(w, h, shared.nv12);
        let mut buf = vec![0u8; frame_bytes];
        let ok = reader.read_exact(&mut buf).is_ok();
        let _ = child.wait();

        if !shared.is_playing.load(Ordering::SeqCst) && ok {
            if shared.nv12 {
                shared.store_frame_nv12(&buf, w, h, time_secs);
            } else {
                shared.store_frame(buf, w, h, time_secs, None);
            }
            log::info!(
                "[video-player] Seeked frame at {:.2}s in {}ms",
                time_secs,
                started.elapsed().as_millis()
            );
        }
    }
}

// Keep presenting occasionally even when decode is persistently slower than real time.
fn skip_late_frame(lateness: Duration, interval: Duration, consecutive_skips: u8) -> bool {
    lateness >= interval && consecutive_skips < 2
}

enum StreamEnd {
    Done,
    Retry,
    ResumeAtClock,
}

fn run_video_stream(shared: Arc<SharedPlayer>, ffmpeg: PathBuf, gen: u64, mut start_secs: f64) {
    // Only the first decoder starts the clock. On reveal, seek the video pipe
    // to the still-running audio clock without restarting the audio process.
    let mut resumed_at = None;
    loop {
        if shared.generation.load(Ordering::SeqCst) != gen {
            return;
        }
        match stream_until_hidden(&shared, &ffmpeg, gen, start_secs, resumed_at) {
            StreamEnd::Done => return,
            StreamEnd::Retry => continue,
            StreamEnd::ResumeAtClock => {}
        }
        while !shared.visible.load(Ordering::Acquire) {
            if shared.generation.load(Ordering::SeqCst) != gen {
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        resumed_at = Some(Instant::now());
        start_secs = shared.current_time_secs();
        if start_secs >= shared.duration_secs {
            return;
        }
    }
}

fn stream_until_hidden(
    shared: &SharedPlayer,
    ffmpeg: &Path,
    gen: u64,
    start_secs: f64,
    resumed_at: Option<Instant>,
) -> StreamEnd {
    let (w, h, vf_prefix) = shared.active_dims_and_vf();
    if shared.generation.load(Ordering::SeqCst) != gen {
        return StreamEnd::Done;
    }
    let matrix = if shared.packed_renderer.get() == Some(&true)
        && vf_prefix.is_none() && packed::dimensions(w & !3, h).is_some()
    {
        *shared.packed_matrix.lock().unwrap()
    } else {
        None
    };
    // Four bytes per texel. Round only the playback pipe, never the
    // display bounds, source dimensions, seek frames or export settings.
    let w = if matrix.is_some() { w & !3 } else { w };
    let sequence_input = shared.sequence_input.lock().unwrap().clone();
    let backend = if sequence_input.is_some() {
        PreviewBackend::Default
    } else {
        shared.preview_backend(ffmpeg, w, h, vf_prefix.is_some())
    };
    if shared.generation.load(Ordering::SeqCst) != gen {
        return StreamEnd::Done;
    }
    let nv12 = shared.nv12 || matrix.is_some();
    log::info!("[video-player] Playback backend {backend:?} gen={gen} size={w}x{h} nv12={nv12} matrix={matrix:?}");
    let mut child = match spawn_video_ffmpeg(
        ffmpeg,
        &shared.path,
        start_secs,
        w,
        h,
        shared.preview_fps,
        vf_prefix.as_deref(),
        false,
        nv12,
        backend,
        sequence_input.as_ref(),
    ) {
        Ok(c) => c,
        Err(err) => {
            log::error!("[video-player] Failed to spawn video stream ffmpeg: {err}");
            shared.is_playing.store(false, Ordering::SeqCst);
            return StreamEnd::Done;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return StreamEnd::Done;
    };
    // A failed hardware decoder can flood stderr before producing frame zero.
    // Drain concurrently so neither EOF nor the software retry waits on a full pipe.
    if let Some(mut stderr) = child.stderr.take() {
        let _ = std::thread::Builder::new()
            .name("compresso-preview-errors".into())
            .spawn(move || {
                let mut details = Vec::new();
                let _ = stderr.by_ref().take(4096).read_to_end(&mut details);
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
                if !details.is_empty() {
                    log::warn!("[video-player] {backend:?}: {}", String::from_utf8_lossy(&details).trim());
                }
            });
    }

    {
        let mut ch = shared.children.lock().unwrap_or_else(|e| e.into_inner());
        if shared.generation.load(Ordering::SeqCst) != gen {
            let _ = child.kill();
            let _ = child.wait();
            return StreamEnd::Done;
        }
        ch.video = Some(child);
    }

    let mut reader = BufReader::with_capacity(256 * 1024, stdout);
    let frame_bytes = frame_buffer_bytes(w, h, nv12);
    let frame_interval = Duration::from_secs_f64(1.0 / shared.preview_fps.max(1.0));
    let mut stream_start = resumed_at;
    let mut skipped = 0;
    let mut hidden_since = None;
    let mut frame_index: u64 = 0;
    // Reused across frames; the NV12 store borrows it (the BGRA store takes
    // ownership, so that path swaps in a fresh buffer after each frame).
    let mut buf = vec![0u8; frame_bytes];

    loop {
        if shared.generation.load(Ordering::SeqCst) != gen {
            break;
        }
        // Ignore brief occlusions. Let the first frame through to start audio.
        if frame_index > 0 && !shared.visible.load(Ordering::Acquire) {
            if hidden_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(200) {
                if let Ok(mut ch) = shared.children.lock() {
                    if shared.generation.load(Ordering::SeqCst) != gen {
                        return StreamEnd::Done;
                    }
                    if let Some(mut child) = ch.video.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                return StreamEnd::ResumeAtClock;
            }
        } else {
            hidden_since = None;
        }
        match reader.read_exact(&mut buf) {
            Ok(()) => {
                if shared.generation.load(Ordering::SeqCst) != gen {
                    break;
                }
                // Start wall-clock pacing only once frame 0 arrives (avoids startup burst on 4K MKV)
                let started = *stream_start.get_or_insert_with(|| {
                    shared.set_clock(start_secs, true);
                    Instant::now()
                });
                // Pace to the frame's target time, sleeping in <=80ms
                // increments so a pause/seek is still seen promptly.
                // (Sleeping only once per frame at the 80ms cap raced
                // low-fps sources — e.g. 2fps — through EOF in ~1s.)
                let target_elapsed = frame_interval.mul_f64(frame_index as f64);
                while target_elapsed > started.elapsed() {
                    if shared.generation.load(Ordering::SeqCst) != gen {
                        break;
                    }
                    let remaining = target_elapsed.saturating_sub(started.elapsed());
                    if remaining <= Duration::from_millis(2) {
                        break;
                    }
                    std::thread::sleep(remaining.min(Duration::from_millis(80)));
                }
                if shared.generation.load(Ordering::SeqCst) != gen {
                    return StreamEnd::Done;
                }
                if frame_index > 0 && (hidden_since.is_some()
                    || skip_late_frame(started.elapsed().saturating_sub(target_elapsed), frame_interval, skipped))
                {
                    skipped = skipped.saturating_add(1);
                    frame_index += 1;
                    continue;
                }
                skipped = 0;
                let ts = (start_secs + frame_index as f64 / shared.preview_fps)
                    .min(shared.duration_secs);
                if shared.nv12 {
                    shared.store_frame_nv12(&buf, w, h, ts);
                } else {
                    let owned = std::mem::take(&mut buf);
                    shared.store_frame(owned, w, h, ts, matrix);
                    buf = vec![0u8; frame_bytes];
                }
                shared.frame_ready.notify_one();
                if frame_index == 0 {
                    // Release the audio gate: both timelines start together.
                    shared.video_ready.store(true, Ordering::SeqCst);
                }
                frame_index += 1;
            }
            Err(_) => {
                // Reap just this generation's video process. Audio can
                // continue past video EOF or through a scaler fallback.
                let mut child = {
                    let mut ch = shared.children.lock().unwrap_or_else(|e| e.into_inner());
                    if shared.generation.load(Ordering::SeqCst) != gen {
                        return StreamEnd::Done;
                    }
                    let Some(child) = ch.video.take() else {
                        return StreamEnd::Done;
                    };
                    child
                };
                let success = child.wait().is_ok_and(|status| status.success());
                if shared.generation.load(Ordering::SeqCst) != gen {
                    return StreamEnd::Done;
                }
                if (backend != PreviewBackend::Default || matrix.is_some()) && (!success || frame_index == 0) {
                    if backend == PreviewBackend::Default {
                        *shared.packed_matrix.lock().unwrap() = None;
                    }
                    // The actual graph is the capability probe, including
                    // decoder, pixel format, hardware filter and download.
                    shared.disable_backend(backend);
                    log::warn!("[video-player] {backend:?} failed, retrying with fallback");
                    return if stream_start.is_some() {
                        StreamEnd::ResumeAtClock
                    } else {
                        StreamEnd::Retry
                    };
                }
                log::info!("[video-player] Reached EOF gen={gen} after {frame_index} frame(s)");
                break;
            }
        }
    }
    StreamEnd::Done
}

struct AudioRenderer {
    shared: Arc<SharedPlayer>,
    gen: u64,
    rx: crossbeam_channel::Receiver<Vec<f32>>,
    pending: Vec<f32>,
    pos: usize,
}

impl AudioRenderer {
    fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        if self.shared.generation.load(Ordering::Relaxed) != self.gen
            || !self.shared.is_playing.load(Ordering::Relaxed)
        {
            return;
        }
        let muted = self.shared.is_muted.load(Ordering::Relaxed);
        let mut written = 0;
        while written < out.len() {
            if self.pos == self.pending.len() {
                let Ok(chunk) = self.rx.try_recv() else { break };
                self.pending = chunk;
                self.pos = 0;
            }
            let n = (self.pending.len() - self.pos).min(out.len() - written);
            if !muted {
                out[written..written + n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
            }
            self.pos += n;
            written += n;
        }
    }
}

fn start_default_audio(mut renderer: AudioRenderer) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        log::warn!("[video-player] No default audio output device; playing video muted");
        return None;
    };
    let config = cpal::StreamConfig {
        channels: AUDIO_CHANNELS as u16,
        sample_rate: cpal::SampleRate(AUDIO_SAMPLE_RATE),
        buffer_size: cpal::BufferSize::Default,
    };
    let stream = device
        .build_output_stream(
            &config,
            move |out: &mut [f32], _| renderer.fill(out),
            |err| log::warn!("[video-player] Audio output stream error: {err}"),
            None,
        )
        .map_err(|err| log::warn!("[video-player] Could not open audio stream: {err}"))
        .ok()?;
    stream
        .play()
        .map_err(|err| log::warn!("[video-player] Could not start audio playback: {err}"))
        .ok()?;
    log::info!("[video-player] Audio output via {:?}", host.id());
    Some(stream)
}

fn run_audio_stream(shared: Arc<SharedPlayer>, ffmpeg: PathBuf, gen: u64, start_secs: f64) {
    struct AudioDoneGuard {
        shared: Arc<SharedPlayer>,
        gen: u64,
    }
    impl Drop for AudioDoneGuard {
        fn drop(&mut self) {
            let child = self.shared.children.lock().ok().and_then(|mut children| {
                if self.shared.generation.load(Ordering::SeqCst) != self.gen {
                    return None;
                }
                self.shared.audio_done.store(true, Ordering::SeqCst);
                children.audio.take()
            });
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
    let _audio_done_guard = AudioDoneGuard {
        shared: Arc::clone(&shared),
        gen,
    };

    let mut cmd = super::tools::command_for_path(&ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{start_secs:.3}"),
        "-i",
    ]);
    cmd.arg(&shared.path);
    cmd.args([
        "-map",
        "0:a:0?",
        "-vn",
        "-sn",
        "-dn",
        "-f",
        "f32le",
        "-ac",
        "2",
        "-ar",
        &AUDIO_SAMPLE_RATE.to_string(),
        "pipe:1",
    ]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            log::warn!("[video-player] Failed to spawn audio stream ffmpeg: {err}");
            return;
        }
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };

    if let Ok(mut ch) = shared.children.lock() {
        if shared.generation.load(Ordering::SeqCst) != gen {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        ch.audio = Some(child);
    }

    let (tx, rx) = crossbeam_channel::bounded::<Vec<f32>>(24);
    let renderer = || AudioRenderer {
        shared: shared.clone(),
        gen,
        rx: rx.clone(),
        pending: Vec::new(),
        pos: 0,
    };
    #[cfg(target_os = "linux")]
    let mut native = pipewire::Stream::open(renderer());
    // A/V sync gate: hold audio until the first video frame of this
    // generation is stored (the video clock starts at that moment), so
    // audio cannot lead video by the first-frame decode latency. Bounded
    // so a broken/empty stream still releases audio. Slow Linux decoders
    // can take more than four seconds to deliver frame zero under emulation.
    if !shared.audio_only {
        let gate_start = Instant::now();
        while shared.generation.load(Ordering::SeqCst) == gen
            && !shared.video_ready.load(Ordering::SeqCst)
        {
            let elapsed = gate_start.elapsed();
            if elapsed >= Duration::from_secs(4)
                && (!cfg!(target_os = "linux")
                    || elapsed >= Duration::from_secs(15)
                    || shared.children.lock().is_ok_and(|ch| ch.video.is_none()))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if shared.generation.load(Ordering::SeqCst) != gen {
            return;
        }
        if !shared.video_ready.load(Ordering::SeqCst) {
            log::warn!("[video-player] Audio start gate timed out waiting for first video frame");
        }
    }

    #[cfg(target_os = "linux")]
    let use_native = native.is_some();
    #[cfg(not(target_os = "linux"))]
    let use_native = false;
    #[allow(unused_mut)]
    let mut stream = if use_native {
        log::info!("[video-player] Native PipeWire playback");
        None
    } else {
        let Some(output) = start_default_audio(renderer()) else {
            return;
        };
        Some(output)
    };

    // Bound both backpressure and EOF draining if a device disappears.
    let mut last_progress = Instant::now();
    let mut stalled = |progress: bool| {
        if progress {
            last_progress = Instant::now();
            return false;
        }
        #[cfg(target_os = "linux")]
        if native.is_some() && last_progress.elapsed() >= Duration::from_millis(500) {
            log::warn!("[video-player] PipeWire stopped consuming audio, trying ALSA");
            drop(native.take());
            stream = start_default_audio(renderer());
            last_progress = Instant::now();
            return stream.is_none();
        }
        last_progress.elapsed() >= Duration::from_secs(2)
    };
    let mut raw = [0u8; 7680];
    let mut leftover = [0u8; 4];
    let mut leftover_len: usize = 0;
    let mut natural_eof = false;
    while shared.generation.load(Ordering::SeqCst) == gen {
        match stdout.read(&mut raw) {
            Ok(0) => {
                natural_eof = true;
                break;
            }
            Ok(n) => {
                let mut bytes = Vec::with_capacity(leftover_len + n);
                bytes.extend_from_slice(&leftover[..leftover_len]);
                bytes.extend_from_slice(&raw[..n]);
                let usable = (bytes.len() / 4) * 4;
                leftover_len = bytes.len() - usable;
                if leftover_len > 0 {
                    leftover[..leftover_len].copy_from_slice(&bytes[usable..]);
                }
                if usable > 0 {
                    let mut samples: Vec<f32> = bytes[..usable]
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect();
                    let mut disconnected = false;
                    loop {
                        if shared.generation.load(Ordering::SeqCst) != gen {
                            disconnected = true;
                            break;
                        }
                        match tx.send_timeout(samples, Duration::from_millis(20)) {
                            Ok(()) => {
                                stalled(true);
                                break;
                            }
                            Err(crossbeam_channel::SendTimeoutError::Timeout(unsent)) => {
                                if stalled(false) {
                                    disconnected = true;
                                    break;
                                }
                                samples = unsent;
                            }
                            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                                disconnected = true;
                                break;
                            }
                        }
                    }
                    if disconnected {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    // On natural EOF (not pause/seek/stop), let the bounded channel (~480ms)
    // and the device output buffer finish draining before dropping `stream`,
    // otherwise the final ~0.5–1.0s of audio is abruptly cut off.
    if natural_eof {
        let mut remaining = tx.len();
        while !tx.is_empty() && shared.generation.load(Ordering::SeqCst) == gen {
            std::thread::sleep(Duration::from_millis(10));
            let now = tx.len();
            if stalled(now < remaining) {
                break;
            }
            remaining = now;
        }
        // Drain the last in-flight chunk + hardware buffer (~120ms),
        // waking promptly if the user pauses/seeks.
        for _ in 0..12 {
            if shared.generation.load(Ordering::SeqCst) != gen {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    drop(stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_callbacks_preserve_chunk_boundaries_mute_and_generation() {
        let engine = VideoPlayerEngine::audio_only(PathBuf::new(), 1.0);
        let shared = &engine.shared;
        shared.is_playing.store(true, Ordering::SeqCst);
        let (tx, rx) = crossbeam_channel::bounded(3);
        let mut renderer = AudioRenderer {
            shared: shared.clone(),
            gen: shared.generation.load(Ordering::SeqCst),
            rx,
            pending: Vec::new(),
            pos: 0,
        };
        tx.send(vec![0.25, -0.25, 0.5, -0.5]).unwrap();
        tx.send(vec![0.75, -0.75]).unwrap();
        let mut out = [1.0; 4];
        renderer.fill(&mut out[..2]);
        assert_eq!(&out[..2], &[0.25, -0.25]);
        engine.set_muted(true);
        renderer.fill(&mut out[..2]);
        assert_eq!(&out[..2], &[0.0, 0.0]);
        engine.set_muted(false);
        renderer.fill(&mut out);
        assert_eq!(out, [0.75, -0.75, 0.0, 0.0]);
        tx.send(vec![0.5; 4]).unwrap();
        shared.generation.fetch_add(1, Ordering::SeqCst);
        renderer.fill(&mut out);
        assert_eq!(out, [0.0; 4]);
    }

    #[test]
    fn preview_dimensions_downscale_4k_to_1080p_and_keep_even() {
        assert_eq!(compute_preview_dimensions(3840, 2160, 1920), (1920, 1080));
        assert_eq!(compute_preview_dimensions(2160, 3840, 1920), (1080, 1920));
        assert_eq!(compute_preview_dimensions(640, 360, 1920), (640, 360));
        assert_eq!(compute_preview_dimensions(641, 361, 1920), (640, 360));
    }

    #[test]
    fn late_frames_are_skipped_without_starving_playback() {
        let frame = Duration::from_millis(33);
        assert!(!skip_late_frame(frame / 2, frame, 0));
        assert!(skip_late_frame(frame, frame, 0));
        assert!(skip_late_frame(frame * 3, frame, 1));
        assert!(!skip_late_frame(frame * 3, frame, 2));
    }

    #[test]
    fn unsupported_hardware_scaling_falls_back_and_is_cached_for_this_source() {
        if cfg!(target_os = "macos") && (!nv12_hw_vt_enabled() || !nv12_spike_enabled()) {
            return;
        }
        let Ok(ffmpeg) = resolve_bundled_ffmpeg() else {
            return;
        };
        // FFV1 decodes to software frames, which hardware scalers cannot consume.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("software.mkv");
        let status = super::super::tools::command_for_path(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=640x360:d=2:r=24", "-c:v", "ffv1"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let engine = VideoPlayerEngine::new(path, 640, 360, 2.0, 24.0, false, 320);
        let state = &engine.shared;
        #[cfg(target_os = "linux")]
        let (normal, accelerated) = (PreviewBackend::Default, linux::backend(&ffmpeg));
        #[cfg(not(target_os = "linux"))]
        let (normal, accelerated) = if cfg!(windows) {
            (PreviewBackend::Default, PreviewBackend::D3D11Scale)
        } else {
            (PreviewBackend::VideoToolbox, PreviewBackend::VideoToolboxScale)
        };
        assert_eq!(state.preview_backend(&ffmpeg, 640, 360, false), normal);
        assert_eq!(state.preview_backend(&ffmpeg, 320, 180, true), normal);
        assert_eq!(state.preview_backend(&ffmpeg, 320, 180, false), accelerated);
        engine.play_from(0.0);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !state.video_ready.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        engine.pause();
        #[cfg(target_os = "macos")]
        {
            let frame = engine.latest_nv12_frame().expect("fallback produced no frame");
            assert_eq!((frame.w, frame.h), (320, 180));
        }
        #[cfg(not(target_os = "macos"))]
        assert!(engine.latest_frame().is_some(), "fallback produced no frame");
        assert_eq!(state.hw_scale_failed.load(Ordering::Relaxed), accelerated != normal);
        assert_eq!(state.preview_backend(&ffmpeg, 320, 180, false), normal);
    }

    #[test]
    fn pause_kills_ffmpeg_children_and_silences_audio_immediately() {
        let Ok(ffmpeg) = resolve_bundled_ffmpeg() else {
            return;
        };
        let path = std::env::temp_dir().join(format!(
            "compresso-pause-test-{}.mp4",
            std::process::id()
        ));
        let status = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=360x640:d=5:r=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=5",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("spawn bundled ffmpeg");
        assert!(status.success(), "failed to generate test portrait video");

        let engine = VideoPlayerEngine::new(path.clone(), 360, 640, 5.0, 24.0, true, 1920);
        engine.set_preview_cap(320);
        assert_eq!(engine.shared.active_dims_and_vf(), (180, 320, None));
        engine.set_preview_cap(1600);
        assert_eq!(engine.shared.active_dims_and_vf(), (360, 640, None));
        // Keep test silent on developer machines while still exercising the full audio pipeline.
        engine.set_muted(true);
        engine.play_from(0.0);
        let wait_for_frames = |target| {
            let deadline = Instant::now() + Duration::from_secs(4);
            while engine.frame_seq() < target && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(engine.frame_seq() >= target, "decoder did not deliver frames");
        };
        wait_for_frames(3);
        engine.set_visible(false);
        let deadline = Instant::now() + Duration::from_secs(2);
        while engine.shared.children.lock().unwrap().video.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(engine.shared.children.lock().unwrap().video.is_none());
        let hidden_time = engine.current_time_secs();
        let seq = engine.frame_seq();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(engine.frame_seq(), seq);
        assert!(engine.current_time_secs() > hidden_time);
        engine.set_visible(true);
        wait_for_frames(seq + 2);
        assert!(engine.current_time_secs() > hidden_time);

        assert!(engine.is_playing(), "engine should be playing before pause");
        engine.pause();

        assert!(!engine.is_playing(), "is_playing must be false immediately after pause");
        assert!(engine.is_audio_done(), "audio_done must be true immediately after pause");
        {
            let ch = engine.shared.children.lock().unwrap();
            assert!(ch.video.is_none(), "video child must be killed and cleared on pause");
            assert!(ch.audio.is_none(), "audio child must be killed and cleared on pause");
        }
        // Wait briefly to confirm nothing re-spawns or lingers after the 20ms send_timeout window.
        std::thread::sleep(Duration::from_millis(80));
        {
            let ch = engine.shared.children.lock().unwrap();
            assert!(ch.video.is_none(), "no video child may respawn after pause");
            assert!(ch.audio.is_none(), "no audio child may respawn after pause");
        }
        let previous = engine.frame_seq();
        engine.seek_to(2.0);
        wait_for_frames(previous + 1);
        assert!(!engine.is_playing());
        drop(engine);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sequence_preview_input_covers_sequence_and_concat_modes() {
        use super::super::domain::VideoSequenceConfig;

        let seq = VideoSequenceConfig {
            fps: "24".into(),
            input_mode: "sequence".into(),
            directory: "F:/frames".into(),
            pattern: Some("frame_%04d.png".into()),
            start_number: Some(1),
            frames: None,
            frame_count: 6,
        };
        let input = SequencePreviewInput::from_config(&seq).unwrap();
        assert_eq!(input.args, vec!["-framerate", "24", "-start_number", "1"]);
        assert_eq!(input.input, PathBuf::from("F:/frames/frame_%04d.png"));
        assert!(input._concat_guard.is_none());

        let frames: Vec<String> = (1..=3)
            .map(|i| format!("F:/frames/frame_{i:04}.png"))
            .collect();
        let concat = VideoSequenceConfig {
            fps: "24".into(),
            input_mode: "concat".into(),
            directory: "F:/frames".into(),
            pattern: None,
            start_number: None,
            frames: Some(frames.clone()),
            frame_count: frames.len(),
        };
        let input = SequencePreviewInput::from_config(&concat).unwrap();
        assert_eq!(input.args, vec!["-f", "concat", "-safe", "0"]);
        assert!(input.input.to_string_lossy().ends_with(".txt"));
        let content = std::fs::read_to_string(&input.input).unwrap();
        assert!(content.contains("file 'F:/frames/frame_0001.png'"));
        assert!(content.contains(&format!("duration {}", 1.0 / 24.0)));
        let list_path = input.input.clone();
        let guard = input._concat_guard.clone();
        drop(input);
        drop(guard);
        assert!(!list_path.exists(), "temp concat list must be removed on drop");
    }
}

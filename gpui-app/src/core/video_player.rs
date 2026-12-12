//! Standalone bundled-FFmpeg + `cpal` streaming video player engine for native GPUI.
//!
//! Architecture:
//! - Streams on-the-fly downscaled BGRA frames (`-pix_fmt bgra`, capped at `1920px` / 1080p long
//!   side and `<= 30fps`) directly from bundled `ffmpeg` into a single latest-frame slot
//!   (`Arc<RenderImage>`), keeping RAM constant and eliminating proxy transcode waits.
//! - Uses `-map 0:V:0` (never `v:0`) so attached cover-art streams are always skipped.
//! - Streams stereo `f32le` PCM audio from bundled `ffmpeg` into a `cpal` output stream with
//!   instant atomic mute/unmute.
//! - Coalesced single-worker seek queue (`pending_seek`) so fast timeline scrubbing never spawns
//!   process storms and always lands on the exact final frame when released.
//! - Every lifecycle transition (load, play, pause, seek, EOF, stop, audio fallback, FFmpeg errors)
//!   is logged with the `[video-player]` prefix to `CompressO.log`.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gpui_kit::RenderImage;

const MAX_PREVIEW_LONG_SIDE: u32 = 1920;
const MAX_PREVIEW_FPS: f64 = 30.0;
const AUDIO_SAMPLE_RATE: u32 = 48_000;
const AUDIO_CHANNELS: usize = 2;

/// Latest decoded frame ready for zero-copy GPUI `img(frame.image.clone())` rendering.
#[derive(Clone)]
pub struct VideoFrame {
    pub image: Arc<RenderImage>,
    pub timestamp_secs: f64,
    pub seq: u64,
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

struct SharedPlayer {
    path: PathBuf,
    duration_secs: f64,
    preview_w: u32,
    preview_h: u32,
    preview_fps: f64,
    has_audio: bool,
    audio_only: bool,
    generation: AtomicU64,
    is_playing: AtomicBool,
    is_muted: AtomicBool,
    frame_seq: AtomicU64,
    latest_frame: Mutex<Option<VideoFrame>>,
    playback_clock: Mutex<(f64, Option<Instant>)>,
    children: Mutex<ActiveChildren>,
    pending_seek: Mutex<Option<f64>>,
    seek_worker_running: AtomicBool,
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

    fn store_frame(&self, bgra: Vec<u8>, timestamp_secs: f64) {
        let Some(buffer) = image::RgbaImage::from_raw(self.preview_w, self.preview_h, bgra) else {
            log::warn!(
                "[video-player] Frame buffer size mismatch for {}x{}",
                self.preview_w,
                self.preview_h
            );
            return;
        };
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        let seq = self.frame_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut slot) = self.latest_frame.lock() {
            *slot = Some(VideoFrame {
                image,
                timestamp_secs,
                seq,
            });
        }
    }

    fn kill_children(&self) {
        if let Ok(mut ch) = self.children.lock() {
            ch.kill_all();
        }
    }
}

/// Handle to a native FFmpeg + `cpal` streaming video player.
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
    ) -> Self {
        let (preview_w, preview_h) = compute_preview_dimensions(src_w, src_h, MAX_PREVIEW_LONG_SIDE);
        let preview_fps = src_fps.clamp(1.0, MAX_PREVIEW_FPS);
        let duration_secs = duration_secs.max(0.1);
        log::info!(
            "[video-player] Initialized for {} ({}x{} -> preview {}x{} @ {:.1}fps, duration={:.2}s, audio={})",
            path.display(),
            src_w,
            src_h,
            preview_w,
            preview_h,
            preview_fps,
            duration_secs,
            has_audio
        );
        let engine = Self {
            shared: Arc::new(SharedPlayer {
                path,
                duration_secs,
                preview_w,
                preview_h,
                preview_fps,
                has_audio,
                audio_only: false,
                generation: AtomicU64::new(0),
                is_playing: AtomicBool::new(false),
                is_muted: AtomicBool::new(false),
                frame_seq: AtomicU64::new(0),
                latest_frame: Mutex::new(None),
                playback_clock: Mutex::new((0.0, None)),
                children: Mutex::new(ActiveChildren {
                    video: None,
                    audio: None,
                }),
                pending_seek: Mutex::new(None),
                seek_worker_running: AtomicBool::new(false),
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
                duration_secs,
                preview_w: 1280,
                preview_h: 720,
                preview_fps: 30.0,
                has_audio: true,
                audio_only: true,
                generation: AtomicU64::new(0),
                is_playing: AtomicBool::new(false),
                is_muted: AtomicBool::new(false),
                frame_seq: AtomicU64::new(0),
                latest_frame: Mutex::new(None),
                playback_clock: Mutex::new((0.0, None)),
                children: Mutex::new(ActiveChildren {
                    video: None,
                    audio: None,
                }),
                pending_seek: Mutex::new(None),
                seek_worker_running: AtomicBool::new(false),
            }),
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

    pub fn frame_seq(&self) -> u64 {
        self.shared.frame_seq.load(Ordering::SeqCst)
    }

    pub fn latest_frame(&self) -> Option<VideoFrame> {
        self.shared.latest_frame.lock().ok().and_then(|g| g.clone())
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

        log::info!(
            "[video-player] Play start gen={gen} at {:.2}s ({}x{} @ {:.1}fps)",
            start,
            self.shared.preview_w,
            self.shared.preview_h,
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

fn spawn_video_ffmpeg(
    ffmpeg: &Path,
    path: &Path,
    start_secs: f64,
    w: u32,
    h: u32,
    fps: f64,
    single_frame: bool,
) -> std::io::Result<Child> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-hwaccel",
        "auto",
        "-threads",
        "2",
        "-ss",
        &format!("{start_secs:.3}"),
        "-i",
    ]);
    cmd.arg(path);
    cmd.args(["-map", "0:V:0", "-an", "-sn", "-dn"]);
    if single_frame {
        cmd.args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={w}:{h}:flags=fast_bilinear"),
        ]);
    } else {
        cmd.args([
            "-vf",
            &format!("scale={w}:{h}:flags=fast_bilinear,fps={fps:.3}"),
        ]);
    }
    cmd.args(["-f", "rawvideo", "-pix_fmt", "bgra", "pipe:1"]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
        let mut child = match spawn_video_ffmpeg(
            &ffmpeg,
            &shared.path,
            time_secs,
            shared.preview_w,
            shared.preview_h,
            shared.preview_fps,
            true,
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
        let frame_bytes = (shared.preview_w as usize) * (shared.preview_h as usize) * 4;
        let mut buf = vec![0u8; frame_bytes];
        let ok = reader.read_exact(&mut buf).is_ok();
        let _ = child.wait();

        if !shared.is_playing.load(Ordering::SeqCst) && ok {
            shared.store_frame(buf, time_secs);
            log::info!(
                "[video-player] Seeked frame at {:.2}s in {}ms",
                time_secs,
                started.elapsed().as_millis()
            );
        }
    }
}

fn run_video_stream(shared: Arc<SharedPlayer>, ffmpeg: PathBuf, gen: u64, start_secs: f64) {
    let mut child = match spawn_video_ffmpeg(
        &ffmpeg,
        &shared.path,
        start_secs,
        shared.preview_w,
        shared.preview_h,
        shared.preview_fps,
        false,
    ) {
        Ok(c) => c,
        Err(err) => {
            log::error!("[video-player] Failed to spawn video stream ffmpeg: {err}");
            shared.is_playing.store(false, Ordering::SeqCst);
            return;
        }
    };

    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };
    let stderr = child.stderr.take();

    if let Ok(mut ch) = shared.children.lock() {
        if shared.generation.load(Ordering::SeqCst) != gen {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        ch.video = Some(child);
    }

    let mut reader = BufReader::with_capacity(256 * 1024, stdout);
    let frame_bytes = (shared.preview_w as usize) * (shared.preview_h as usize) * 4;
    let frame_interval = Duration::from_secs_f64(1.0 / shared.preview_fps.max(1.0));
    let mut stream_start: Option<Instant> = None;
    let mut frame_index: u64 = 0;

    loop {
        if shared.generation.load(Ordering::SeqCst) != gen {
            break;
        }
        let mut buf = vec![0u8; frame_bytes];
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
                    let remaining = target_elapsed - started.elapsed();
                    if remaining <= Duration::from_millis(2) {
                        break;
                    }
                    std::thread::sleep(remaining.min(Duration::from_millis(80)));
                }
                let ts = (start_secs + frame_index as f64 / shared.preview_fps)
                    .min(shared.duration_secs);
                shared.store_frame(buf, ts);
                frame_index += 1;
            }
            Err(_) => {
                if shared.generation.load(Ordering::SeqCst) == gen {
                    if let Some(mut err_pipe) = stderr {
                        let mut msg = String::new();
                        let _ = err_pipe.read_to_string(&mut msg);
                        if !msg.trim().is_empty() {
                            log::warn!("[video-player] ffmpeg stderr: {}", msg.trim());
                        }
                    }
                    log::info!(
                        "[video-player] Reached EOF gen={gen} after {frame_index} frame(s)"
                    );
                    // Keep the wall clock (and is_playing) running to
                    // duration_secs: the format duration can exceed the
                    // video stream (audio tail), and native players keep
                    // showing the last frame until the very end. The
                    // app poll loop pauses when the clock reaches the
                    // duration; slamming the clock here made the
                    // playhead jump straight to the end at EOF.
                    shared.kill_children();
                }
                break;
            }
        }
    }
}

fn run_audio_stream(shared: Arc<SharedPlayer>, ffmpeg: PathBuf, gen: u64, start_secs: f64) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        log::warn!("[video-player] No default audio output device; playing video muted");
        return;
    };
    let config = cpal::StreamConfig {
        channels: AUDIO_CHANNELS as u16,
        sample_rate: cpal::SampleRate(AUDIO_SAMPLE_RATE),
        buffer_size: cpal::BufferSize::Default,
    };

    let mut cmd = Command::new(&ffmpeg);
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
    let muted_flag = Arc::clone(&shared);
    let mut pending: Vec<f32> = Vec::new();
    let mut pending_pos: usize = 0;

    let stream = match device.build_output_stream(
        &config,
        move |out: &mut [f32], _| {
            let muted = muted_flag.is_muted.load(Ordering::Relaxed);
            for sample in out.iter_mut() {
                if pending_pos >= pending.len() {
                    match rx.try_recv() {
                        Ok(chunk) => {
                            pending = chunk;
                            pending_pos = 0;
                        }
                        Err(_) => {
                            *sample = 0.0;
                            continue;
                        }
                    }
                }
                let v = pending[pending_pos];
                pending_pos += 1;
                *sample = if muted { 0.0 } else { v };
            }
        },
        |err| {
            log::warn!("[video-player] Audio output stream error: {err}");
        },
        None,
    ) {
        Ok(s) => s,
        Err(err) => {
            log::warn!("[video-player] Could not open audio stream ({err}); continuing video-only");
            return;
        }
    };

    if let Err(err) = stream.play() {
        log::warn!("[video-player] Could not start audio playback ({err})");
        return;
    }

    let mut raw = [0u8; 7680];
    while shared.generation.load(Ordering::SeqCst) == gen {
        match stdout.read_exact(&mut raw) {
            Ok(()) => {
                let samples: Vec<f32> = raw
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                if tx.send(samples).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    drop(stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_dimensions_downscale_4k_to_1080p_and_keep_even() {
        assert_eq!(compute_preview_dimensions(3840, 2160, 1920), (1920, 1080));
        assert_eq!(compute_preview_dimensions(2160, 3840, 1920), (1080, 1920));
        assert_eq!(compute_preview_dimensions(640, 360, 1920), (640, 360));
        assert_eq!(compute_preview_dimensions(641, 361, 1920), (640, 360));
    }
}

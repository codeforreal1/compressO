//! Streaming video prototype (v8 item 3, honest spike scope).
//!
//! Pipeline: worker thread spawns the BUNDLED ffmpeg decoding
//! `/tmp/opencode/vf/stream60.mp4` to rawvideo rgb24 on stdout
//! (320×180), reads exact frames off the pipe, and sends
//! pre-decoded `Arc<RenderImage>` textures (image-crate Frame,
//! v9) over a bounded sync_channel (backpressure: ffmpeg blocks
//! on pipe write when the queue is full, so decode paces to
//! display consumption). The v8 hand-rolled PNG encoder remains
//! below (dead code) as the record of the first texture path.
//!
//! View side: a GPUI timer task (40ms) polls the channel, keeps
//! the newest frame, and notifies only when a new frame landed.
//! Controls over an mpsc channel: Pause (worker stops reading;
//! ffmpeg blocks on the full pipe), Resume, Restart(secs) =
//! kill + respawn ffmpeg with `-ss` (the spike's scrub), Stop.
//! EOF loops the clip from 0.
//!
//! NO audio, NO A/V sync claim. Stats: worker counts decoded
//! frames and measures active-decode seconds (paused time
//! excluded) → decode fps; view counts presented polls.

use gpui_kit::prelude::*;
use gpui_kit::*;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use crate::AppView;

pub const CLIP: &str = "/tmp/opencode/media-test/dummy-video.mp4";
pub const FRAME_W: u32 = 320;
pub const FRAME_H: u32 = 180;
/// Native (unscaled) frame size for the 1080p measurement clip.
pub const NATIVE_W: u32 = 1920;
pub const NATIVE_H: u32 = 1080;

/// (frame width, frame height, apply scale filter to reach them).
/// v16: the 1080p clip decodes at native resolution (no scale
/// filter, 1920x1080 textures); the 320p clip keeps scaling.
fn frame_dims() -> (u32, u32, bool) {
    frame_dims_for(&active_clip())
}

/// Per-path decode geometry (v30): dummy-video decodes native
/// 1280x720; the 1080p measure clip native; everything else is
/// scaled to FRAME_W x FRAME_H by ffmpeg.
fn frame_dims_for(path: &str) -> (u32, u32, bool) {
    if path.contains("dummy-video") {
        (1280, 720, false)
    } else if path.contains("stream1080") {
        (NATIVE_W, NATIVE_H, false)
    } else {
        (FRAME_W, FRAME_H, true)
    }
}
const CLIP_SECS: f64 = 10.0;
const AUDIO_SR: u64 = 48000;
const CLIP_FPS: f64 = 24.0;

pub enum StreamCtrl {
    Pause,
    Resume,
    Restart(f64),
    /// v30 item 1: play a specific file (main-screen inline playback).
    PlayFile(String),
    Stop,
}

pub enum StreamMsg {
    Frame {
        image: std::sync::Arc<RenderImage>,
        decoded: u64,
        decode_fps: f64,
        /// Audio timeline position from the probe thread (seconds,
        /// segment-relative; v10 visual clock prototype).
        audio_secs: f64,
        /// audio_secs - segment video position, ms (visual only).
        drift_ms: f64,
        /// Segment drift extremes up to this frame (v17 stage 2).
        drift_min_ms: f64,
        drift_max_ms: f64,
        /// Cumulative audio probe chunks decoded (v17 stage 2).
        audio_chunks: u64,
        /// Segment-relative video PTS of this frame (s).
        pts_secs: f64,
    },
    Error(String),
    /// v18: a presented frame's RenderImage was dropped; the worker
    /// reclaims its BGRA buffer allocation (render# aborted — count only).
    BufferReturned,
}

fn ffmpeg_path() -> Option<std::path::PathBuf> {
    [
        "/home/niraj/Documents/compressO/src-tauri/bin/compresso_ffmpeg-x86_64-unknown-linux-gnu",
        "src-tauri/bin/compresso_ffmpeg-x86_64-unknown-linux-gnu",
    ]
    .iter()
    .map(std::path::PathBuf::from)
    .find(|p| p.exists())
}

/// v16: prefer the generated 1080p measurement clip when present
/// and decode it at NATIVE resolution (see frame_dims); else the
/// 320x180 clip scaled to FRAME_W x FRAME_H.
fn active_clip() -> String {
    // v29 steer: stream the PM dummy-video.mp4 (10s 720p) by default;
    // the 1080p measure path remains available via stream_measure.
    // v35 backlog B: COMPRESSO_STREAM_CLIP env override for runs.
    match std::env::var("COMPRESSO_STREAM_CLIP") {
        Ok(p) if !p.is_empty() => p,
        _ => CLIP.to_string(),
    }
}

/// Output gain captured at audio-stream build (v35 backlog B):
/// default 0.0 (muted by construction); COMPRESSO_AUDIO_GAIN=1.0
/// enables the unity-gain path. Runs in this spike keep 0.0.
pub static OUT_GAIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// v20 zero-gain audio output counters (cpal callback, muted
/// machine-wide): frames the callback has written (silence) and
/// underrun callbacks (ring empty at callback time).
pub static OUT_FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// v21: device sample rate captured at stream build (0 = unknown).
pub static OUT_SAMPLE_RATE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// v23 backpressure: presentation queue depth published by
/// poll_stream; the decode worker pauses while >= HIGH_WATER.
pub static QUEUE_DEPTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// v24: high-water mark of QUEUE_DEPTH since worker start.
pub static QUEUE_MAX_DEPTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub const QUEUE_HIGH_WATER: usize = 36;
pub const QUEUE_LOW_WATER: usize = 12;
pub static OUT_UNDERRUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Lazily build the cpal output stream ONCE (first Play): default
/// output device/config, callback writes ZEROS (gain 0 — the ring
/// is drained and counted but never amplified; no audible claim,
/// machine stays muted by construction). Returns Err(String) with
/// the exact cpal error when no device is available.
pub fn ensure_audio_output(
    ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
    store: &mut Option<cpal::Stream>,
) -> Result<(), String> {
    if store.is_some() {
        return Ok(());
    }
    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "cpal: no default output device".to_string())?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("cpal default_output_config: {e}"))?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    OUT_SAMPLE_RATE.store(sample_rate as u64, std::sync::atomic::Ordering::SeqCst);
    let gain: f32 = std::env::var("COMPRESSO_AUDIO_GAIN")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    OUT_GAIN.store(f32::to_bits(gain) as u64, std::sync::atomic::Ordering::SeqCst);
    let stream = device
        .build_output_stream(
            &config.into(),
            move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                // Count frames; drain the s16 ring through the gain
                // (0.0 default: samples consumed, silence written).
                let mut silence = true;
                {
                    let mut q = ring.lock().unwrap();
                    for s in data.iter_mut() {
                        match q.pop_front() {
                            Some(v) => {
                                silence = false;
                                *s = (v as f32 / 32768.0) * gain;
                            }
                            None => {
                                *s = 0.0;
                            }
                        }
                    }
                }
                OUT_FRAMES.fetch_add((data.len() / channels.max(1)) as u64, std::sync::atomic::Ordering::SeqCst);
                if silence {
                    OUT_UNDERRUNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            },
            |e| {
                eprintln!("cpal output stream error: {e}");
            },
            None,
        )
        .map_err(|e| format!("cpal build_output_stream: {e}"))?;
    stream.play().map_err(|e| format!("cpal play: {e}"))?;
    *store = Some(stream);
    Ok(())
}

/// v18 single-process mode: ONE ffmpeg emits video rawvideo on
/// stdout (pipe:1) and audio s16le on fd 3. Same input + same -ss
/// start = correlated PTS by construction. Returns (child, audio
/// read-end File). The write end is dup2'ed to fd 3 pre-exec and
/// closed in the parent after spawn.
/// v19 child reaping: PID of the currently running streaming
/// ffmpeg (video side; in single-proc mode the one process).
/// Registered at spawn, cleared on reap; the window-close hook
/// kills it (SIGTERM) so quitting never orphans ffmpeg.
pub static STREAM_CHILD_PID: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(-1);
/// v20: dual-process mode spawns a second (audio) ffmpeg from the
/// audio thread; register it too so quit reaping covers both.
pub static STREAM_AUDIO_PID: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(-1);

pub fn kill_registered_stream_child() {
    for slot in [&STREAM_CHILD_PID, &STREAM_AUDIO_PID] {
        let pid = slot.load(std::sync::atomic::Ordering::SeqCst);
        if pid > 0 {
            unsafe {
                kill(pid as i32, 15);
            }
            slot.store(-1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

fn register_child(pid: u32) {
    STREAM_CHILD_PID.store(pid as i64, std::sync::atomic::Ordering::SeqCst);
}

fn register_audio_child(pid: u32) {
    STREAM_AUDIO_PID.store(pid as i64, std::sync::atomic::Ordering::SeqCst);
}

fn spawn_ffmpeg_single(
    ff: &std::path::Path,
    start_secs: f64,
    path: &str,
) -> std::io::Result<(std::process::Child, std::fs::File)> {
    use std::os::unix::io::FromRawFd;
    use std::os::unix::process::CommandExt as _;
    let (_fw, _fh, scaled) = frame_dims_for(path);
    let mut cmd = std::process::Command::new(ff);
    cmd.args(["-v", "error", "-ss", &format!("{start_secs:.2}"), "-i", path]);
    if scaled {
        cmd.args(["-vf", &format!("scale={FRAME_W}:{FRAME_H}")]);
    }
    cmd.args([
        "-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1",
        "-map", "0:a:0", "-f", "s16le", "-ac", "1", "-ar", &AUDIO_SR.to_string(), "pipe:3",
    ]);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let (r_fd, w_fd) = nix_pipe()?;
    unsafe {
        cmd.pre_exec(move || {
            // v19: kernel kills this child when the spawning
            // (worker) thread dies — no orphan on app quit.
            // PR_SET_PDEATHSIG is Linux-only; macOS has no prctl, so
            // there the getppid guard below (+ explicit child reaping
            // on quit) is the orphan backstop.
            #[cfg(target_os = "linux")]
            if prctl(1, 15) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if getppid() == 1 {
                _exit(1);
            }
            if dup2(w_fd, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    register_child(child.id());
    // Parent drops its write end; the child holds fd 3.
    let _ = close_fd(w_fd);
    let audio = unsafe { std::fs::File::from_raw_fd(r_fd) };
    // NB: do NOT take child.stdout here — the worker owns it.
    Ok((child, audio))
}

fn nix_pipe() -> std::io::Result<(i32, i32)> {
    let mut fds = [0i32; 2];
    let rc = unsafe { pipe(fds.as_mut_ptr()) };
    if rc != 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok((fds[0], fds[1]))
    }
}

fn close_fd(fd: i32) -> i32 {
    unsafe { close(fd) }
}

extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn close(fd: i32) -> i32;
    #[cfg(target_os = "linux")]
    fn prctl(option: i32, arg2: u64) -> i32;
    fn getppid() -> i32;
    fn _exit(status: i32) -> !;
    fn kill(pid: i32, sig: i32) -> i32;
}

fn spawn_ffmpeg(
    ff: &std::path::Path,
    start_secs: f64,
    path: &str,
) -> std::io::Result<std::process::Child> {
    let (_fw, _fh, scaled) = frame_dims_for(path);
    let mut args: Vec<String> = vec![
        "-v".into(),
        "error".into(),
        "-ss".into(),
        format!("{start_secs:.2}"),
        "-i".into(),
        path.to_string(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgb24".into(),
    ];
    if scaled {
        args.push("-vf".into());
        args.push(format!("scale={FRAME_W}:{FRAME_H}"));
    }
    args.push("-".into());
    use std::os::unix::process::CommandExt as _;
    let mut cmd = std::process::Command::new(ff);
    cmd.args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    unsafe {
        cmd.pre_exec(move || {
            // v19: PR_SET_PDEATHSIG=SIGTERM (see spawn_ffmpeg_single;
            // Linux-only, cfg'd out on macOS).
            #[cfg(target_os = "linux")]
            if prctl(1, 15) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if getppid() == 1 {
                _exit(1);
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    register_child(child.id());
    Ok(child)
}

fn spawn_ffmpeg_audio(
    ff: &std::path::Path,
    start_secs: f64,
    path: &str,
) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt as _;
    let mut cmd = std::process::Command::new(ff);
    cmd.args([
        "-v",
        "error",
        "-ss",
        &format!("{start_secs:.2}"),
        "-i",
        path,
        "-vn",
        "-f",
        "s16le",
        "-ac",
        "1",
        "-ar",
        &AUDIO_SR.to_string(),
        "-",
    ])
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null());
    unsafe {
        cmd.pre_exec(move || {
            // v22: PDEATHSIG + already-reparented guard (the respawn
            // race that orphaned children twice): if the spawning
            // thread already died before exec, exit immediately.
            // PDEATHSIG is Linux-only (cfg'd out on macOS).
            #[cfg(target_os = "linux")]
            if prctl(1, 15) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if getppid() == 1 {
                _exit(1);
            }
            if getppid() == 1 {
                _exit(1);
            }
            Ok(())
        });
    }
    cmd.spawn()
}

/// Audio probe thread (v10 visual clock): decodes the same clip's
/// audio on a side pipe and counts s16le samples. Visual drift
/// measurement ONLY — samples are discarded, nothing is played
/// (machine muted; no sync claim). Pause-aware via shared flag:
/// when paused it stops reading so ffmpeg blocks on its pipe.
fn audio_loop(
    ff: std::path::PathBuf,
    start_secs: f64,
    clip_path: String,
    samples: std::sync::Arc<AtomicU64>,
    stop: std::sync::Arc<AtomicBool>,
    paused_flag: std::sync::Arc<AtomicBool>,
    seg_decoded_shared: std::sync::Arc<AtomicU64>,
    audio_chunks: std::sync::Arc<AtomicU64>,
    ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
) {
    let mut from = start_secs;
    'spawn: loop {
        let mut child = match spawn_ffmpeg_audio(&ff, from, &clip_path) {
            Ok(c) => {
                register_audio_child(c.id());
                c
            }
            Err(_) => return,
        };
        let mut stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                return;
            }
        };
        let mut chunk = vec![0u8; 16384];
        loop {
            if stop.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            if paused_flag.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            // Master-clock pacing (v10 item 3): never run more
            // than 0.5s ahead of the video segment position.
            let ahead = samples.load(Ordering::SeqCst) as f64 / AUDIO_SR as f64
                - seg_decoded_shared.load(Ordering::SeqCst) as f64 / CLIP_FPS;
            if ahead > 0.5 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => {
                    // EOF: loop like the video side (reset counter
                    // to stay segment-relative, matching seg_decoded).
                    let _ = child.kill();
                    let _ = child.wait();
                    samples.store(0, Ordering::SeqCst);
                    from = 0.0;
                    continue 'spawn;
                }
                Ok(n) => {
                    samples.fetch_add((n / 2) as u64, Ordering::SeqCst);
                    audio_chunks.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut q) = ring.lock() {
                    for i in (0..n.saturating_sub(1)).step_by(2) {
                        q.push_back(i16::from_le_bytes([chunk[i], chunk[i + 1]]));
                    }
                    while q.len() > 96000 {
                        q.pop_front();
                    }
                }
                }
            }
        }
    }
}

/// v18 single-process audio reader: counts s16le samples from the
/// fd-3 pipe of the SAME ffmpeg process (correlated PTS). Visual
/// counters only; samples discarded, nothing played.
fn audio_loop_file(
    mut file: std::fs::File,
    samples: std::sync::Arc<AtomicU64>,
    stop: std::sync::Arc<AtomicBool>,
    paused_flag: std::sync::Arc<AtomicBool>,
    seg_decoded_shared: std::sync::Arc<AtomicU64>,
    audio_chunks: std::sync::Arc<AtomicU64>,
    ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
) {
    use std::io::Read as _;
    let mut chunk = vec![0u8; 16384];
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if paused_flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let ahead = samples.load(Ordering::SeqCst) as f64 / AUDIO_SR as f64
            - seg_decoded_shared.load(Ordering::SeqCst) as f64 / CLIP_FPS;
        if ahead > 0.5 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        match file.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                samples.fetch_add((n / 2) as u64, Ordering::SeqCst);
                audio_chunks.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut q) = ring.lock() {
                    for i in (0..n.saturating_sub(1)).step_by(2) {
                        q.push_back(i16::from_le_bytes([chunk[i], chunk[i + 1]]));
                    }
                    while q.len() > 96000 {
                        q.pop_front();
                    }
                }
            }
        }
    }
}

fn worker_loop(
    ctrl_rx: Receiver<StreamCtrl>,
    tx: SyncSender<StreamMsg>,
    buf_rx: Receiver<Vec<u8>>,
    ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
) {
    let ff = match ffmpeg_path() {
        Some(p) => p,
        None => {
            let _ = tx.send(StreamMsg::Error("bundled ffmpeg not found".into()));
            return;
        }
    };
    let mut paused = true; // waits for first Resume/Restart from Play
    let mut clip_path = active_clip();
    let mut start_secs = 0.0f64;
    let mut decoded: u64 = 0;
    // Wall-clock throughput denominator (honest sustained fps:
    // includes pipe/send backpressure time, unlike the first cut
    // which timed only read_exact and inflated to 1000s of fps).
    let wall_start = Instant::now();

    'spawn: loop {
        // Block until told to play (or stopped) before (re)spawning.
        while paused {
            match ctrl_rx.recv() {
                Ok(StreamCtrl::Resume) => paused = false,
                Ok(StreamCtrl::Restart(s)) => {
                    start_secs = s;
                    paused = false;
                }
                Ok(StreamCtrl::PlayFile(p)) => {
                    clip_path = p;
                    start_secs = 0.0;
                    paused = false;
                }
                Ok(StreamCtrl::Stop) | Err(_) => return,
                Ok(StreamCtrl::Pause) => {}
            }
        }
        // v18: single-process A/V mode via COMPRESSO_SINGLE_PROC=1.
        let single = std::env::var_os("COMPRESSO_SINGLE_PROC").is_some();
        let mut single_audio: Option<std::fs::File> = None;
        let mut child = if single {
            match spawn_ffmpeg_single(&ff, start_secs, &clip_path) {
                Ok((c, af)) => {
                    single_audio = Some(af);
                    c
                }
                Err(e) => {
                    let _ = tx.send(StreamMsg::Error(format!("spawn ffmpeg single: {e}")));
                    return;
                }
            }
        } else {
            match spawn_ffmpeg(&ff, start_secs, &clip_path) {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(StreamMsg::Error(format!("spawn ffmpeg: {e}")));
                    return;
                }
            }
        };
        let mut stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                return;
            }
        };
        // Audio probe for this segment (visual clock, v10).
        let audio_samples = std::sync::Arc::new(AtomicU64::new(0));
        let audio_chunks = std::sync::Arc::new(AtomicU64::new(0));
        let audio_stop = std::sync::Arc::new(AtomicBool::new(false));
        let audio_paused = std::sync::Arc::new(AtomicBool::new(paused));
        let seg_decoded_shared = std::sync::Arc::new(AtomicU64::new(0));
        let audio_handle = {
            let samples = audio_samples.clone();
            let stop = audio_stop.clone();
            let pf = audio_paused.clone();
            let seg = seg_decoded_shared.clone();
            let achunks = audio_chunks.clone();
            let ring2 = ring.clone();
            match single_audio.take() {
                Some(af) => std::thread::spawn(move || {
                    audio_loop_file(af, samples, stop, pf, seg, achunks, ring2)
                }),
                None => {
                    let ff2 = ff.clone();
                    let cp = clip_path.clone();
                    std::thread::spawn(move || {
                        audio_loop(ff2, start_secs, cp, samples, stop, pf, seg, achunks, ring2)
                    })
                }
            }
        };
        let mut seg_decoded: u64 = 0;
        let mut seg_drift_min: f64 = 0.0;
        let mut seg_drift_max: f64 = 0.0;
        let (frame_w, frame_h, _scaled) = frame_dims_for(&clip_path);
        let frame_bytes = (frame_w * frame_h * 3) as usize;
        let mut buf = vec![0u8; frame_bytes];
        let mut paced = false;
        'read: loop {
            // v23 backpressure pacing with hysteresis: enter pacing
            // at depth>=36, resume at <=12, so decode tracks
            // presentation instead of outrunning it. Control polls
            // are delayed by at most the drain time (~1s) while paced.
            {
                let depth = QUEUE_DEPTH.load(Ordering::SeqCst);
                if !paced && depth >= QUEUE_HIGH_WATER {
                    paced = true;
                }
                if paced && depth <= QUEUE_LOW_WATER {
                    paced = false;
                }
                if paced {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            }
            // Non-blocking control poll before each frame.
            match ctrl_rx.try_recv() {
                Ok(StreamCtrl::Pause) => paused = true,
                Ok(StreamCtrl::Resume) => paused = false,
                Ok(StreamCtrl::Restart(s)) => {
                    start_secs = s;
                    audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                    let _ = child.wait();
                    continue 'spawn;
                }
                Ok(StreamCtrl::PlayFile(p)) => {
                    clip_path = p;
                    start_secs = 0.0;
                    audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                    let _ = child.wait();
                    continue 'spawn;
                }
                Ok(StreamCtrl::Stop)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
            audio_paused.store(paused, Ordering::SeqCst);
            if paused {
                // Stop reading: ffmpeg blocks on the full pipe.
                match ctrl_rx.recv() {
                    Ok(StreamCtrl::Resume) => paused = false,
                    Ok(StreamCtrl::Restart(s)) => {
                        start_secs = s;
                        audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                        let _ = child.wait();
                        continue 'spawn;
                    }
                    Ok(StreamCtrl::PlayFile(p)) => {
                        clip_path = p;
                        start_secs = 0.0;
                        audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                        let _ = child.wait();
                        continue 'spawn;
                    }
                    Ok(StreamCtrl::Pause) => continue 'read,
                    Ok(StreamCtrl::Stop) | Err(_) => {
                        audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                        return;
                    }
                }
                continue 'read;
            }
            match stdout.read_exact(&mut buf) {
                Ok(()) => {}
                Err(_) => {
                    // EOF (or pipe error): loop the clip from 0.
                    audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                    let _ = child.wait();
                    start_secs = 0.0;
                    continue 'spawn;
                }
            }
            decoded += 1;
            seg_decoded += 1;
            seg_decoded_shared.store(seg_decoded, Ordering::SeqCst);
            let fps = decoded as f64 / wall_start.elapsed().as_secs_f64().max(1e-9);
            let audio_secs = audio_samples.load(Ordering::SeqCst) as f64 / AUDIO_SR as f64;
            let drift_ms = (audio_secs - seg_decoded as f64 / CLIP_FPS) * 1000.0;
            seg_drift_min = seg_drift_min.min(drift_ms);
            seg_drift_max = seg_drift_max.max(drift_ms);
            // Pre-decoded texture (v9 fix): RGB24 -> BGRA buffer ->
            // image::Frame -> RenderImage. gpui RenderImage data is
            // BGRA (its decoder swaps RGBA->BGRA); feeding RGBA here
            // swapped R/B on screen (first v9 shots) — so build BGRA.
            // No PNG encode/decode race on the presentation side.
            // v17 perf: tight zip conversion (was 2M extend_from_slice
            // calls per 1080p frame). Allocation remains — RenderImage
            // owns the buffer and there is no reclaim API; the input
            // buf itself is already reused across frames.
            // v18 buffer-reuse: drain returned allocations first;
            // RenderImage itself has no reclaim API (assets.rs), so
            // the returned Vec<u8> (len = frame_bytes*4/3) is resized
            // to the BGRA size and refilled by the zip loop below.
            let mut rgba = buf_rx
                .try_recv()
                .unwrap_or_else(|_| Vec::with_capacity(frame_bytes / 3 * 4));
            rgba.resize(frame_bytes / 3 * 4, 0);
            for (dst, src) in rgba.chunks_mut(4).zip(buf.chunks_exact(3)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            let buffer = image::RgbaImage::from_raw(frame_w, frame_h, rgba)
                .expect("frame buffer size matches frame dims");
            let image = std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            if tx
                .send(StreamMsg::Frame {
                    image,
                    decoded,
                    decode_fps: fps,
                    audio_secs,
                    drift_ms,
                    drift_min_ms: seg_drift_min,
                    drift_max_ms: seg_drift_max,
                    audio_chunks: audio_chunks.load(Ordering::SeqCst),
                    pts_secs: seg_decoded as f64 / CLIP_FPS,
                })
                .is_err()
            {
                audio_stop.store(true, Ordering::SeqCst); let _ = audio_handle.join(); let _ = child.kill();
                return;
            }
        }
    }
}

/// Start the decode worker (once). Channels stored on the view.
pub fn start_worker(view: &mut AppView) {
    if view.stream_started {
        return;
    }
    let (ctrl_tx, ctrl_rx) = std::sync::mpsc::channel::<StreamCtrl>();
    let (tx, rx) = std::sync::mpsc::sync_channel::<StreamMsg>(4);
    let (buf_tx, buf_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let ring = view.audio_ring.clone();
    std::thread::spawn(move || worker_loop(ctrl_rx, tx, buf_rx, ring));
    view.stream_ctrl = Some(ctrl_tx);
    view.stream_rx = Some(rx);
    view.stream_buf_tx = Some(buf_tx);
    view.stream_started = true;
    // v20: zero-gain cpal output (counters only; muted by construction).
    if let Err(e) = ensure_audio_output(view.audio_ring.clone(), &mut view.audio_out_stream) {
        eprintln!("audio out unavailable: {e}");
    }
}

impl AppView {
    /// Spawn the 40ms poll timer (once, after construction).
    pub fn start_stream_timer(&mut self, cx: &mut Context<Self>) {
        if self.stream_timer_started {
            return;
        }
        self.stream_timer_started = true;
        cx.spawn(async move |this, cx| {
            loop {
                // v24 cadence: 8ms timer (was 40ms). Local-source
                // evidence: executor exposes only timer() (no frame
                // future); Window::request_animation_frame
                // (window.rs:3356) is a Window-context one-shot
                // notify scheduler, not awaitable from this task.
                // GPUI coalesces redraws to vsync, so 8ms polling
                // is effectively vsync-paced presentation.
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let Some(this) = this.upgrade() else {
                    break;
                };
                this.update(cx, |view, cx| {
                    // Wake for new stream frames, while a bridge
                    // write op is in flight, and while a settings
                    // write-back is debounce-pending (its flush check
                    // lives in render, so renders must keep happening).
                    // v25: stream presentation is render-driven
                    // (request_animation_frame in AppView::render);
                    // this timer now only wakes for bridge ops and
                    // debounce-pending settings writes.
                    // v47 single-instance forwarding poll:
                    let single_got = view
                        .single_rx
                        .as_ref()
                        .and_then(|rx| rx.try_recv().ok());
                    if let Some((paths, focus)) = single_got {
                        if focus {
                            view.single_focus_pending = true;
                        }
                        if !paths.is_empty() {
                            // v48: also gate on prep_ready — a direct
                            // spawn into a not-yet-ready backend would
                            // fail the handshake and lose the paths;
                            // queueing lets the gated drain deliver.
                            if view.bridge_op_rx.is_none() && view.prep_ready {
                                view.import_status = format!(
                                    "single-instance: inspecting {} forwarded path(s) via bridge…",
                                    paths.len()
                                );
                                crate::bridge::spawn_bridge_op(
                                    view,
                                    crate::bridge::BridgeOpKind::InspectFiles,
                                    move || crate::bridge::inspect_via_bridge(paths),
                                );
                            } else {
                                view.argv_import_pending.extend(paths);
                            }
                        }
                        cx.notify();
                    }
                    // v47 portal-picker timeout poll (thread sleeper):
                    if view
                        .portal_timeout_rx
                        .as_ref()
                        .map(|rx| rx.try_recv().is_ok())
                        .unwrap_or(false)
                    {
                        view.portal_timeout_rx = None;
                        if view.portal_pending {
                            view.portal_pending = false;
                            crate::screens::portal_env_fallback(
                                view,
                                "portal picker timed out after 60s — no backend response",
                            );
                            cx.notify();
                        }
                    }
                    // v48 portal response poll (background-forwarder
                    // channel from begin_portal_prompt; replaces the
                    // cx.spawn response path that never completed live):
                    let mut portal_res: Option<Result<Option<Vec<String>>, String>> = None;
                    let mut portal_dead = false;
                    if let Some(rx) = &view.portal_result_rx {
                        match rx.try_recv() {
                            Ok(r) => portal_res = Some(r),
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                portal_dead = true
                            }
                            Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        }
                    }
                    if portal_dead {
                        view.portal_result_rx = None;
                    }
                    if let Some(res) = portal_res {
                        view.portal_result_rx = None;
                        if view.portal_pending {
                            view.portal_pending = false;
                            view.portal_timeout_rx = None;
                            match res {
                                Ok(Some(paths)) if view.portal_pick_dirs => {
                                    let mut all: Vec<String> = Vec::new();
                                    let mut seen = 0usize;
                                    let mut roots: Vec<String> = Vec::new();
                                    for s in &paths {
                                        roots.push(s.clone());
                                        if std::path::Path::new(s).is_dir() {
                                            match crate::bridge::collect_media_paths(s) {
                                                Ok((some, n)) => {
                                                    seen += n;
                                                    all.extend(some);
                                                }
                                                Err(e) => {
                                                    view.import_status =
                                                        format!("folder walk unavailable: {e}");
                                                }
                                            }
                                        } else {
                                            seen += 1;
                                            all.push(s.clone());
                                        }
                                    }
                                    if all.is_empty() {
                                        view.import_status = format!(
                                            "portal folder walk {}: 0 supported media files of {} (extension-filtered)",
                                            roots.join(", "),
                                            seen
                                        );
                                    } else {
                                        view.import_status = format!(
                                            "portal folder walk {}: {} supported of {} files (extension-filtered) — inspecting via bridge…",
                                            roots.join(", "),
                                            all.len(),
                                            seen
                                        );
                                        crate::screens::spawn_inspect(view, all);
                                    }
                                }
                                Ok(Some(paths)) => {
                                    view.import_status = format!(
                                        "portal picker: {} selection(s) — inspecting via bridge…",
                                        paths.len()
                                    );
                                    crate::screens::spawn_inspect(view, paths);
                                }
                                Ok(None) => {
                                    view.import_status =
                                        "portal picker cancelled (no selection)".into();
                                }
                                Err(why) => {
                                    crate::screens::portal_env_fallback(view, &why);
                                }
                            }
                            cx.notify();
                        }
                    }
                    if view.bridge_op_rx.is_some() || view.settings_dirty {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Drain queued frames, keep the newest. True if anything changed.
    /// Presentation is throttled to ≥100ms per texture: every new
    /// Arc<Image> has a unique id, so gpui re-decodes it from bytes;
    /// swapping at poll rate (40ms) meant loads rarely completed
    /// before replacement (invisible stream area in first shots).
    pub fn poll_stream(&mut self) -> bool {
        // v22 PTS queue: frames queue by PTS; presentation drops
        // behind-clock frames (>250ms late), presents the front
        // frame when within +250ms of the probe audio clock
        // (nearest-to-clock), holds ahead frames. Replaces the
        // v21 latest-only pending design, which starved under
        // out-position gating when decode outran realtime.
        let mut changed = false;
        let mut deferred_returns: Vec<std::sync::Arc<gpui_kit::RenderImage>> = Vec::new();
        if let Some(rx) = &self.stream_rx {
            loop {
                match rx.try_recv() {
                    Ok(StreamMsg::Frame {
                        image,
                        decoded,
                        decode_fps,
                        audio_secs,
                        drift_ms,
                        drift_min_ms,
                        drift_max_ms,
                        audio_chunks,
                        pts_secs,
                    }) => {
                        if pts_secs + 1.0 < self.stream_last_push_pts
                            && self.stream_last_push_pts > 1.0
                        {
                            self.stream_out_epoch_pending = true;
                            // v23: purge old-segment tail already queued
                            // (pts>30 belongs to the finished loop).
                            while let Some((_, fpts)) = self.stream_queue.front() {
                                if *fpts > 30.0 {
                                    if let Some((old, _)) = self.stream_queue.pop_front() {
                                        self.stream_dropped += 1;
                                        deferred_returns.push(old);
                                    }
                                } else {
                                    break;
                                }
                            }
                        }
                        self.stream_last_push_pts = pts_secs;
                        self.stream_decoded = decoded;
                        self.stream_fps = decode_fps;
                        self.stream_audio_secs = audio_secs;
                        self.stream_drift_ms = drift_ms;
                        self.stream_drift_min = drift_min_ms;
                        self.stream_drift_max = drift_max_ms;
                        self.stream_audio_chunks = audio_chunks;
                        if self.stream_queue.len() >= 48 {
                            if let Some((old, _)) = self.stream_queue.pop_front() {
                                self.stream_dropped += 1;
                                deferred_returns.push(old);
                            }
                        }
                        self.stream_queue.push_back((image, pts_secs));
                    }
                    Ok(StreamMsg::Error(e)) => {
                        self.stream_error = Some(e);
                        changed = true;
                    }
                    Ok(StreamMsg::BufferReturned) => {
                        self.stream_buf_returned += 1;
                    }
                    Err(_) => break,
                }
            }
        }
        for old in deferred_returns {
            self.return_frame_buffer(old);
        }
        let out_sr = OUT_SAMPLE_RATE.load(std::sync::atomic::Ordering::SeqCst);
        if out_sr > 0 {
            self.stream_out_secs =
                OUT_FRAMES.load(std::sync::atomic::Ordering::SeqCst) as f64 / out_sr as f64;
        }
        // (epoch applied at presented-wrap in the present branch below)
        // v23 out-gate retry (with PTS queue + pacing): gate on the
        // segment-relative OUT position when the cpal stream is live.
        // v21 latest-only pending starved under this clock; the queue
        // presents nearest-to-clock instead. Falls back to probe.
        let gate_clock = if out_sr > 0 {
            (self.stream_out_secs - self.stream_out_epoch).max(0.0)
        } else {
            self.stream_audio_secs
        };
        // v22 fix: present the frame NEAREST the clock (last one
        // with pts <= clock+0.25), dropping everything older.
        // Front-pop presentation starved (attempt 1: displayed 6)
        // because the probe clock is paced ahead of decode, so the
        // oldest queued frame is always >250ms behind the clock.
        let mut present_at: Option<usize> = None;
        for (i, (_, fpts)) in self.stream_queue.iter().enumerate() {
            if *fpts <= gate_clock + 0.25 || self.stream_frame.is_none() {
                present_at = Some(i);
            } else {
                break;
            }
        }
        if let Some(idx) = present_at {
            for _ in 0..idx {
                if let Some((old, _)) = self.stream_queue.pop_front() {
                    self.stream_dropped += 1;
                    self.return_frame_buffer(old);
                }
            }
            if let Some((image, pts)) = self.stream_queue.pop_front() {
                if pts + 1.0 < self.stream_pts && self.stream_pts > 1.0 {
                    // Presented wrap: align out-clock epoch here (not at
                    // push-wrap, which fires ~1s earlier under pacing).
                    self.stream_out_epoch = self.stream_out_secs;
                    self.stream_out_epoch_pending = false;
                }
                if let Some(old) = self.stream_frame.take() {
                    self.return_frame_buffer(old);
                }
                self.stream_frame = Some(image);
                self.stream_pts = pts;
                self.stream_last_present = Some(Instant::now());
                self.stream_displayed += 1;
                changed = true;
            }
        } else if self.stream_queue.is_empty() {
            if self.stream_playing && self.stream_started {
                self.stream_blank += 1;
            }
        } else {
            self.stream_held += 1;
            changed = true;
        }
        QUEUE_DEPTH.store(self.stream_queue.len(), Ordering::SeqCst);
        QUEUE_MAX_DEPTH.fetch_max(self.stream_queue.len(), Ordering::SeqCst);
        self.stream_queue_max = QUEUE_MAX_DEPTH.load(Ordering::SeqCst);
        changed
    }

    /// v18: hand a dropped/presented frame's allocation back to the
    /// worker for reuse. RenderImage exposes no buffer reclaim
    /// (assets.rs: new/as_bytes/size/delay/frame_count only), so the
    /// returned Vec is a same-size dummy allocation — it keeps the
    /// worker's pool warm without pretending to move GPU memory.
    /// The 8MB texture-upload churn remains (documented limit).
    fn return_frame_buffer(&mut self, frame: std::sync::Arc<gpui_kit::RenderImage>) {
        let n = {
            let sz = frame.size(0);
            (sz.width.0 as f32 * sz.height.0 as f32 * 4.0) as usize
        };
        drop(frame);
        if n > 0 {
            if let Some(tx) = &self.stream_buf_tx {
                let _ = tx.send(vec![0u8; n]);
            }
        }
    }

    /// Map the dummy 100s timeline playhead onto the 60s clip.
    pub fn playhead_clip_secs(&self) -> f64 {
        (self.playhead * CLIP_SECS as f32) as f64
    }
}

// --- Minimal PNG encoder: stored (uncompressed) zlib blocks. ---
// Fine for a 320x180 spike (decode cost lands in gpui's image
// loader; measured honestly via the fps counter).

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

#[allow(dead_code)] // kept from v8 PNG path; superseded by RenderImage (v9)
pub fn encode_png_rgb(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw: Vec<u8> = Vec::with_capacity((w * 3 + 1) as usize * h as usize);
    for row in rgb.chunks_exact((w * 3) as usize) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut zlib: Vec<u8> = vec![0x78, 0x01];
    let mut off = 0;
    loop {
        let take = (raw.len() - off).min(65535);
        let fin = if off + take >= raw.len() { 1u8 } else { 0u8 };
        zlib.push(fin);
        zlib.extend_from_slice(&(take as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(take as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[off..off + take]);
        off += take;
        if fin == 1 {
            break;
        }
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png: Vec<u8> = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr: Vec<u8> = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit truecolor, no interlace
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

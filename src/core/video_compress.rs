//! Native bundled FFmpeg video compression, real-time progress parsing,
//! cancellation, and non-overwriting file save helpers.
//!
//! Follows `AGENTS.md`:
//! - Strictly uses bundled `compresso_ffmpeg` (never system `ffmpeg`).
//! - Maps `-map 0:V:0` (skipping attached MJPEG cover art).
//! - Streams live progress via `-progress pipe:1`.
//! - Never overwrites outputs silently (`available_output_path`).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::paths::{app_cache_dir, cpu_thread_count};
use super::probe::ProbedMedia;
use super::settings::DomainSettings;
use super::tools::{tool_command, BundledTool};

#[derive(Debug, Clone)]
pub struct VideoCompressConfig {
    /// `"quality"` or `"targetSize"`
    pub mode: String,
    pub lossless: bool,
    /// 0..=100 (higher = better quality, larger file)
    pub quality: f64,
    /// Target output size in MB (when `mode == "targetSize"`)
    pub target_size_mb: f64,
    pub enable_codec: bool,
    /// `"h264"`, `"h265"`, `"vp9"`, `"av1"`
    pub codec: String,
    pub enable_resolution: bool,
    /// Longer-side target: `2160`, `1440`, `1080`, `720`, `480`, `360`
    pub resolution: u32,
    pub enable_transform: bool,
    /// 0, 90, 180, 270
    pub rotate_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub enable_trim: bool,
    pub trim_start_secs: f64,
    pub trim_end_secs: f64,
    pub enable_speed: bool,
    pub speed: f64,
    pub enable_fps: bool,
    pub fps: u32,
    /// `"same"`, `"mp4"`, `"mov"`, `"mkv"`, `"webm"`, `"mp3"`, `"m4a"`
    pub extension: String,
    // Audio tab
    pub enable_volume: bool,
    pub volume_pct: f64,
    pub remove_audio: bool,
    pub enable_audio_codec: bool,
    pub audio_codec: String,
    pub enable_audio_channels: bool,
    pub audio_channels: u8,
    pub enable_audio_bitrate: bool,
    pub audio_bitrate_kbps: u32,
    // Others tab
    pub keep_metadata: bool,
    pub preset_name: String,
}

impl Default for VideoCompressConfig {
    fn default() -> Self {
        Self {
            mode: "quality".to_string(),
            lossless: false,
            quality: 50.0,
            target_size_mb: 10.0,
            enable_codec: false,
            codec: "h264".to_string(),
            enable_resolution: false,
            resolution: 1080,
            enable_transform: false,
            rotate_deg: 0,
            flip_h: false,
            flip_v: false,
            enable_trim: false,
            trim_start_secs: 0.0,
            trim_end_secs: 0.0,
            enable_speed: false,
            speed: 1.0,
            enable_fps: false,
            fps: 30,
            extension: "same".to_string(),
            enable_volume: false,
            volume_pct: 100.0,
            remove_audio: false,
            enable_audio_codec: false,
            audio_codec: "aac".to_string(),
            enable_audio_channels: false,
            audio_channels: 2,
            enable_audio_bitrate: false,
            audio_bitrate_kbps: 128,
            keep_metadata: false,
            preset_name: "Standard".to_string(),
        }
    }
}

impl VideoCompressConfig {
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
        matches!(self.extension.as_str(), "mp3" | "m4a" | "wav" | "flac" | "ogg")
    }
}

#[derive(Debug, Clone)]
pub struct ClipOutput {
    pub index: u32,
    pub temp_path: PathBuf,
    pub output_size_bytes: u64,
    pub duration_secs: f64,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub saved_path: Option<PathBuf>,
}

/// One exported page file (split PDF or PDF→image output) held in cache until saved.
#[derive(Debug, Clone)]
pub struct DocumentPageOutputUi {
    pub index: u32,
    pub original_page: u32,
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    pub size_bytes: u64,
    pub saved_path: Option<PathBuf>,
    pub thumbnail_path: Option<PathBuf>,
    pub is_saving: bool,
}

#[derive(Debug, Clone)]
pub struct CompressionOutput {
    pub(crate) file_dates: Option<crate::sys::fs_ops::SourceStamp>,
    pub temp_path: PathBuf,
    pub output_size_bytes: u64,
    pub extension: String,
    pub saved_path: Option<PathBuf>,
    pub clips: Vec<ClipOutput>,
    /// Split PDF / PDF→image page outputs (documents).
    pub page_outputs: Vec<DocumentPageOutputUi>,
    pub target_size_not_reached: bool,
    /// All target-size attempts (primary + `other_outputs`), sorted by size ascending.
    pub output_options: Vec<crate::core::domain::OutputOption>,
    /// Target size budget in bytes when compressed in targetSize mode.
    pub target_size_bytes: Option<u64>,
    pub original_trashed: bool,
    /// Alternative output currently being previewed after an initial save.
    pub preview_option: Option<crate::core::domain::OutputOption>,
}

impl CompressionOutput {
    pub fn finish_group(&mut self, original: Option<&Path>) {
        let Some(original) = original.filter(|_| !self.original_trashed) else { return };
        let paths: Option<Vec<_>> = self.clips.iter().map(|c| c.saved_path.as_deref())
            .chain(self.page_outputs.iter().map(|p| p.saved_path.as_deref())).collect();
        if let Some(paths) = paths {
            self.original_trashed = crate::sys::fs_ops::trash_after_save(original, &paths);
        }
    }

    // A cancel click can race the handoff from the worker to the UI.
    pub fn unless_cancelled(result: Result<Self, String>, cancelled: bool) -> Result<Self, String> {
        if !cancelled { return result; }
        if let Ok(out) = result {
            out.discard_unsaved_files();
            for option in out.output_options {
                let _ = std::fs::remove_file(option.file_path);
            }
            for page in out.page_outputs {
                if let Some(thumb) = page.thumbnail_path {
                    let _ = std::fs::remove_file(thumb);
                }
            }
        }
        Err("cancelled".to_string())
    }

    pub fn discard_unsaved_files(&self) {
        // For page exports temp_path aliases the first page, even after a partial save.
        if !self.page_outputs.is_empty() {
            for page in &self.page_outputs {
                if page.saved_path.is_none() {
                    let _ = std::fs::remove_file(&page.path);
                }
            }
            return;
        }
        if self.saved_path.is_none() {
            let _ = std::fs::remove_file(&self.temp_path);
        }
        for clip in &self.clips {
            if clip.saved_path.is_none() {
                let _ = std::fs::remove_file(&clip.temp_path);
            }
        }
    }

    pub fn output_count(&self) -> u32 {
        self.page_outputs.len().max(self.clips.len()).max(1) as u32
    }
}

/// Compress `media` to a temporary file inside `app_cache_dir()/outputs/` using bundled `compresso_ffmpeg`.
/// Calls `on_progress(0.0..=1.0)` as frames are encoded, and aborts cleanly if `cancel` is set.
pub fn compress_video(
    media: &ProbedMedia,
    cfg: &VideoCompressConfig,
    domain: &DomainSettings,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(f32),
) -> Result<CompressionOutput, String> {
    let out_ext = cfg.resolved_extension(&media.extension);
    let cache_dir = app_cache_dir()
        .ok_or_else(|| "Cache directory unavailable".to_string())?
        .join("outputs");
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("Could not create cache dir: {e}"))?;

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temp_path = cache_dir.join(format!("{}-{now_ms}.{out_ext}", media.id));

    let effective_duration = compute_effective_duration(media, cfg);

    // Try hardware acceleration on macOS first when enabled and eligible, falling back to CPU.
    let try_hw = cfg!(target_os = "macos")
        && domain.use_hardware_acceleration
        && !cfg.lossless
        && !cfg.is_audio_output()
        && matches!(
            if cfg.enable_codec {
                cfg.codec.as_str()
            } else {
                "h264"
            },
            "h264" | "h265"
        );

    let result = if try_hw {
        match run_ffmpeg_pass(
            media,
            cfg,
            domain,
            &temp_path,
            effective_duration,
            true,
            &cancel,
            &mut on_progress,
        ) {
            Ok(()) => Ok(()),
            Err(err) if cancel.load(Ordering::SeqCst) => Err(err),
            Err(_) => {
                // Automatic CPU fallback
                run_ffmpeg_pass(
                    media,
                    cfg,
                    domain,
                    &temp_path,
                    effective_duration,
                    false,
                    &cancel,
                    &mut on_progress,
                )
            }
        }
    } else {
        run_ffmpeg_pass(
            media,
            cfg,
            domain,
            &temp_path,
            effective_duration,
            false,
            &cancel,
            &mut on_progress,
        )
    };

    if let Err(err) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }

    let output_size_bytes = std::fs::metadata(&temp_path)
        .map(|m| m.len())
        .map_err(|e| format!("Compressed output missing: {e}"))?;

    on_progress(1.0);
    Ok(CompressionOutput {
        temp_path,
        output_size_bytes,
        extension: out_ext,
        saved_path: None,
        clips: Vec::new(),
        page_outputs: Vec::new(),
        target_size_not_reached: false,
        output_options: Vec::new(),
        target_size_bytes: None,
        original_trashed: false,
        file_dates: None,
        preview_option: None,
    })
}

fn compute_effective_duration(media: &ProbedMedia, cfg: &VideoCompressConfig) -> f64 {
    let base = media.duration_secs.unwrap_or(0.0).max(0.1);
    let trimmed = if cfg.enable_trim {
        let start = cfg.trim_start_secs.max(0.0);
        let end = if cfg.trim_end_secs > start {
            cfg.trim_end_secs.min(base)
        } else {
            base
        };
        (end - start).max(0.1)
    } else {
        base
    };
    if cfg.enable_speed && cfg.speed > 0.05 {
        (trimmed / cfg.speed).max(0.1)
    } else {
        trimmed
    }
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg_pass(
    media: &ProbedMedia,
    cfg: &VideoCompressConfig,
    domain: &DomainSettings,
    out_path: &Path,
    effective_duration: f64,
    use_hw: bool,
    cancel: &Arc<AtomicBool>,
    on_progress: &mut impl FnMut(f32),
) -> Result<(), String> {
    let mut cmd = tool_command(BundledTool::Ffmpeg)?;
    cmd.arg("-y").arg("-v").arg("error");

    if cfg.enable_trim && cfg.trim_start_secs > 0.0 {
        cmd.args(["-ss", &format!("{:.3}", cfg.trim_start_secs)]);
    }
    cmd.arg("-i").arg(&media.path);
    if cfg.enable_trim && cfg.trim_end_secs > cfg.trim_start_secs {
        let dur = cfg.trim_end_secs - cfg.trim_start_secs;
        cmd.args(["-t", &format!("{:.3}", dur)]);
    }

    let threads = domain
        .cpu_thread_limit
        .unwrap_or_else(cpu_thread_count)
        .max(1);
    cmd.args(["-threads", &threads.to_string()]);

    let is_audio_out = cfg.is_audio_output();

    if is_audio_out {
        cmd.args(["-vn", "-map", "0:a:0?"]);
    } else {
        // Rule #4: ALWAYS select primary video stream `0:V:0` (skips attached cover art)
        cmd.args(["-map", "0:V:0"]);
        if cfg.remove_audio {
            cmd.arg("-an");
        } else {
            cmd.args(["-map", "0:a?"]);
        }

        // Video filter graph: speed -> transforms -> scale
        let mut vf: Vec<String> = Vec::new();
        if cfg.enable_speed && (cfg.speed - 1.0).abs() > 0.01 {
            vf.push(format!("setpts={:.4}*PTS", 1.0 / cfg.speed));
        }
        if cfg.enable_transform {
            match cfg.rotate_deg % 360 {
                90 => vf.push("transpose=1".to_string()),
                180 => vf.push("transpose=1,transpose=1".to_string()),
                270 => vf.push("transpose=2".to_string()),
                _ => {}
            }
            if cfg.flip_h {
                vf.push("hflip".to_string());
            }
            if cfg.flip_v {
                vf.push("vflip".to_string());
            }
        }
        if cfg.enable_resolution && cfg.resolution >= 240 {
            let max_side = cfg.resolution;
            let (w, h) = (media.width.unwrap_or(1920), media.height.unwrap_or(1080));
            if w >= h {
                vf.push(format!("scale='min({max_side},iw)':-2"));
            } else {
                vf.push(format!("scale=-2:'min({max_side},ih)'"));
            }
        }
        if !vf.is_empty() {
            cmd.args(["-vf", &vf.join(",")]);
        }

        if cfg.enable_fps && cfg.fps > 0 {
            cmd.args(["-r", &cfg.fps.to_string()]);
        }

        // Codec & quality / target-size bitrate
        let codec_key = if cfg.enable_codec {
            cfg.codec.as_str()
        } else if cfg.resolved_extension(&media.extension) == "webm" {
            "vp9"
        } else {
            "h264"
        };

        let is_target_size = cfg.mode == "targetSize" && !cfg.lossless;
        if is_target_size {
            let total_bits = (cfg.target_size_mb.max(0.2) * 8.0 * 1024.0 * 1024.0) * 0.94;
            let audio_bps = if cfg.remove_audio {
                0.0
            } else {
                (cfg.audio_bitrate_kbps as f64) * 1000.0
            };
            let video_kbps = (((total_bits / effective_duration) - audio_bps) / 1000.0)
                .clamp(120.0, 50_000.0) as u32;
            apply_video_codec(&mut cmd, codec_key, use_hw, None, Some(video_kbps));
        } else if cfg.lossless {
            cmd.args(["-c:v", "libx264", "-crf", "0", "-preset", "medium"]);
        } else {
            // Map UI Quality 0..=100 -> CRF 40..=16 (or VideoToolbox q:v 30..=80)
            let q = cfg.quality.clamp(0.0, 100.0);
            let crf = (40.0 - (q / 100.0) * 24.0).round() as u32;
            apply_video_codec(&mut cmd, codec_key, use_hw, Some((q, crf)), None);
        }

        cmd.args(["-pix_fmt", "yuv420p"]);
        let ext = cfg.resolved_extension(&media.extension);
        if matches!(ext.as_str(), "mp4" | "mov") {
            cmd.args(["-movflags", "+faststart"]);
        }
    }

    // Audio encoding
    if !cfg.remove_audio || is_audio_out {
        let mut af: Vec<String> = Vec::new();
        if cfg.enable_speed && (cfg.speed - 1.0).abs() > 0.01 {
            let mut rem = cfg.speed.clamp(0.25, 4.0);
            while rem > 2.0 {
                af.push("atempo=2.0".to_string());
                rem /= 2.0;
            }
            while rem < 0.5 {
                af.push("atempo=0.5".to_string());
                rem *= 2.0;
            }
            af.push(format!("atempo={rem:.4}"));
        }
        if cfg.enable_volume && (cfg.volume_pct - 100.0).abs() > 0.5 {
            af.push(format!("volume={:.3}", (cfg.volume_pct / 100.0).max(0.0)));
        }
        if !af.is_empty() {
            cmd.args(["-af", &af.join(",")]);
        }

        let ac = if cfg.enable_audio_codec {
            match cfg.audio_codec.as_str() {
                "opus" => "libopus",
                "mp3" => "libmp3lame",
                "flac" => "flac",
                "copy" => "copy",
                _ => "aac",
            }
        } else if cfg.resolved_extension(&media.extension) == "mp3" {
            "libmp3lame"
        } else if cfg.resolved_extension(&media.extension) == "webm" {
            "libopus"
        } else {
            "aac"
        };
        cmd.args(["-c:a", ac]);
        if ac != "copy" && ac != "flac" {
            let br = if cfg.enable_audio_bitrate {
                cfg.audio_bitrate_kbps
            } else {
                128
            };
            cmd.args(["-b:a", &format!("{br}k")]);
        }
        if cfg.enable_audio_channels && ac != "copy" {
            cmd.args(["-ac", &cfg.audio_channels.to_string()]);
        }
    }

    if !cfg.keep_metadata {
        cmd.args(["-map_metadata", "-1"]);
    }

    cmd.args(["-progress", "pipe:1", "-nostats"])
        .arg(out_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start bundled FFmpeg: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to read FFmpeg progress pipe".to_string())?;
    let reader = BufReader::new(stdout);
    let total_us = (effective_duration * 1_000_000.0).max(1.0);

    for line in reader.lines() {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Compression cancelled".to_string());
        }
        if let Ok(line) = line {
            if let Some(val) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = val.trim().parse::<f64>() {
                    let frac = (us / total_us).clamp(0.0, 0.99) as f32;
                    on_progress(frac);
                }
            } else if line.trim() == "progress=end" {
                on_progress(1.0);
            }
        }
    }

    if cancel.load(Ordering::SeqCst) {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Compression cancelled".to_string());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("FFmpeg wait failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr.lines().last().unwrap_or("Unknown FFmpeg error");
        return Err(format!("FFmpeg failed: {tail}"));
    }
    Ok(())
}

fn apply_video_codec(
    cmd: &mut std::process::Command,
    codec_key: &str,
    use_hw: bool,
    quality: Option<(f64, u32)>,
    bitrate_kbps: Option<u32>,
) {
    match (codec_key, use_hw) {
        ("h265", true) => {
            cmd.args(["-c:v", "hevc_videotoolbox", "-tag:v", "hvc1"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((q, _)) = quality {
                let vt_q = (30.0 + (q / 100.0) * 50.0).round() as u32;
                cmd.args(["-q:v", &vt_q.to_string()]);
            }
        }
        ("h264", true) => {
            cmd.args(["-c:v", "h264_videotoolbox"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((q, _)) = quality {
                let vt_q = (30.0 + (q / 100.0) * 50.0).round() as u32;
                cmd.args(["-q:v", &vt_q.to_string()]);
            }
        }
        ("h265", false) => {
            cmd.args(["-c:v", "libx265", "-tag:v", "hvc1", "-preset", "medium"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((_, crf)) = quality {
                cmd.args(["-crf", &crf.to_string()]);
            }
        }
        ("vp9", _) => {
            cmd.args(["-c:v", "libvpx-vp9"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((_, crf)) = quality {
                cmd.args(["-crf", &crf.to_string(), "-b:v", "0"]);
            }
        }
        ("av1", _) => {
            cmd.args(["-c:v", "libsvtav1"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((_, crf)) = quality {
                cmd.args(["-crf", &crf.to_string()]);
            }
        }
        _ => {
            cmd.args(["-c:v", "libx264", "-preset", "medium"]);
            if let Some(br) = bitrate_kbps {
                cmd.args(["-b:v", &format!("{br}k")]);
            } else if let Some((_, crf)) = quality {
                cmd.args(["-crf", &crf.to_string()]);
            }
        }
    }
}

/// Render the output filename stem from `output_file_name_template` (e.g. `compressO-{name}`).
pub fn render_output_stem(original: &Path, template: &str, preset_name: &str) -> String {
    let orig_stem = original
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let tpl = template.trim();
    if tpl.is_empty() {
        return orig_stem.to_string();
    }
    tpl.replace("{name}", orig_stem)
        .replace("{preset}", preset_name)
        .replace("{date}", "2026-12-11")
        .replace("{time}", "00-00")
}

/// Find a non-clashing output path (never overwrites existing files).
pub fn available_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 1..10_000 {
        let candidate = dir.join(format!("{stem} ({n}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// Effective save configuration for an item after applying any preset-level
/// output overrides (`preset.output`) on top of global `DomainSettings`.
#[derive(Clone, Debug)]
pub struct EffectiveSaveConfig {
    pub save_location: crate::core::settings::SaveLocation,
    pub save_folder: Option<String>,
    pub file_name_template: String,
    pub replace_original: bool,
    pub save_larger_outputs: bool,
}

pub fn resolve_effective_save_config(
    domain: &DomainSettings,
    presets_store: &crate::core::presets::PresetsStoreData,
    preset_id: &str,
) -> EffectiveSaveConfig {
    let mut cfg = EffectiveSaveConfig {
        save_location: domain.save_location.clone(),
        save_folder: domain.save_folder.clone(),
        file_name_template: domain.output_file_name_template.clone(),
        replace_original: domain.replace_original_files,
        save_larger_outputs: domain.save_larger_outputs,
    };
    let Some(preset) = presets_store.presets.iter().find(|p| p.id == preset_id) else {
        return cfg;
    };
    let Some(out) = preset.output.as_ref().and_then(|v| v.as_object()) else {
        return cfg;
    };
    if let Some(loc) = out.get("saveLocation").and_then(|v| v.as_str()) {
        match loc {
            "sameFolder" => cfg.save_location = crate::core::settings::SaveLocation::SameFolder,
            "fixedFolder" => cfg.save_location = crate::core::settings::SaveLocation::FixedFolder,
            "ask" => cfg.save_location = crate::core::settings::SaveLocation::Ask,
            _ => {} // "standard" / unknown -> inherit global
        }
    }
    if let Some(folder) = out.get("saveFolder").and_then(|v| v.as_str()) {
        if !folder.trim().is_empty() {
            cfg.save_folder = Some(folder.to_string());
        }
    }
    if let Some(tpl) = out.get("fileNameTemplate").and_then(|v| v.as_str()) {
        cfg.file_name_template = tpl.to_string();
    } else if let Some(prefix) = out.get("filePrefix").and_then(|v| v.as_str()) {
        if !prefix.is_empty() {
            cfg.file_name_template = format!("{prefix}{{name}}");
        }
    }
    cfg
}

/// Returns `true` when `path` lives inside CompressO's app data or cache
/// directory (e.g. a pasted clipboard image), so `SameFolder` auto-save is
/// skipped and the user gets a manual Save button instead.
pub fn is_in_app_data_dir(path: &Path) -> bool {
    if let Some(data_dir) = crate::core::paths::app_data_dir() {
        if path.starts_with(&data_dir) {
            return true;
        }
    }
    if let Some(cache_dir) = crate::core::paths::app_cache_dir() {
        if path.starts_with(&cache_dir) {
            return true;
        }
    }
    false
}

/// Collect all output file paths for clipboard copy: every clip when split into
/// clips, otherwise the single compressed output file.
pub fn output_files_for_clipboard(out: &CompressionOutput) -> Vec<PathBuf> {
    if !out.page_outputs.is_empty() {
        return out
            .page_outputs
            .iter()
            .map(|page| page.saved_path.clone().unwrap_or_else(|| page.path.clone()))
            .collect();
    }
    if !out.clips.is_empty() {
        out.clips
            .iter()
            .map(|c| c.saved_path.clone().unwrap_or_else(|| c.temp_path.clone()))
            .filter(|p| p.exists())
            .collect()
    } else {
        let p = out.saved_path.clone().unwrap_or_else(|| out.temp_path.clone());
        if p.exists() { vec![p] } else { Vec::new() }
    }
}

/// Move (or copy + delete across filesystems) `temp_path` to `dest_path`.
pub fn move_output_file(temp_path: &Path, dest_path: &Path, dates: Option<crate::sys::fs_ops::SourceStamp>) -> Result<(), String> {
    move_output_file_with_replace(temp_path, dest_path, None, dates).map(|_| ())
}

pub fn move_output_file_with_replace(
    temp_path: &Path,
    dest_path: &Path,
    replace_original: Option<&Path>,
    dates: Option<crate::sys::fs_ops::SourceStamp>,
) -> Result<bool, String> {
    let trashed = crate::sys::fs_ops::save_output(temp_path, dest_path, replace_original, dates)?;
    crate::sys::output_registry::remember(&crate::core::host::AppHandle::new(), dest_path);
    Ok(trashed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::probe::probe_media;

    #[test]
    fn compresses_real_sample_video_with_bundled_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let sample = dir.path().join("sample.mp4");
        let status = tool_command(BundledTool::Ffmpeg)
            .unwrap()
            .args([
                "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:d=2:r=24",
                "-c:v", "libx264", "-preset", "ultrafast",
            ])
            .arg(&sample)
            .status()
            .unwrap();
        assert!(status.success(), "generate video fixture");
        let media = probe_media(sample, None).expect("probe sample.mp4");
        assert_eq!(media.width, Some(1280));
        assert_eq!(media.height, Some(720));

        let mut cfg = VideoCompressConfig::default();
        cfg.quality = 40.0;
        let domain = DomainSettings::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut saw_progress = false;
        let out = compress_video(&media, &cfg, &domain, cancel, |p| {
            if p > 0.0 {
                saw_progress = true;
            }
        })
        .expect("compress_video failed");

        assert!(saw_progress, "expected progress updates from FFmpeg");
        assert!(out.temp_path.is_file());
        assert!(out.output_size_bytes > 0);
        let _ = std::fs::remove_file(&out.temp_path);
    }
}

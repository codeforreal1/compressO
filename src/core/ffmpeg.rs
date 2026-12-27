use crate::core::cpu_limit;
use crate::core::domain::{
    AudioConfig, BatchCompressionResult, BatchVideoCompressionProgress,
    BatchVideoIndividualCompressionResult, CustomEvents,
    MediaMetadataConfig, MediaTransform, MediaTransformCrop, MediaTransformHistory, OutputOption,
    SubtitleStream, SubtitlesConfig, TargetSize, VideoClipResult, VideoClipsConfig,
    VideoCompressionConfig, VideoCompressionProgress, VideoCompressionResult, VideoSequenceConfig,
    VideoThumbnail, VideoTrimSegment, VideoWatermarkConfig,
};
use crate::core::sequence::{build_concat_list, sequence_input_args};
mod voice;
use voice::{VoiceInput, VoiceProgress};
use crate::core::ffprobe::FFPROBE;
use crate::core::hardware_encoder;
use crate::core::image::ImageCompressor;
use crate::core::image_info::ImageInfo;
use crate::core::image_dynamic_range::{DynamicRange, ImageDynamicRangeConfig};
use crate::core::media_process::{CancelCallback, MediaProcessExecutorBuilder};
use crate::core::video_dynamic_range::{self, Operation as DynamicRangeOperation};
use crate::core::host::AppHandle;
use crate::sys::fs::{get_file_metadata};
use crate::utils;
use nanoid::nanoid;
use regex::Regex;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::Ordering,
        Arc,
    },
};

#[derive(Clone, Default)]
struct PreProbedInput {
    audio_streams: Option<Vec<crate::core::domain::AudioStream>>,
    source_color: Option<
        Option<(
            video_dynamic_range::VideoColor,
            video_dynamic_range::VideoDynamicRangeInfo,
        )>,
    >,
    source_video_bitrate: Option<Option<u64>>,
}

pub struct FFMPEG {
    app: Option<AppHandle>,
    assets_dir: PathBuf,
    owner_window: Option<String>,
    /// Only this part of the input is read (its start & length in seconds), see `with_input_range`
    input_range: Option<(f64, f64)>,
    /// Overrides the hardware acceleration setting, see `with_hardware_acceleration`
    hardware_acceleration: Option<bool>,
    /// Overrides the global CPU thread limit (`Some(0)` = all threads), see `with_cpu_thread_limit`
    cpu_thread_limit: Option<usize>,
    /// Cached probe data reused across estimation samples so each sample does not respawn ffprobe
    pre_probed: Option<PreProbedInput>,
    /// When set, the input is an image sequence rather than a single video file
    sequence: Option<VideoSequenceConfig>,
}

use crate::core::contract::spec::{
    AUDIO_OUTPUT_FORMATS as AUDIO_EXTENSIONS, VIDEO_INPUT_EXTENSIONS as EXTENSIONS,
};

/// No clip can be shorter than this
const MIN_CLIP_LENGTH_SECONDS: f64 = 1.0;

/// Audio codec for an audio-only output: the requested one when the format supports it, otherwise
/// the format's usual codec
fn audio_output_codec(extension: &str, requested_codec: Option<&str>) -> String {
    let supported_codecs: &[&str] = match extension {
        "mp3" => &["libmp3lame"],
        "m4a" => &["aac", "alac"],
        "wav" => &["pcm_s16le"],
        "flac" => &["flac"],
        "ogg" => &["libvorbis", "libopus", "flac"],
        "opus" => &["libopus"],
        _ => &[],
    };
    match requested_codec {
        Some(codec) if supported_codecs.contains(&codec) => codec.to_string(),
        _ => supported_codecs.first().copied().unwrap_or("copy").to_string(),
    }
}

/// Container whose capabilities (codecs, subtitles, thumbnails) apply to the extension.
/// Output bytes required from FFmpeg (`total_size`) before emitting timed progress, so empty
/// lookahead ticks (`total_size=0`) and tiny container headers (`total_size=48`) keep the UI idle
/// until encoded media payload starts flushing.
const MIN_PROGRESS_OUTPUT_BYTES: u64 = 1024;

/// Parses FFmpeg `-progress -` key/value stdout lines across `\n`, `\r`, or `\r\n` boundaries.
struct FfmpegProgressTracker {
    last_total_size: Option<u64>,
    scale: f64,
    offset_secs: f64,
    require_output_bytes: bool,
}

impl Default for FfmpegProgressTracker {
    fn default() -> Self {
        Self {
            last_total_size: None,
            scale: 1.0,
            offset_secs: 0.0,
            require_output_bytes: true,
        }
    }
}

impl FfmpegProgressTracker {
    fn with_pass(scale: f64, offset_secs: f64, require_output_bytes: bool) -> Self {
        Self {
            last_total_size: None,
            scale,
            offset_secs,
            require_output_bytes,
        }
    }

    fn feed_line(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("total_size=") {
            self.last_total_size = value.trim().parse::<u64>().ok();
            return None;
        }
        let duration = trimmed.strip_prefix("out_time=")?.trim();
        let secs = parse_ffmpeg_duration_secs(duration)?;
        if self.require_output_bytes
            && matches!(self.last_total_size, Some(bytes) if bytes < MIN_PROGRESS_OUTPUT_BYTES)
        {
            return None;
        }
        if (self.scale - 1.0).abs() < f64::EPSILON && self.offset_secs == 0.0 {
            Some(duration.to_string())
        } else {
            Some(format_ffmpeg_duration(self.offset_secs + secs * self.scale))
        }
    }
}

fn parse_ffmpeg_duration_secs(text: &str) -> Option<f64> {
    if text.is_empty() || text.eq_ignore_ascii_case("N/A") || text.starts_with('-') {
        return None;
    }
    let mut seconds = 0.0;
    for part in text.split(':') {
        let value = part.parse::<f64>().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        seconds = seconds * 60.0 + value;
    }
    (seconds > 0.0).then_some(seconds)
}

fn format_ffmpeg_duration(seconds: f64) -> String {
    let clamped = seconds.max(0.0);
    let total_us = (clamped * 1_000_000.0).round() as u64;
    let us = total_us % 1_000_000;
    let total_secs = total_us / 1_000_000;
    let s = total_secs % 60;
    let m = (total_secs / 60) % 60;
    let h = total_secs / 3600;
    format!("{h:02}:{m:02}:{s:02}.{us:06}")
}

fn build_ffmpeg_progress_callback_with_pass(
    app: Option<AppHandle>,
    video_id: String,
    batch_id: String,
    scale: f64,
    offset_secs: f64,
    require_output_bytes: bool,
    voice: Option<Arc<VoiceProgress>>,
) -> crate::core::media_process::StdoutCallback {
    let tracker = std::sync::Mutex::new(FfmpegProgressTracker::with_pass(
        scale,
        offset_secs,
        require_output_bytes,
    ));
    Arc::new(move |_process_index: usize, stdout_line: String| {
        let duration = {
            let Ok(mut guard) = tracker.lock() else {
                return;
            };
            guard.feed_line(&stdout_line)
        };
        if let Some(duration) = duration {
            if let Some(progress) = &voice {
                if let Some(seconds) = parse_ffmpeg_duration_secs(&duration) {
                    progress.encode(seconds);
                }
                return;
            }
            let video_progress = VideoCompressionProgress {
                video_id: video_id.clone(),
                batch_id: batch_id.clone(),
                current_duration: duration,
            };
            crate::core::host::emit_opt(
                app.as_ref(),
                CustomEvents::VideoCompressionProgress.as_ref(),
                video_progress,
            );
        }
    })
}

/// Container whose capabilities (codecs, subtitles, thumbnails) apply to the extension.
fn output_container(extension: &str) -> &str {
    match extension {
        "m4v" => "mp4",
        "mts" | "m2ts" => "ts",
        _ => extension,
    }
}

fn mono_pan_for_denoise(audio_config: &AudioConfig) -> Option<&'static str> {
    let channel_config = audio_config.audio_channel_config.as_ref()?;
    if channel_config.channel_layout.as_deref() != Some("mono") {
        return None;
    }
    let mono_source = channel_config.mono_source.as_ref()?;
    match (mono_source.left, mono_source.right) {
        (true, false) => Some("pan=mono|c0=c0"),
        (false, true) => Some("pan=mono|c0=c1"),
        _ => None,
    }
}

fn build_internal_denoise_filter(
    track_index: usize,
    trim_segments: Option<&Vec<VideoTrimSegment>>,
    mono_pan: Option<&str>,
) -> Option<String> {
    let pan_comma = mono_pan.map(|p| format!(",{p}")).unwrap_or_default();
    if let Some(segments) = trim_segments.filter(|s| !s.is_empty()) {
        if segments.len() == 1 {
            let seg = &segments[0];
            return Some(format!(
                "[0:a:{track_index}]atrim={}:{},asetpts=PTS-STARTPTS{pan_comma}[denoise_in]",
                seg.start, seg.end
            ));
        }
        let mut parts = Vec::with_capacity(segments.len());
        let mut labels = Vec::with_capacity(segments.len());
        for (i, seg) in segments.iter().enumerate() {
            let label = format!("da{i}");
            labels.push(format!("[{label}]"));
            parts.push(format!(
                "[0:a:{track_index}]atrim={}:{},asetpts=PTS-STARTPTS[{label}]",
                seg.start, seg.end
            ));
        }
        return Some(format!(
            "{}; {} concat=n={}:v=0:a=1{pan_comma}[denoise_in]",
            parts.join("; "),
            labels.join(""),
            segments.len()
        ));
    }
    mono_pan.map(|pan| format!("[0:a:{track_index}]{pan}[denoise_in]"))
}

/// The start & end of each clip of a video, the last one shorter when the length is not a multiple
/// of `clip_length`
fn clip_ranges(duration: f64, clip_length: f64) -> Vec<(f64, f64)> {
    if clip_length <= 0.0 || clip_length >= duration {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut start = 0.0;
    while start < duration - 0.001 {
        let end = (start + clip_length).min(duration);
        if end - start <= 0.001 {
            break;
        }
        ranges.push((start, end));
        start = end;
    }
    // Container timing can leave a few milliseconds over: keep them in the last clip instead of
    // making a clip of a few milliseconds
    if ranges.len() > 2 {
        let last_length = ranges.last().map(|(start, end)| end - start).unwrap_or(0.0);
        if last_length < 1.0 {
            let (_, end) = ranges.pop().unwrap();
            if let Some(previous) = ranges.last_mut() {
                previous.1 = end;
            }
        }
    }
    ranges
}

/// The encoders of the bundled ffmpeg (`ffmpeg -encoders`), read once
static FFMPEG_ENCODERS: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();

/// Whether the bundled ffmpeg has an encoder (builds differ, e.g. not all have SVT-AV1)
async fn has_encoder(app: Option<&AppHandle>, name: &str) -> bool {
    let encoders = FFMPEG_ENCODERS
        .get_or_init(|| async {
            let resolved = match app {
                Some(app) => super::tool_bundle::command(app, "ffmpeg"),
                None => super::tool_bundle::command_plain("ffmpeg"),
            };
            let Ok(mut command) = resolved.map(tokio::process::Command::from) else {
                return String::new();
            };
            command
                .args(["-hide_banner", "-encoders"])
                .output()
                .await
                .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
                .unwrap_or_default()
        })
        .await;
    // Lines like ` V....D libsvtav1            SVT-AV1(...)`
    encoders
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(name))
}

impl FFMPEG {
    pub fn new(app: &AppHandle) -> Result<Self, String> {
        let assets_dir = super::compression_job::assets(app)?;

        Ok(Self {
            app: Some(app.to_owned()),
            assets_dir,
            owner_window: None,
            input_range: None,
            hardware_acceleration: None,
            cpu_thread_limit: None,
            pre_probed: None,
            sequence: None,
        })
    }

    /// Plain-host constructor (v34): no AppHandle — tool
    /// resolution via `command_plain`, emits via the installed
    /// event sink, process execution via the plain builder.
    /// Requires `host::init_plain_host` + `prepare_tools_plain`.
    pub fn new_plain() -> Result<Self, String> {
        let base_dir = crate::core::paths::app_cache_dir()
            .or_else(|| crate::core::host::host_paths().and_then(|h| h.app_data_dir()))
            .ok_or_else(|| "app cache/data dir unavailable".to_string())?;
        let assets_dir = base_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).map_err(|e| e.to_string())?;
        Ok(Self {
            app: None,
            assets_dir,
            owner_window: None,
            input_range: None,
            hardware_acceleration: None,
            cpu_thread_limit: None,
            pre_probed: None,
            sequence: None,
        })
    }

    fn tool_command(&self, tool: &str) -> Result<std::process::Command, String> {
        match &self.app {
            Some(app) => super::tool_bundle::command(app, tool),
            None => super::tool_bundle::command_plain(tool),
        }
    }

    fn probe(&self) -> Result<FFPROBE, String> {
        match &self.app {
            Some(app) => FFPROBE::new(app),
            None => FFPROBE::new_plain(),
        }
    }

    fn executor_builder(&self) -> MediaProcessExecutorBuilder {
        match &self.app {
            Some(app) => MediaProcessExecutorBuilder::new(app.clone()),
            None => MediaProcessExecutorBuilder::new_plain(),
        }
    }

    fn new_like(&self) -> Result<Self, String> {
        match &self.app {
            Some(app) => Self::new(app).map(|f| f.with_owner_window_opt(self.owner_window.as_deref())),
            None => Self::new_plain().map(|f| f.with_owner_window_opt(self.owner_window.as_deref())),
        }
    }

    fn image_compressor(&self) -> Result<super::image::ImageCompressor, String> {
        match &self.app {
            Some(app) => super::image::ImageCompressor::new(app),
            None => super::image::ImageCompressor::new_plain(),
        }
    }

    fn window_missing(&self, label: &str) -> bool {
        match &self.app {
            Some(app) => app.get_webview_window(label).is_none(),
            None => true,
        }
    }

    fn with_pre_probed(mut self, pre_probed: Option<PreProbedInput>) -> Self {
        self.pre_probed = pre_probed;
        self
    }

    /// Encodes on the graphics card or not, whatever the setting is (`None` follows the setting),
    /// e.g. for a compression from the command line
    pub fn with_hardware_acceleration(mut self, enabled: Option<bool>) -> Self {
        self.hardware_acceleration = enabled;
        self
    }

    /// Overrides the global CPU thread limit for CPU encoding (`Some(0)` = all threads)
    pub fn with_cpu_thread_limit(mut self, limit: Option<usize>) -> Self {
        self.cpu_thread_limit = limit;
        self
    }

    /// Window the processes belong to (`None` by default, i.e. detached/headless), see `MediaProcessExecutorBuilder`
    pub fn with_owner_window(mut self, label: &str) -> Self {
        self.owner_window = Some(label.to_string());
        self
    }

    pub fn with_owner_window_opt(mut self, label: Option<&str>) -> Self {
        self.owner_window = label.map(str::to_string);
        self
    }

    /// Compresses only a part of the input (its start & length in seconds), seeking to it instead
    /// of decoding up to it, e.g. for the samples of `estimate_video_size`
    pub fn with_input_range(mut self, range: Option<(f64, f64)>) -> Self {
        self.input_range = range;
        self
    }

    /// Compresses a sequence of still images as a video instead of a single video file
    pub fn with_sequence(mut self, sequence: Option<&VideoSequenceConfig>) -> Self {
        self.sequence = sequence.cloned();
        self
    }

    pub fn get_asset_dir(&self) -> String {
        self.assets_dir.display().to_string()
    }

    pub fn get_ffmpeg_command(&self) -> Result<Command, String> {
        self.tool_command("ffmpeg")
            .map_err(|e| format!("Failed to create ffmpeg command: {}", e))
    }

    async fn denoise_audio_to_wav(
        &self,
        source_path: &str,
        input: VoiceInput,
        input_range: Option<(f64, f64)>,
        progress: Arc<VoiceProgress>,
        track: usize,
        folder: &Path,
    ) -> Result<PathBuf, String> {
        progress.check()?;
        let pcm_path = folder.join(format!("{track}.f32"));
        let wav_path = folder.join(format!("{track}.wav"));
        let ids = vec![progress.video_id.clone(), progress.batch_id.clone()];
        let mut decode_cmd = self.get_ffmpeg_command()?;
        let mut args: Vec<String> = vec![
            "-hide_banner".into(),
            "-nostats".into(),
            "-loglevel".into(),
            "error".into(),
        ];
        if let Some((start, length)) = input_range {
            args.extend([
                "-ss".into(),
                format!("{start:.3}"),
                "-t".into(),
                format!("{length:.3}"),
            ]);
        }
        args.extend([
            "-i".into(),
            source_path.to_string(),
            "-vn".into(),
            "-sn".into(),
            "-dn".into(),
        ]);
        match input {
            VoiceInput::Filter(expr) => args.extend([
                "-filter_complex".into(), expr, "-map".into(), "[denoise_in]".into(),
            ]),
            VoiceInput::Stream(index) => args.extend(["-map".into(), format!("0:a:{index}")]),
        }
        args.extend([
            "-ac".into(),
            "1".into(),
            "-ar".into(),
            "16000".into(),
            "-f".into(),
            "f32le".into(),
            "-y".into(),
            pcm_path.display().to_string(),
        ]);
        decode_cmd
            .args(["-progress", "pipe:1", "-stats_period", "0.1"])
            .args(&args);
        let decoder = progress.clone();

        let out = self
            .executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(decode_cmd)
            .with_cancel_support(ids, None)
            .with_stdout_callback(Arc::new(move |_, line| {
                if let Some(seconds) = line
                    .trim()
                    .strip_prefix("out_time=")
                    .and_then(parse_ffmpeg_duration_secs)
                {
                    decoder.decode(track, seconds);
                }
            }))
            .build()?
            .spawn_and_wait_with_flag(progress.cancelled.clone())
            .await?;
        if !out.success() {
            return Err(format!("Voice audio decode failed (exit {})", out.code()));
        }

        let output = wav_path.clone();
        crate::core::host::spawn_blocking(move || {
            let result = progress.infer(track, &pcm_path, &output);
            let _ = std::fs::remove_file(pcm_path);
            result
        })
        .await
        .map_err(|e| format!("Voice denoise worker failed: {e}"))??;
        Ok(wav_path)
    }

    pub(crate) async fn prepare_watermark_image(
        &self,
        watermark: &VideoWatermarkConfig,
        media_id: &str,
        reject_animated: bool,
    ) -> Result<(String, bool, TempWatermarkGuard), String> {
        let path = Path::new(&watermark.image_path);
        if !path.exists() {
            return Err(format!(
                "The watermark image does not exist: {}",
                watermark.image_path
            ));
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if reject_animated && (ext == "gif" || ImageInfo::is_animated_webp(&watermark.image_path))
        {
            return Err(String::from(
                "Animated watermark images are not supported for images.",
            ));
        }
        if super::image_codecs::is_modern(&ext) {
            let decoded = super::image_codecs::decoded_png_opt(
                self.app.as_ref(),
                &watermark.image_path,
                self.owner_window.as_deref(),
                &[media_id.to_string()],
            )
            .await?;
            return Ok((
                decoded.to_string_lossy().into_owned(),
                false,
                TempWatermarkGuard(None),
            ));
        }
        if ext == "svg" {
            let temp_path = self
                .assets_dir
                .join(format!("wm_{}_{}.png", media_id, nanoid!()));
            let temp_str = temp_path
                .to_str()
                .ok_or_else(|| String::from("Invalid watermark temp path"))?;
            self.image_compressor()?
                .rasterize_svg_watermark_png(&watermark.image_path, temp_str)?;
            return Ok((
                temp_str.to_string(),
                false,
                TempWatermarkGuard(Some(temp_path)),
            ));
        }
        if ext == "avif" {
            let temp_path = self
                .assets_dir
                .join(format!("wm_{}_{}.png", media_id, nanoid!()));
            let temp_str = temp_path
                .to_str()
                .ok_or_else(|| String::from("Invalid watermark temp path"))?;
            self.image_compressor()?
                .with_owner_window_opt(self.owner_window.as_deref())
                .decode_avif_to_png(&watermark.image_path, temp_str)
                .await?;
            return Ok((
                temp_str.to_string(),
                false,
                TempWatermarkGuard(Some(temp_path)),
            ));
        }
        Ok((
            watermark.image_path.clone(),
            ext == "gif",
            TempWatermarkGuard(None),
        ))
    }

    /// Compresses a video from a path
    /// The bitrate of a video's picture, in bits per second (or the whole file's, when its
    /// picture's is not known), `None` when neither is
    async fn source_video_bitrate(&self, video_path: &str) -> Option<u64> {
        let mut ffprobe = self.probe()
            .ok()?
            .with_owner_window_opt(self.owner_window.as_deref());
        let stream_bitrate = ffprobe
            .get_video_streams(video_path)
            .await
            .ok()
            .and_then(|streams| streams.into_iter().next())
            .and_then(|stream| stream.bit_rate)
            .and_then(|bitrate| bitrate.trim().parse::<u64>().ok())
            .filter(|bitrate| *bitrate > 0);
        if stream_bitrate.is_some() {
            return stream_bitrate;
        }
        ffprobe
            .get_container_info(video_path)
            .await
            .ok()
            .and_then(|info| info.bit_rate)
            .filter(|bitrate| *bitrate > 0)
    }

    pub async fn compress_video(
        &mut self,
        video_path: &str,
        convert_to_extension: &str,
        preset_name: Option<&str>,
        video_id: &str,
        batch_id: Option<&str>,
        audio_config: &AudioConfig,
        quality: u16,
        dimensions: Option<(f64, f64)>,
        fps: Option<&str>,
        video_codec: Option<&str>,
        transform_history: Option<&MediaTransformHistory>,
        watermark: Option<&VideoWatermarkConfig>,
        strip_metadata: Option<bool>,
        metadata_config: Option<&MediaMetadataConfig>,
        custom_thumbnail_path: Option<&str>,
        trim_segments: Option<&Vec<VideoTrimSegment>>,
        subtitles_config: Option<&SubtitlesConfig>,
        speed: Option<f32>,
        clips: Option<&VideoClipsConfig>,
        target_size: Option<&TargetSize>,
        dynamic_range: Option<&ImageDynamicRangeConfig>,
    ) -> Result<VideoCompressionResult, String> {
        let sequence = self.sequence.as_ref();
        // An image sequence replaces the video input: its frame rate (the timing of the still
        // images) & its length (from its frame count) come from the sequence
        let sequence_timing = match sequence {
            Some(sequence) => {
                let fps = sequence
                    .fps
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|fps| fps.is_finite() && *fps > 0.0)
                    .ok_or_else(|| String::from("Invalid frame rate."))?;
                let frame_count = if sequence.input_mode == "concat" {
                    sequence
                        .frames
                        .as_ref()
                        .filter(|frames| !frames.is_empty())
                        .ok_or_else(|| String::from("The image sequence has no frames."))?
                        .len()
                } else {
                    if sequence.pattern.as_deref().unwrap_or_default().is_empty() {
                        return Err(String::from("The image sequence has no frame pattern."));
                    }
                    sequence.frame_count
                };
                Some((fps, frame_count))
            }
            None => None,
        };
        let sequence_duration: Option<f64> = sequence_timing
            .filter(|(_, frame_count)| *frame_count > 0)
            .map(|(fps, frame_count)| frame_count as f64 / fps);
        // A part of a sequence is not sampled (see `estimate_video_size`)
        if sequence.is_some() && self.input_range.is_some() {
            return Err(String::from("Image sequences cannot be sampled."));
        }
        let is_audio_target = AUDIO_EXTENSIONS.contains(&convert_to_extension);
        let requested_audio_codec = audio_config.audio_codec.as_deref();
        if !EXTENSIONS.contains(&convert_to_extension) && !is_audio_target {
            return Err(String::from("Invalid convert to extension."));
        }
        let batch_id = match batch_id {
            Some(id) => String::from(id),
            None => nanoid!(),
        };

        // Keep cancellation latched through probes, track changes, and encoder retries.
        let cancelled = super::compression_job::token().unwrap_or_default();
        let _voice_cancel = (audio_config.denoise_voice == Some(true)).then(|| {
            let flag = cancelled.clone();
            crate::core::host::watch_cancel(
                self.app.as_ref(),
                &[video_id.to_owned(), batch_id.clone()],
                move || flag.store(true, Ordering::Release),
            )
        });

        // Clips are made from the finished video, after every other setting (see the end)
        let clip_length_seconds = clips
            .map(|clips| clips.duration_seconds)
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .filter(|_| !is_audio_target && convert_to_extension != "gif");

        // Fail before encoding a video that cannot be split (the frontend checks this too)
        if let Some(clip_length) = clip_length_seconds.filter(|_| self.input_range.is_none()) {
            if clip_length < MIN_CLIP_LENGTH_SECONDS {
                return Err(String::from(
                    "Each clip must be at least 1 second long.",
                ));
            }
            let base_duration = if let Some(segments) =
                trim_segments.filter(|segments| !segments.is_empty())
            {
                Some(
                    segments
                        .iter()
                        .map(|segment| (segment.end - segment.start).max(0.0))
                        .sum(),
                )
            } else if let Some(duration) = sequence_duration {
                Some(duration)
            } else {
                let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
                ffprobe
                    .get_video_basic_info(video_path)
                    .await
                    .ok()
                    .and_then(|info| info.duration)
            };
            if let Some(output_duration) = base_duration
                .map(|duration| duration / speed.map(|s| s.clamp(0.25, 4.0) as f64).unwrap_or(1.0))
            {
                if clip_length >= output_duration {
                    return Err(String::from(
                        "The clip length must be shorter than the video.",
                    ));
                }
            }
        }
        let container = output_container(convert_to_extension);

        let audio_streams = if sequence.is_some() {
            // A sequence has no audio
            Vec::new()
        } else if let Some(streams) = self
            .pre_probed
            .as_ref()
            .and_then(|p| p.audio_streams.clone())
        {
            streams
        } else {
            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
            ffprobe.get_audio_streams(video_path).await?
        };
        let has_audio_stream = !audio_streams.is_empty();

        // Audio files the user attached to the video, each starting at its beginning
        let external_audio_paths: Vec<String> = audio_config
            .external_audio_paths
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|path| !path.trim().is_empty())
            .collect();
        for path in &external_audio_paths {
            if !Path::new(path).exists() {
                return Err(format!("The added audio file does not exist: {path}"));
            }
        }
        let has_external_audio = !external_audio_paths.is_empty();
        let has_audio_source = has_audio_stream || has_external_audio;

        if is_audio_target && !has_audio_source {
            return Err(String::from("The video has no audio to extract."));
        }
        // Muted, an audio output (e.g. an audio file at 0%) keeps its audio & silences it: silence of
        // the same length, as there is nothing else to write. Muted videos drop their audio instead.
        let is_silent_audio = is_audio_target && audio_config.volume == 0;
        let keeps_audio = audio_config.volume > 0 || is_silent_audio;
        let is_gif_target = convert_to_extension == "gif";
        let clamped_speed = speed.map(|s| s.clamp(0.25, 4.0));
        let should_denoise = audio_config.denoise_voice == Some(true)
            && keeps_audio
            && !is_gif_target
            && !is_silent_audio
            && has_audio_source;

        // Audio formats hold a single audio stream, so only the first selected track is extracted
        let selected_audio_tracks: Option<Vec<usize>> = if is_audio_target {
            Some(vec![audio_config
                .selected_audio_tracks
                .as_ref()
                .and_then(|tracks| tracks.first().copied())
                .unwrap_or(0)])
        } else {
            audio_config.selected_audio_tracks.clone()
        };

        // An attached audio file plays from the start: when it is longer than the output video,
        // the output is capped at the video's length (a shorter file simply ends, leaving the
        // video's remaining length silent)
        let source_duration = if (has_external_audio || should_denoise) && !is_gif_target {
            let base_duration = if let Some((_, length)) = self.input_range {
                Some(length)
            } else if let Some(segments) = trim_segments.filter(|segments| !segments.is_empty())
            {
                Some(
                    segments
                        .iter()
                        .map(|segment| (segment.end - segment.start).max(0.0))
                        .sum(),
                )
            } else if let Some(duration) = sequence_duration {
                Some(duration)
            } else {
                let mut ffprobe =
                    self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
                ffprobe
                    .get_video_basic_info(video_path)
                    .await
                    .ok()
                    .and_then(|info| info.duration)
            };
            base_duration.filter(|duration| duration.is_finite() && *duration > 0.0)
        } else {
            None
        };
        // Decode the attached track in source time. The final graph applies atempo once.
        let external_audio_duration = source_duration.filter(|_| has_external_audio);
        let external_audio_limit = external_audio_duration
            .map(|duration| format!("{:.3}", duration / clamped_speed.unwrap_or(1.0) as f64));

        let (existing_subtitle_count, existing_subtitle_streams): (usize, Vec<SubtitleStream>) = {
            if let Some(subs_config) = subtitles_config.filter(|_| sequence.is_none()) {
                let preserve = subs_config.preserve_existing_subtitles.unwrap_or(false);
                if preserve {
                    let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
                    let streams = ffprobe.get_subtitle_streams(video_path).await?;
                    let count = streams.len();
                    (count, streams)
                } else {
                    (0, Vec::new())
                }
            } else {
                (0, Vec::new())
            }
        };
        let has_existing_subtitles = existing_subtitle_count > 0;

        // Keep processed inputs alive through all encoding passes and retries.
        let denoise_dir;
        let mut denoised_internal_paths: Vec<String> = Vec::new();
        let mut denoised_external_paths: Vec<String> = Vec::new();
        let mut voice_progress = None;
        if should_denoise {
            let internal_count = if has_audio_stream {
                selected_audio_tracks
                    .as_ref()
                    .map_or(audio_streams.len(), Vec::len)
            } else {
                0
            };
            let external_count = if is_audio_target {
                usize::from(!has_audio_stream && has_external_audio)
            } else {
                external_audio_paths.len()
            };
            let progress = Arc::new(VoiceProgress::new(
                self.app.clone(),
                video_id,
                &batch_id,
                cancelled.clone(),
                source_duration
                    .filter(|_| self.input_range.is_none())
                    .unwrap_or_default(),
                clamped_speed.unwrap_or(1.0) as f64,
                internal_count + external_count,
                is_audio_target,
            ));
            if self.input_range.is_none() && source_duration.is_some() {
                voice_progress = Some(progress.clone());
            }
            denoise_dir = tempfile::Builder::new()
                .prefix("denoise-")
                .tempdir_in(&self.assets_dir)
                .map_err(|e| e.to_string())?;
            let mono_pan = mono_pan_for_denoise(audio_config);
            if has_audio_stream {
                let tracks_to_denoise: Vec<usize> = selected_audio_tracks
                    .clone()
                    .unwrap_or_else(|| (0..audio_streams.len()).collect());
                for (pos, track_index) in tracks_to_denoise.iter().enumerate() {
                    let filter_expr =
                        build_internal_denoise_filter(*track_index, trim_segments, mono_pan);
                    let wav_path = self
                        .denoise_audio_to_wav(
                            video_path,
                            filter_expr.map_or(VoiceInput::Stream(*track_index), VoiceInput::Filter),
                            self.input_range,
                            progress.clone(),
                            pos,
                            denoise_dir.path(),
                        )
                        .await?;
                    denoised_internal_paths.push(wav_path.display().to_string());
                }
            }
            if external_count > 0 {
                let ext_limit = external_audio_duration.map(|length| (0.0, length));
                for (pos, ext_path) in external_audio_paths.iter().take(external_count).enumerate()
                {
                    let filter_expr = mono_pan.map(|pan| format!("[0:a:0]{pan}[denoise_in]"));
                    let wav_path = self
                        .denoise_audio_to_wav(
                            ext_path,
                            filter_expr.map_or(VoiceInput::Stream(0), VoiceInput::Filter),
                            ext_limit,
                            progress.clone(),
                            internal_count + pos,
                            denoise_dir.path(),
                        )
                        .await?;
                    denoised_external_paths.push(wav_path.display().to_string());
                }
            }
        }

        let file_name = if is_gif_target {
            format!("{}.mp4", video_id)
        } else {
            format!("{}.{}", video_id, convert_to_extension)
        };

        let output_file: PathBuf = [self.assets_dir.clone(), PathBuf::from(&file_name)]
            .iter()
            .collect();

        let input_range_args: Vec<String> = self
            .input_range
            .map(|(start, length)| {
                vec![
                    "-ss".to_string(),
                    format!("{:.3}", start),
                    "-t".to_string(),
                    format!("{:.3}", length),
                ]
            })
            .unwrap_or_default();

        // A concat list of the sequence's frames is written next to the outputs, removed when done
        let concat_list_file: Option<PathBuf> = match (sequence, sequence_timing) {
            (Some(sequence), Some(_)) if sequence.input_mode == "concat" => {
                let frames = sequence.frames.clone().unwrap_or_default();
                let list_path = self.assets_dir.join(format!("{}-concat.txt", video_id));
                std::fs::write(&list_path, build_concat_list(&frames, &sequence.fps))
                    .map_err(|e| format!("Failed to write concat list: {e}"))?;
                Some(list_path)
            }
            _ => None,
        };
        struct RemoveFileOnDrop(PathBuf);
        impl Drop for RemoveFileOnDrop {
            fn drop(&mut self) {
                std::fs::remove_file(&self.0).ok();
            }
        }
        let _concat_list_guard = concat_list_file
            .as_ref()
            .map(|path| RemoveFileOnDrop(path.clone()));
        let concat_list_path: Option<String> = concat_list_file
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());
        let sequence_input_args_owned: Vec<String> = sequence
            .map(|sequence| sequence_input_args(sequence, concat_list_path.as_deref()))
            .unwrap_or_default();

        let mut cmd_args: Vec<&str> = Vec::new();

        if sequence.is_some() {
            cmd_args.extend(sequence_input_args_owned.iter().map(|arg| arg.as_str()));
        } else {
            cmd_args.extend(input_range_args.iter().map(|arg| arg.as_str()));
            cmd_args.push("-i");
            cmd_args.push(video_path);
        }

        // Track input indices for mapping
        let mut input_index: usize = 1; // 0 is video, 1+ are thumbnails/subtitles

        if !is_gif_target && !is_audio_target && container != "webm" && container != "ts" {
            if let Some(thumb_path) = custom_thumbnail_path {
                if thumb_path.len() > 0 {
                    cmd_args.extend_from_slice(&["-i", thumb_path]);
                    input_index += 1;
                }
            }
        }

        let subtitle_input_indices: Vec<(usize, String, Option<String>)> = if !is_gif_target
            && !is_audio_target
        {
            if let Some(subs_config) = subtitles_config {
                if subs_config.should_enable_subtitles.unwrap_or(false) {
                    let mut indices = Vec::new();
                    for sub in &subs_config.subtitles {
                        if let Some(ref sub_path) = sub.subtitle_path {
                            if sub_path.len() > 0 {
                                cmd_args.extend_from_slice(&["-i", sub_path]);
                                let lang = if sub.language == "und" {
                                    String::new()
                                } else {
                                    sub.language.clone()
                                };
                                let title = sub.title.as_ref().map(|t| t.trim().to_string());
                                indices.push((input_index, lang, title));
                                input_index += 1;
                            }
                        }
                    }
                    indices
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        let denoised_internal_input_indices: Vec<usize> = {
            let mut indices = Vec::with_capacity(denoised_internal_paths.len());
            for path in &denoised_internal_paths {
                cmd_args.extend_from_slice(&["-i", path.as_str()]);
                indices.push(input_index);
                input_index += 1;
            }
            indices
        };

        // Attached audio files come after the video, thumbnail, subtitle & denoised-internal inputs
        let effective_external_audio_paths: &[String] = if should_denoise {
            &denoised_external_paths
        } else {
            &external_audio_paths
        };
        let external_audio_input_indices: Vec<usize> = if is_gif_target {
            Vec::new()
        } else {
            let mut indices = Vec::new();
            for path in effective_external_audio_paths {
                cmd_args.extend_from_slice(&["-i", path.as_str()]);
                indices.push(input_index);
                input_index += 1;
            }
            indices
        };

        let prepared_watermark = if !is_audio_target {
            if let Some(wm) = watermark.filter(|w| !w.image_path.trim().is_empty()) {
                Some((self.prepare_watermark_image(wm, video_id, false).await?, wm))
            } else {
                None
            }
        } else {
            None
        };
        let watermark_input: Option<(usize, bool, &VideoWatermarkConfig)> =
            if let Some(((ref wm_path, wm_is_gif, _), wm)) = prepared_watermark {
                if wm_is_gif {
                    cmd_args.extend_from_slice(&["-ignore_loop", "0"]);
                }
                cmd_args.extend_from_slice(&["-i", wm_path.as_str()]);
                let wm_idx = input_index;
                input_index += 1;
                let _ = input_index;
                Some((wm_idx, wm_is_gif, wm))
            } else {
                None
            };

        cmd_args.extend_from_slice(&[
            "-hide_banner",
            "-progress",
            "-",
            "-nostats",
            "-loglevel",
            "error",
        ]);

        // The GIF is converted from an intermediate video encoded as fast as possible
        if is_gif_target {
            cmd_args.extend_from_slice(&["-preset", "ultrafast"]);
        }

        let file_metadata = get_file_metadata(video_path).map_err(|err| err.to_string())?;
        let original_extension = &file_metadata.extension;

        // The source's dynamic range decides the codec (HDR needs HEVC instead of H.264), the
        // pixel format & the conversion (see `video_dynamic_range`)
        let source_color = if is_audio_target || sequence.is_some() {
            // An image sequence has no video colour information to convert
            None
        } else if let Some(cached) = self.pre_probed.as_ref().and_then(|p| p.source_color.clone())
        {
            cached
        } else {
            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
            ffprobe
                .get_video_color(video_path)
                .await
                .unwrap_or_else(|error| {
                    log::warn!("[ffmpeg] could not read the video's colour: {}", error);
                    None
                })
                .map(|color| {
                    let info = video_dynamic_range::classify(&color);
                    (color, info)
                })
        };
        let wants_hdr_output = source_color
            .as_ref()
            .is_some_and(|(_, info)| video_dynamic_range::wants_hdr_output(info, dynamic_range));

        // Codec
        let output_codec: String = {
            fn default_codec(convert_to_extension: &str) -> String {
                match convert_to_extension {
                    "webm" => "libvpx-vp9".to_string(),
                    _ => "libx264".to_string(),
                }
            }

            /// Check if a codec is compatible with the target container format
            fn is_codec_compatible(codec: &str, container: &str) -> bool {
                match container {
                    "webm" => {
                        codec.contains("vp8") || codec.contains("vp9") || codec.contains("av1")
                    }
                    "mkv" => true,
                    "ts" => {
                        codec.contains("264") || codec.contains("265") || codec.contains("mpeg2")
                    }
                    _ => codec.contains("264") || codec.contains("265") || codec.contains("av1"),
                }
            }

            if is_gif_target {
                default_codec(container)
            } else if let Some(codec) = video_codec {
                codec.to_string()
            } else {
                if preset_name.is_none() {
                    if sequence.is_some() {
                        default_codec(container)
                    } else {
                        let source_streams = {
                            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
                            ffprobe.get_video_streams(video_path).await?
                        };

                        match source_streams.first() {
                            Some(stream) => {
                                let source_codec = if stream.codec == "av1" {
                                    "libsvtav1".to_string() // libsvtav1 is faster than original av1
                                } else {
                                    stream.codec.clone()
                                };
                                if original_extension == convert_to_extension
                                    || is_codec_compatible(&source_codec, container)
                                {
                                    source_codec
                                } else {
                                    default_codec(container)
                                }
                            }
                            None => default_codec(container),
                        }
                    }
                } else {
                    default_codec(container)
                }
            }
        };
        // An HDR output (HDR kept, or HDR Boost) is HEVC instead of the usual H.264, which cannot
        // hold HDR for most players; a codec chosen in the settings is kept
        let output_codec = if output_codec == "libx264"
            && video_codec.is_none()
            && preset_name.is_some()
            && !is_gif_target
            && wants_hdr_output
            && matches!(container, "mp4" | "mov" | "mkv" | "ts")
        {
            "libx265".to_string()
        } else {
            output_codec
        };
        // AV1 (chosen, or kept from an AV1 source): SVT-AV1 when this ffmpeg build has it, as it is
        // many times faster than libaom-av1 for a similar quality
        let output_codec = if output_codec.contains("av1") {
            if has_encoder(self.app.as_ref(), "libsvtav1").await {
                "libsvtav1".to_string()
            } else {
                "libaom-av1".to_string()
            }
        } else {
            output_codec
        };
        if is_audio_target {
            cmd_args.push("-vn");
        } else {
            cmd_args.extend_from_slice(&["-c:v:0", output_codec.as_str()]);

            // AV1 encoders are very slow at their defaults (minutes for seconds of video); these are
            // tens of times faster for about the same size & quality
            match output_codec.as_str() {
                "libsvtav1" => cmd_args.extend_from_slice(&["-preset", "6"]),
                "libaom-av1" => cmd_args.extend_from_slice(&["-cpu-used", "6", "-row-mt", "1"]),
                _ => {}
            }

            // ffmpeg tags HEVC as `hev1`, which macOS (Finder thumbnails, Quick Look, QuickTime)
            // does not play; `hvc1` plays everywhere. Only MP4/MOV (incl. M4V) use the tag.
            let is_hevc = output_codec.contains("265") || output_codec.contains("hevc");
            if is_hevc && matches!(container, "mp4" | "mov") {
                cmd_args.extend_from_slice(&["-tag:v:0", "hvc1"]);
            }
        }

        let dynamic_range_operation = source_color
            .as_ref()
            .map(|(_, info)| {
                video_dynamic_range::operation(
                    info,
                    dynamic_range,
                    !is_gif_target && video_dynamic_range::carries_hdr(&output_codec, container),
                    preset_name.is_some() || is_gif_target,
                )
            })
            .unwrap_or(DynamicRangeOperation::None);
        if dynamic_range_operation != DynamicRangeOperation::None {
            let level = if self.input_range.is_some() {
                log::Level::Debug
            } else {
                log::Level::Info
            };
            log::log!(level, "[ffmpeg] dynamic range: {:?}", dynamic_range_operation);
        }
        let color_args: Vec<String> = source_color
            .as_ref()
            .map(|(color, _)| video_dynamic_range::color_args(dynamic_range_operation, color))
            .unwrap_or_default();
        cmd_args.extend(color_args.iter().map(|arg| arg.as_str()));

        let audio_codec = audio_output_codec(convert_to_extension, requested_audio_codec);
        // An attached audio file stands in for the video's own when it has none
        let external_audio_stream: Option<crate::core::domain::AudioStream> =
            if let Some(path) = external_audio_paths.first() {
                let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
                ffprobe
                    .get_audio_streams(path)
                    .await
                    .ok()
                    .and_then(|streams| streams.into_iter().next())
            } else {
                None
            };
        let source_audio = selected_audio_tracks
            .as_ref()
            .and_then(|tracks| tracks.first())
            .and_then(|index| audio_streams.get(*index))
            .or(external_audio_stream.as_ref());
        let source_sample_rate = if should_denoise {
            16000
        } else {
            source_audio
                .and_then(|stream| stream.sample_rate.parse::<u32>().ok())
                .unwrap_or(48000)
        };
        let audio_channels = if should_denoise {
            if audio_config
                .audio_channel_config
                .as_ref()
                .and_then(|config| config.channel_layout.as_deref())
                == Some("stereo")
            {
                2
            } else {
                1
            }
        } else if audio_config
            .audio_channel_config
            .as_ref()
            .and_then(|config| config.channel_layout.as_deref())
            == Some("mono")
        {
            1
        } else {
            source_audio
                .and_then(|stream| stream.channels.parse::<u32>().ok())
                .unwrap_or(2)
                .max(1)
        };
        let (minimum_audio_bitrate, maximum_audio_bitrate) =
            audio_encoder_bitrate_limits(&audio_codec, source_sample_rate, audio_channels);
        let planned_audio_bitrate = target_size
            .filter(|_| is_audio_target)
            .and_then(|target| target.audio_bitrate)
            .map(|bitrate| bitrate.clamp(minimum_audio_bitrate, maximum_audio_bitrate));

        // Audio size targets preserve the selected container.
        if let Some(target) = target_size.filter(|_| is_audio_target) {
            let codec = audio_output_codec(convert_to_extension, requested_audio_codec);
            if matches!(requested_audio_codec, Some(requested) if requested != "-" && requested != codec)
            {
                return Err(
                    "The selected audio codec is incompatible with the output format.".into(),
                );
            }
            if !matches!(
                codec.as_str(),
                "libmp3lame" | "aac" | "libvorbis" | "libopus"
            ) {
                return Err("Target size requires a lossy audio codec; the selected format was not changed.".into());
            }
            if target.size_in_bytes == 0
                || !matches!(target.audio_bitrate, Some(bitrate) if bitrate > 0)
            {
                return Err("Invalid audio target size or bitrate.".into());
            }
        }
        let target_size = target_size.filter(|_| preset_name.is_some() && !is_gif_target);
        // Encoded at its bitrate from the start, unless the quality is tried first (it is encoded at
        // a bitrate only when that came out larger, see `TargetSize::quality_first`)
        let bitrate_target = target_size.filter(|target| !is_audio_target && !target.quality_first);
        let target_bitrate_args: Vec<String> = bitrate_target
            .map(|target| bitrate_args(target.video_bitrate))
            .unwrap_or_default();

        // Compression settings (`preset_name` is unset for lossless): constant quality via CRF (or
        // a bitrate, for a target size), and only the options the encoder & container support
        if preset_name.is_some() && !is_gif_target && !is_audio_target {
            // HDR is kept in 10 bits; 8 bits would band, & look wrong where it is still tagged HDR
            let pixel_format = if dynamic_range_operation.is_hdr_output() {
                "yuv420p10le"
            } else {
                "yuv420p"
            };
            cmd_args.extend_from_slice(&["-pix_fmt:v:0", pixel_format]);
            if bitrate_target.is_some() {
                cmd_args.extend(target_bitrate_args.iter().map(|arg| arg.as_str()));
            } else {
                cmd_args.extend_from_slice(&["-b:v:0", "0"]);
            }
            if matches!(output_codec.as_str(), "libx264" | "libx265") {
                cmd_args.extend_from_slice(&["-preset", "slow"]);
            }
            // Sample runs are measured once and deleted immediately, so they skip moov relocation.
            if self.input_range.is_none() && matches!(container, "mp4" | "mov") {
                cmd_args.extend_from_slice(&["-movflags", "+faststart"]);
            }
        }

        // Quality
        let compression_quality =
            quality_to_crf(quality, watermark_input.is_some()).to_string();
        if is_audio_target {
            // No video is encoded
        } else if bitrate_target.is_some() {
            // The bitrate sets the quality
        } else if preset_name.is_some() && !is_gif_target {
            cmd_args.extend_from_slice(&["-crf", compression_quality.as_str()]);
        } else {
            cmd_args.extend_from_slice(&["-crf", "18"]);
        }

        // Build the post-processing chain for video (transforms + scale + pad)
        let dynamic_range_filter = source_color
            .as_ref()
            .and_then(|(color, _)| video_dynamic_range::filter(dynamic_range_operation, color));
        let video_post_process =
            build_ffmpeg_filters(transform_history, dimensions, dynamic_range_filter.as_deref());

        let mut filter_complex_parts: Vec<String> = Vec::new();
        let mut map_video = false;
        let mut map_audio = false;

        let volume_filter_str = if is_silent_audio {
            "volume=0".to_string()
        } else if audio_config.volume > 0 && audio_config.volume != 100 {
            let volume_value = audio_config.volume as f32 / 100.0;
            format!("volume={}", volume_value)
        } else {
            "".to_string()
        };

        let channel_filter_str =
            if let Some(channel_config) = audio_config.audio_channel_config.as_ref() {
                if let Some(ref layout) = channel_config.channel_layout {
                    if should_denoise {
                        match layout.as_str() {
                            "stereo" => "pan=stereo|c0=c0|c1=c0".to_string(),
                            _ => "".to_string(),
                        }
                    } else {
                        match layout.as_str() {
                            "mono" => {
                                if let Some(ref mono_source) = channel_config.mono_source {
                                    match (mono_source.left, mono_source.right) {
                                        (true, true) => "aformat=channel_layouts=mono".to_string(),
                                        (true, false) => "pan=mono|c0=c0".to_string(),
                                        (false, true) => "pan=mono|c0=c1".to_string(),
                                        (false, false) => "aformat=channel_layouts=mono".to_string(),
                                    }
                                } else {
                                    "aformat=channel_layouts=mono".to_string()
                                }
                            }
                            "stereo" => {
                                if channel_config.stereo_swap_channels == Some(true) {
                                    "pan=stereo|c0=c1|c1=c0".to_string()
                                } else {
                                    "".to_string()
                                }
                            }
                            _ => "".to_string(),
                        }
                    }
                } else {
                    "".to_string()
                }
            } else {
                "".to_string()
            };

        let combined_audio_filter =
            if !channel_filter_str.is_empty() && !volume_filter_str.is_empty() {
                format!("{},{}", channel_filter_str, volume_filter_str)
            } else if !channel_filter_str.is_empty() {
                channel_filter_str
            } else if !volume_filter_str.is_empty() {
                volume_filter_str
            } else {
                "".to_string()
            };

        let video_speed_filter = if let Some(speed_value) = clamped_speed {
            if speed_value != 1.0 {
                let pts_multiplier = 1.0 / speed_value;
                Some(format!("setpts={}*PTS", pts_multiplier))
            } else {
                None
            }
        } else {
            None
        };

        fn build_audio_speed_filter(speed: f32) -> String {
            if speed == 1.0 {
                return String::new();
            }
            if speed >= 0.5 && speed <= 2.0 {
                return format!("atempo={}", speed);
            }
            if speed < 0.5 {
                // For speeds < 0.5, chain multiple atempo=0.5 filters
                let mut filters = Vec::new();
                let mut remaining = speed;
                while remaining < 0.5 {
                    filters.push("atempo=0.5".to_string());
                    remaining /= 0.5;
                }
                if remaining > 0.0 && remaining != 1.0 {
                    filters.push(format!("atempo={}", remaining));
                }
                filters.join(",")
            } else {
                // For speeds > 2.0, chain multiple atempo=2.0 filters
                let mut filters = Vec::new();
                let mut remaining = speed;
                while remaining > 2.0 {
                    filters.push("atempo=2.0".to_string());
                    remaining /= 2.0;
                }
                if remaining > 0.0 && remaining != 1.0 {
                    filters.push(format!("atempo={}", remaining));
                }
                filters.join(",")
            }
        }

        let audio_speed_filter = if let Some(speed_value) = clamped_speed {
            build_audio_speed_filter(speed_value)
        } else {
            String::new()
        };

        let combined_audio_and_speed_filter = if !combined_audio_filter.is_empty()
            && !audio_speed_filter.is_empty()
        {
            format!("{},{}", combined_audio_filter, audio_speed_filter)
        } else if !combined_audio_filter.is_empty() {
            combined_audio_filter.clone()
        } else {
            audio_speed_filter.clone()
        };

        // `V` selects the actual video, not an attached picture (cover art) that some MP4s
        // carry as a 0×0 first video stream; `v` fed that still image to the filter instead.
        let video_chain_out_label = if watermark_input.is_some() {
            "prewm"
        } else {
            "outv"
        };
        if let Some(segments) = trim_segments.filter(|_| !is_audio_target) {
            if !segments.is_empty() {
                map_video = true;
                if segments.len() == 1 {
                    let seg = &segments[0];
                    // Single trim: trim -> speed -> post_process -> [outv|prewm]
                    let speed_part = video_speed_filter
                        .as_ref()
                        .map(|f| format!("{},", f))
                        .unwrap_or_default();
                    filter_complex_parts.push(format!(
                        "[0:V:0]trim={}:{},setpts=PTS-STARTPTS,{}{}[{}]",
                        seg.start, seg.end, speed_part, video_post_process, video_chain_out_label
                    ));
                } else {
                    // Multi trim: trim segments -> concat -> speed -> post process -> [outv|prewm]
                    let mut video_parts = Vec::new();
                    let mut video_labels = Vec::new();
                    for (i, seg) in segments.iter().enumerate() {
                        let label = format!("v{}", i);
                        video_labels.push(format!("[{}]", label));
                        video_parts.push(format!(
                            "[0:V:0]trim={}:{},setpts=PTS-STARTPTS[{}]",
                            seg.start, seg.end, label
                        ));
                    }
                    filter_complex_parts.push(video_parts.join("; "));

                    let speed_part = video_speed_filter
                        .as_ref()
                        .map(|f| format!("{},", f))
                        .unwrap_or_default();
                    filter_complex_parts.push(format!(
                        "{} concat=n={}:v=1:a=0,{}{}[{}]",
                        video_labels.join(""),
                        segments.len(),
                        speed_part,
                        video_post_process,
                        video_chain_out_label
                    ));
                }
            }
        }

        // If no trimming, just apply post-processing to input
        if !map_video && !is_audio_target {
            let speed_part = video_speed_filter
                .as_ref()
                .map(|f| format!("{},", f))
                .unwrap_or_default();
            filter_complex_parts.push(format!(
                "[0:V:0]{}{}[{}]",
                speed_part, video_post_process, video_chain_out_label
            ));
            map_video = true;
        }

        if let Some((wm_idx, wm_is_gif, wm)) = watermark_input {
            let time_enable_expr = resolve_watermark_enable_expr(
                wm.time_ranges.as_deref(),
                trim_segments.map(|v| v.as_slice()),
                self.input_range,
                clamped_speed,
            );
            filter_complex_parts.push(build_watermark_filter(
                wm_idx,
                video_chain_out_label,
                "outv",
                wm,
                if dynamic_range_operation.is_hdr_output() {
                    WatermarkOverlayFormat::Yuv420p10
                } else {
                    WatermarkOverlayFormat::Yuv420
                },
                wm_is_gif,
                time_enable_expr.as_deref(),
            ));
        }

        let mut denoised_internal_map_targets: Vec<String> = Vec::new();
        if keeps_audio && has_audio_stream {
            if !denoised_internal_input_indices.is_empty() {
                map_audio = true;
                let total_tracks = denoised_internal_input_indices.len();
                for (track_idx, &wav_input_idx) in denoised_internal_input_indices.iter().enumerate() {
                    if combined_audio_and_speed_filter.is_empty() {
                        denoised_internal_map_targets.push(format!("{wav_input_idx}:a:0"));
                    } else {
                        let out_label = if total_tracks == 1 {
                            "outa".to_string()
                        } else {
                            format!("outa{track_idx}")
                        };
                        filter_complex_parts.push(format!(
                            "[{wav_input_idx}:a:0]{combined_audio_and_speed_filter}[{out_label}]"
                        ));
                        denoised_internal_map_targets.push(format!("[{out_label}]"));
                    }
                }
            } else if let Some(segments) = trim_segments {
                if !segments.is_empty() {
                    map_audio = true;

                    let audio_tracks_to_process: Vec<usize> =
                        if let Some(ref selected_tracks) = selected_audio_tracks {
                            selected_tracks.clone()
                        } else {
                            (0..audio_streams.len()).collect()
                        };

                    for (track_idx, track_index) in audio_tracks_to_process.iter().enumerate() {
                        let out_label = if audio_tracks_to_process.len() == 1 {
                            "outa".to_string()
                        } else {
                            format!("outa{}", track_idx)
                        };

                        // Combine audio filters: volume/channel + speed
                        let audio_filters_with_speed = if !combined_audio_filter.is_empty()
                            && !audio_speed_filter.is_empty()
                        {
                            format!("{},{}", combined_audio_filter, audio_speed_filter)
                        } else if !combined_audio_filter.is_empty() {
                            combined_audio_filter.clone()
                        } else if !audio_speed_filter.is_empty() {
                            audio_speed_filter.clone()
                        } else {
                            String::new()
                        };

                        let audio_filters_with_speed_comma = if !audio_filters_with_speed.is_empty()
                        {
                            format!(",{}", audio_filters_with_speed)
                        } else {
                            "".to_string()
                        };

                        if segments.len() == 1 {
                            let seg = &segments[0];
                            filter_complex_parts.push(format!(
                                "[0:a:{}]atrim={}:{},asetpts=PTS-STARTPTS{}[{}]",
                                track_index,
                                seg.start,
                                seg.end,
                                audio_filters_with_speed_comma,
                                out_label
                            ));
                        } else {
                            let mut audio_parts = Vec::new();
                            let mut audio_labels = Vec::new();
                            for (i, seg) in segments.iter().enumerate() {
                                let label = format!("a{}t{}", track_idx, i);
                                audio_labels.push(format!("[{}]", label));
                                audio_parts.push(format!(
                                    "[0:a:{}]atrim={}:{},asetpts=PTS-STARTPTS[{}]",
                                    track_index, seg.start, seg.end, label
                                ));
                            }
                            filter_complex_parts.push(format!(
                                "{}; {} concat=n={}:v=0:a=1{}[{}]",
                                audio_parts.join("; "),
                                audio_labels.join(""),
                                segments.len(),
                                audio_filters_with_speed_comma,
                                out_label
                            ));
                        }
                    }
                }
            }
        }

        // Attached audio: added after the video's own tracks; an audio-only output holds one
        // track, so it uses the first attached one only when the video has no audio
        let external_audio_inputs_for_output: Vec<usize> = if is_audio_target {
            if has_audio_stream {
                Vec::new()
            } else {
                external_audio_input_indices.iter().take(1).copied().collect()
            }
        } else {
            external_audio_input_indices.clone()
        };
        let mut external_audio_labels: Vec<Option<String>> = Vec::new();
        if keeps_audio && !is_gif_target {
            for (position, input_index) in external_audio_inputs_for_output.iter().enumerate() {
                if combined_audio_and_speed_filter.is_empty() {
                    external_audio_labels.push(None);
                } else {
                    let label = format!("exta{position}");
                    filter_complex_parts.push(format!(
                        "[{input_index}:a:0]asetpts=PTS-STARTPTS,{combined_audio_and_speed_filter}[{label}]"
                    ));
                    external_audio_labels.push(Some(label));
                }
            }
        }

        let fc = match filter_complex_parts.len() {
            0 => "".to_string(),
            _ => filter_complex_parts.join(";").to_string(),
        };

        if !fc.is_empty() {
            cmd_args.extend_from_slice(&["-filter_complex", &fc]);
        }

        // FPS
        if let Some(fps_val) = fps.filter(|_| !is_audio_target) {
            cmd_args.push("-r");
            cmd_args.push(fps_val);
        }

        // Map output video
        if map_video {
            cmd_args.extend_from_slice(&["-map", "[outv]"]);
        }

        let mut audio_args_owned: Vec<String> = Vec::new();

        // Map output audio
        if !denoised_internal_map_targets.is_empty() {
            for target in &denoised_internal_map_targets {
                audio_args_owned.push("-map".to_string());
                audio_args_owned.push(target.clone());
            }
        } else if map_audio {
            let processed_tracks: Vec<usize> =
                if let Some(ref selected_tracks) = selected_audio_tracks {
                    selected_tracks.clone()
                } else {
                    (0..audio_streams.len()).collect()
                };

            for (track_idx, _) in processed_tracks.iter().enumerate() {
                audio_args_owned.push("-map".to_string());

                let out_label = if processed_tracks.len() == 1 {
                    "[outa]".to_string()
                } else {
                    format!("[outa{}]", track_idx)
                };

                audio_args_owned.push(out_label);
            }
        } else if keeps_audio && has_audio_stream {
            if let Some(ref selected_tracks) = selected_audio_tracks {
                for &track_index in selected_tracks {
                    audio_args_owned.push("-map".to_string());
                    audio_args_owned.push(format!("0:a:{}", track_index));
                }
            } else {
                cmd_args.extend_from_slice(&["-map", "0:a?"]);
            }
        }

        if keeps_audio && !is_gif_target {
            for (position, input_index) in external_audio_inputs_for_output.iter().enumerate() {
                audio_args_owned.push("-map".to_string());
                if let Some(label) = external_audio_labels
                    .get(position)
                    .and_then(|label| label.as_ref())
                {
                    audio_args_owned.push(format!("[{label}]"));
                } else {
                    audio_args_owned.push(format!("{input_index}:a:0"));
                }
            }
        }

        // Audio filter
        let audio_filter_args: Vec<String> = {
            if has_audio_stream
                && !map_audio
                && (!combined_audio_filter.is_empty()
                    || !audio_speed_filter.is_empty()
                    || (keeps_audio && audio_config.volume != 100))
            {
                let mut args = vec![];
                let audio_filters_with_speed =
                    if !combined_audio_filter.is_empty() && !audio_speed_filter.is_empty() {
                        format!("{},{}", combined_audio_filter, audio_speed_filter)
                    } else if !combined_audio_filter.is_empty() {
                        combined_audio_filter.clone()
                    } else if !audio_speed_filter.is_empty() {
                        audio_speed_filter.clone()
                    } else {
                        String::new()
                    };

                if let Some(ref selected_tracks) = selected_audio_tracks {
                    // `-filter:a:N` targets the Nth *output* audio stream (in mapping order), not
                    // the input track number
                    for output_index in 0..selected_tracks.len() {
                        args.push(format!("-filter:a:{}", output_index));
                        args.push(audio_filters_with_speed.clone());
                    }
                } else {
                    for track_index in 0..audio_streams.len() {
                        args.push(format!("-filter:a:{}", track_index));
                        args.push(audio_filters_with_speed.clone());
                    }
                }
                args
            } else {
                vec![]
            }
        };
        audio_args_owned.extend(audio_filter_args);

        // Audio-only outputs share compatibility handling in both Quality and Target Size modes.
        if is_audio_target {
            audio_args_owned.extend(audio_output_encoding_args(
                &audio_codec,
                source_sample_rate,
                audio_channels,
                planned_audio_bitrate
                    .or(audio_config.bitrate)
                    .or_else(|| (audio_config.volume != 0).then(|| audio_bitrate_for_quality(quality))),
                target_size.is_some(),
            ));
        } else if keeps_audio && has_audio_source {
            if let Some(bitrate) = audio_config.bitrate {
                audio_args_owned.extend(["-b:a".into(), format!("{}k", bitrate)]);
            }
            if let Some(codec) = &audio_config.audio_codec {
                audio_args_owned.extend(["-c:a".into(), codec.clone()]);
            }
        }

        cmd_args.extend(audio_args_owned.iter().map(|s| s.as_str()));

        if !keeps_audio || is_gif_target {
            cmd_args.push("-an");
        }

        let strip = strip_metadata.unwrap_or(true) || is_gif_target;
        let source = original_extension.to_ascii_lowercase();
        let mut metadata_args = super::metadata::ffmpeg_args(
            &source, convert_to_extension, strip, metadata_config,
        )?;
        // These aliases don't transfer automatically between containers.
        let alias = match source.as_str() {
            "ts" | "mts" | "m2ts" if metadata_config.is_none_or(|m| m.title.is_none()) =>
                Some(("service_name", "title")),
            "avi" if metadata_config.is_none_or(|m| m.album.is_none()) =>
                Some(("product", "album")),
            _ => None,
        };
        if !strip && sequence.is_none() {
            if let Some((from, to)) = alias {
                let tags = self.probe()?.get_container_info(video_path).await?.tags;
                if let Some((_, value)) = tags.into_iter().flatten().find(|(key, _)| key.eq_ignore_ascii_case(from)) {
                    metadata_args.extend(["-metadata".into(), format!("{to}={value}")]);
                }
            }
        }

        // Remove the `Chapters` metadata forcefully if video has been trimmed
        if let Some(segments) = trim_segments {
            if !segments.is_empty() {
                metadata_args.extend_from_slice(&["-map_chapters".to_string(), "-1".to_string()]);
            }
        }

        for arg in metadata_args.iter().map(|s| s.as_str()) {
            cmd_args.push(arg);
        }

        let mut subtitle_args_owned: Vec<String> = Vec::new();
        let mut subtitle_index = 0usize;

        if !is_gif_target && !is_audio_target {
            if has_existing_subtitles {
                let bitmap_codecs = ["hdmv_pgs_subtitle", "dvd_subtitle", "xsub"];

                for (idx, stream) in existing_subtitle_streams.iter().enumerate() {
                    let is_bitmap = bitmap_codecs.contains(&stream.codec.as_str());
                    let output_container = container;

                    if is_bitmap && output_container != "mkv" {
                        log::warn!(
                            "[ffmpeg] Skipping bitmap subtitle stream {} (codec: {}) - not compatible with {} container",
                            idx,
                            stream.codec,
                            output_container
                        );
                        continue;
                    }

                    if output_container == "avi" || output_container == "ts" {
                        log::warn!("[ffmpeg] Skipping subtitle stream {} (codec: {}) - {} container has limited subtitle support", idx, stream.codec, output_container);
                        continue;
                    }

                    subtitle_args_owned.push("-map".to_string());
                    subtitle_args_owned.push(format!("0:s:{}", idx));

                    let subtitle_codec = match output_container {
                        "mkv" if is_bitmap => "copy",
                        "mkv" => "srt",
                        "webm" => "webvtt",
                        _ => "mov_text",
                    };

                    subtitle_args_owned.push(format!("-c:s:{}", subtitle_index));
                    subtitle_args_owned.push(subtitle_codec.to_string());

                    if let Some(ref lang) = stream.language {
                        subtitle_args_owned.push(format!("-metadata:s:s:{}", subtitle_index));
                        subtitle_args_owned.push(format!("language={}", lang));
                    }

                    if let Some(ref title) = stream.title {
                        subtitle_args_owned.push(format!("-metadata:s:s:{}", subtitle_index));
                        subtitle_args_owned.push(format!("title={}", title.trim()));
                    }

                    subtitle_index += 1;
                }
            }

            for (sub_input_idx, language, title) in subtitle_input_indices.iter() {
                if container == "avi" || container == "ts" {
                    log::warn!("[ffmpeg] Skipping external subtitle file - {} container has limited subtitle support", container);
                    continue;
                }

                subtitle_args_owned.push("-map".to_string());
                subtitle_args_owned.push(format!("{}:s", sub_input_idx));

                let subtitle_codec = match container {
                    "mkv" => "copy",
                    "webm" => "webvtt",
                    _ => "mov_text",
                };
                subtitle_args_owned.push(format!("-c:s:{}", subtitle_index));
                subtitle_args_owned.push(subtitle_codec.to_string());

                if !language.is_empty() {
                    subtitle_args_owned.push(format!("-metadata:s:s:{}", subtitle_index));
                    subtitle_args_owned.push(format!("language={}", language));
                }

                if let Some(ref t) = title {
                    subtitle_args_owned.push(format!("-metadata:s:s:{}", subtitle_index));
                    subtitle_args_owned.push(format!("title={}", t));
                }

                subtitle_index += 1;
            }
        }
        cmd_args.extend(subtitle_args_owned.iter().map(|s| s.as_str()));

        if !is_gif_target
            && !is_audio_target
            && custom_thumbnail_path.is_some()
            && container != "webm"
            && container != "ts"
        {
            if let Some(thumb_path) = custom_thumbnail_path {
                if thumb_path.len() > 0 {
                    cmd_args.push("-c:v:1");
                    if thumb_path.to_lowercase().ends_with(".webp") {
                        cmd_args.push("png");
                    } else {
                        cmd_args.push("copy");
                    }
                    cmd_args.extend_from_slice(&["-map", "1"]);
                    cmd_args.extend_from_slice(&["-disposition:v:1", "attached_pic"]);
                }
            }
        }

        let output_path = output_file.display().to_string();
        // Every clip starts on a keyframe, so the clips can be split without re-encoding them
        let force_keyframes =
            clip_length_seconds.map(|seconds| format!("expr:gte(t,n_forced*{seconds:.3})"));
        if let Some(force_keyframes) = force_keyframes.as_deref() {
            cmd_args.extend_from_slice(&["-force_key_frames:v:0", force_keyframes]);
        }
        if let Some(limit) = external_audio_limit.as_deref() {
            cmd_args.extend_from_slice(&["-t", limit]);
        }
        cmd_args.extend_from_slice(&["-y", &output_path]);

        // The parts compressed for an estimate are many & short, so they are not logged as usual
        let log_level = if self.input_range.is_some() {
            log::Level::Debug
        } else {
            log::Level::Info
        };
        // Metadata may contain personal information. Keep its values out of diagnostics.
        if log::log_enabled!(log_level) {
            let mut logged = cmd_args.clone();
            for (index, pair) in cmd_args.windows(2).enumerate() {
                if pair[0].starts_with("-metadata") {
                    logged[index + 1] = "<redacted>";
                }
            }
            log::log!(log_level, "[ffmpeg] final command{:?}", logged);
        }

        // On the graphics card first when it can encode the codec (not GIFs, audio or lossless), then
        // on the CPU if that fails, so a video is never lost to the graphics card (see
        // `hardware_encoder`)
        let mut cpu_args: Vec<String> = cmd_args.iter().map(|arg| arg.to_string()).collect();
        // A CPU encode is limited to the chosen number of threads; hardware encoding has its own
        // settings, & audio encoders do not need the limit
        if !is_audio_target {
            if let Some(limit) = cpu_limit::resolve_thread_limit(self.cpu_thread_limit) {
                cpu_args = with_thread_limit(&cpu_args, limit);
            }
        }
        let hardware_encoder = if preset_name.is_some() && !is_gif_target && !is_audio_target {
            hardware_encoder::encoder_for_opt(self.app.as_ref(), &output_codec, self.hardware_acceleration).await
        } else {
            None
        };
        // On macOS, the graphics card needs far more bytes than the CPU for the same quality, so
        // by quality its bitrate is kept under a part of the source's (faster playback packs more
        // of it in each second): the output never comes out larger than its original
        let quality_cap_kbps = match &hardware_encoder {
            Some(encoder)
                if encoder.api == hardware_encoder::Api::VideoToolbox && sequence.is_none() =>
            {
                let source_bitrate = match self
                    .pre_probed
                    .as_ref()
                    .and_then(|p| p.source_video_bitrate)
                {
                    Some(cached) => cached,
                    None => self.source_video_bitrate(video_path).await,
                };
                source_bitrate.map(|bits_per_second| {
                    let speed = f64::from(clamped_speed.unwrap_or(1.0).max(1.0));
                    (bits_per_second as f64 * HARDWARE_QUALITY_CAP_SHARE * speed / 1000.0)
                        .round()
                        .max(1.0) as u32
                })
            }
            _ => None,
        };
        if let Some(encoder) = &hardware_encoder {
            log::log!(
                log_level,
                "[ffmpeg] on the graphics card ({}): {:?}",
                encoder.name,
                hardware_encoder::to_hardware_args(&cpu_args, encoder, quality_cap_kbps)
            );
        }

        let output_file_clone = output_file.clone();
        let cancel_callback: CancelCallback = Arc::new(move || {
            std::fs::remove_file(&output_file_clone).ok();
            log::info!("Cleaned up partial output file: {:?}", output_file_clone);
        });

        let app_clone = self.app.clone();
        let video_id_for_progress = video_id.to_string();
        let batch_id_for_progress = batch_id.clone();

        // With a target size, an output larger than it, or well under it (the encoder kept below
        // the bitrate, e.g. on still footage), is encoded again at a bitrate worked out from the
        // outputs so far (see `next_target_bitrate`). Every output is kept until the end & the best
        // is used: the largest within the size (the most quality for it), or else the smallest. A
        // retry that fails keeps the earlier outputs.
        let mut target_bitrate = target_size.map(|target| {
            if is_audio_target {
                planned_audio_bitrate.unwrap()
            } else {
                target.video_bitrate
            }
        });
        let mut size_attempt: u32 = 0;
        let mut candidates: Vec<(PathBuf, u64)> = Vec::new();
        let mut samples: Vec<SizeSample> = Vec::new();
        let remove_candidates = |candidates: &[(PathBuf, u64)]| {
            for (path, _) in candidates {
                std::fs::remove_file(path).ok();
            }
        };
        loop {
            super::compression_job::check()?;
            let is_retry = size_attempt > 0;
            // The first encode is at the quality when its estimated size fits
            let is_quality_round = !is_retry && target_size.is_some_and(|t| t.quality_first);
            // "Reach target sizes without acceleration": retries skip the graphics card, as the CPU
            // keeps to a bitrate much more closely (the first encode is still on the graphics card)
            let retry_on_cpu = is_retry && target_size.is_some_and(|target| target.retry_on_cpu);
            let round_cpu_args = match target_bitrate {
                Some(bitrate) if is_retry && is_audio_target => {
                    with_audio_bitrate(&cpu_args, bitrate)
                }
                Some(bitrate) if is_retry => with_bitrate(&cpu_args, bitrate),
                _ => cpu_args.clone(),
            };
            let mut round_attempts: Vec<(Option<&'static str>, Vec<String>)> = Vec::new();
            if let Some(encoder) = hardware_encoder.as_ref().filter(|_| !retry_on_cpu) {
                round_attempts.push((
                    Some(encoder.name),
                    hardware_encoder::to_hardware_args(
                        &round_cpu_args,
                        encoder,
                        quality_cap_kbps,
                    ),
                ));
            }
            round_attempts.push((None, round_cpu_args));
            if is_retry {
                // Only when the retry leaves the graphics card; without hardware acceleration
                // (turned off, or none for the codec) every encode is on the CPU anyway
                let on_cpu = hardware_encoder.is_some() && retry_on_cpu;
                let retry_payload = TargetSizeRetry {
                    video_id: video_id.to_string(),
                    pass: size_attempt + 1,
                    on_cpu,
                };
                if let Some(label) = self.owner_window.as_deref() {
                    crate::core::host::emit_to_window_opt(self.app.as_ref(), label, TARGET_SIZE_RETRY_EVENT, retry_payload);
                } else {
                    crate::core::host::emit_opt(self.app.as_ref(), TARGET_SIZE_RETRY_EVENT, retry_payload);
                }
            }

            let mut round_error: Option<String> = None;
            // Whether the output was encoded on the graphics card (it falls back to the CPU)
            let mut on_graphics_card = false;
            let attempt_count = round_attempts.len();
            let use_cpu_two_pass = target_size.is_some()
                && !is_quality_round
                && !is_audio_target
                && !is_gif_target
                && self.input_range.is_none()
                && supports_cpu_two_pass(&output_codec);
            for (attempt, (hardware_encoder_name, args)) in round_attempts.into_iter().enumerate() {
                let is_last_attempt = attempt + 1 == attempt_count;

                let mut effective_args = args.clone();
                let mut use_assets_cwd = false;
                let mut two_pass_prefix: Option<PathBuf> = None;
                let mut two_pass_duration_secs: Option<f64> = None;

                if hardware_encoder_name.is_none() && use_cpu_two_pass {
                    let prefix_name = format!("ffpass_{}_{}", video_id, size_attempt);
                    let prefix_path = self.assets_dir.join(&prefix_name);
                    if let Some((pass1_args, pass2_args, needs_assets_cwd)) =
                        build_two_pass_args(&args, &output_codec, &prefix_path, &prefix_name)
                    {
                        let base_duration = if let Some(segments) =
                            trim_segments.filter(|segments| !segments.is_empty())
                        {
                            Some(
                                segments
                                    .iter()
                                    .map(|segment| (segment.end - segment.start).max(0.0))
                                    .sum(),
                            )
                        } else if let Some(duration) = sequence_duration {
                            Some(duration)
                        } else if let Ok(mut ffprobe) = self.probe()
                            .map(|p| p.with_owner_window_opt(self.owner_window.as_deref()))
                        {
                            ffprobe
                                .get_video_basic_info(video_path)
                                .await
                                .ok()
                                .and_then(|info| info.duration)
                        } else {
                            None
                        };
                        let pass_duration_secs = base_duration
                            .map(|d| d / clamped_speed.unwrap_or(1.0) as f64)
                            .filter(|d| *d > 0.0);
                        let pass1_callback = build_ffmpeg_progress_callback_with_pass(
                            app_clone.clone(),
                            video_id_for_progress.clone(),
                            batch_id_for_progress.clone(),
                            0.5,
                            0.0,
                            false,
                            voice_progress.clone(),
                        );
                        let mut pass1_cmd = self.get_ffmpeg_command()?;
                        if needs_assets_cwd {
                            pass1_cmd.current_dir(&self.assets_dir);
                        }
                        pass1_cmd.args(pass1_args);
                        let pass1_exec = self.executor_builder()
                            .owner_window_opt(self.owner_window.as_deref())
                            .command(pass1_cmd)
                            .with_cancel_support(
                                vec![video_id.to_string(), batch_id.clone()],
                                Some(cancel_callback.clone()),
                            )
                            .with_stdout_callback(pass1_callback)
                            .build()?;
                        match pass1_exec.spawn_and_wait_with_flag(cancelled.clone()).await {
                            Ok(res) if res.success() => {
                                effective_args = pass2_args;
                                use_assets_cwd = needs_assets_cwd;
                                two_pass_prefix = Some(prefix_path);
                                two_pass_duration_secs = pass_duration_secs;
                            }
                            Err(error) if error == "CANCELLED" => {
                                cleanup_two_pass_logs(&prefix_path);
                                remove_candidates(&candidates);
                                return Err(error);
                            }
                            _ => {
                                log::warn!(
                                    "[ffmpeg] 2-pass analysis failed for {}, falling back to single-pass",
                                    output_codec
                                );
                                cleanup_two_pass_logs(&prefix_path);
                            }
                        }
                    }
                }

                let mut ffmpeg_cmd = self.get_ffmpeg_command()?;
                if use_assets_cwd {
                    ffmpeg_cmd.current_dir(&self.assets_dir);
                }
                ffmpeg_cmd.args(effective_args);

                let (scale, offset) = two_pass_duration_secs.map_or((1.0, 0.0), |secs| (0.5, 0.5 * secs));
                let stdout_callback = build_ffmpeg_progress_callback_with_pass(
                    app_clone.clone(), video_id_for_progress.clone(), batch_id_for_progress.clone(),
                    scale, offset, true, voice_progress.clone(),
                );
                let executor = self.executor_builder()
                    .owner_window_opt(self.owner_window.as_deref())
                    .command(ffmpeg_cmd)
                    .with_cancel_support(
                        vec![video_id.to_string(), batch_id.clone()],
                        Some(cancel_callback.clone()),
                    )
                    .with_stdout_callback(stdout_callback)
                    .build()?;

                let wait_result = executor.spawn_and_wait_with_flag(cancelled.clone()).await;
                if let Some(ref prefix) = two_pass_prefix {
                    cleanup_two_pass_logs(prefix);
                }

                let error = match wait_result {
                    Ok(result) if result.success() => {
                        on_graphics_card = hardware_encoder_name.is_some();
                        break;
                    }
                    // Cancelled by the user: not tried again, & nothing is kept
                    Err(error) if error == "CANCELLED" => {
                        remove_candidates(&candidates);
                        return Err(error);
                    }
                    Ok(_) => "Video compression failed".to_string(),
                    Err(error) => error,
                };
                // The window compressing it was closed (its processes are stopped with it)
                if self
                    .owner_window
                    .as_deref()
                    .is_some_and(|label| self.window_missing(label))
                {
                    remove_candidates(&candidates);
                    return Err(error);
                }
                if is_last_attempt {
                    round_error = Some(error);
                    break;
                }
                log::warn!(
                    "[ffmpeg] compressing on the graphics card ({}) failed ({}), compressing on the CPU instead",
                    hardware_encoder_name.unwrap_or_default(),
                    error
                );
            }
            if let Some(error) = round_error {
                if candidates.is_empty() {
                    return Err(error);
                }
                log::warn!(
                    "[ffmpeg] compressing again for the target size failed ({}), keeping the earlier output",
                    error
                );
                break;
            }

            let (Some(target), Some(bitrate)) = (target_size, target_bitrate) else {
                break;
            };
            let output_size = std::fs::metadata(&output_file)
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            log::info!(
                "[ffmpeg] target size {} bytes: {} bytes {} on the {}",
                target.size_in_bytes,
                output_size,
                if is_quality_round {
                    "at the quality".to_string()
                } else {
                    format!("at {} kbit/s", bitrate)
                },
                if on_graphics_card { "graphics card" } else { "CPU" }
            );
            let candidate = output_file.with_file_name(format!(
                "{}.attempt{}.{}",
                video_id, size_attempt, convert_to_extension
            ));
            if std::fs::rename(&output_file, &candidate).is_ok() {
                candidates.push((candidate, output_size));
            }
            if !is_quality_round {
                samples.push(SizeSample {
                    on_graphics_card,
                    bitrate,
                    size: output_size,
                });
            }

            // Done when the quality fits, or an output is close under the size
            let is_close = candidates.iter().any(|(_, size)| {
                *size <= target.size_in_bytes
                    && *size as f64 >= target.size_in_bytes as f64 * TARGET_SIZE_CLOSE
            });
            if (is_quality_round && output_size <= target.size_in_bytes)
                || is_close
                || output_size == 0
                || size_attempt >= MAX_TARGET_SIZE_RETRIES
            {
                break;
            }
            let next_on_graphics_card = hardware_encoder.is_some() && !target.retry_on_cpu;
            let next_bitrate = next_target_bitrate(
                &samples,
                next_on_graphics_card,
                if is_audio_target {
                    planned_audio_bitrate.unwrap()
                } else {
                    target.video_bitrate
                },
                target.size_in_bytes,
            );
            let next_bitrate = if is_audio_target {
                let next = next_bitrate.clamp(minimum_audio_bitrate, maximum_audio_bitrate);
                if samples.iter().any(|sample| sample.bitrate == next) {
                    break;
                }
                next
            } else {
                next_bitrate
            };
            log::info!(
                "[ffmpeg] {} bytes is {} the target size of {} bytes, compressing again at {} kbit/s on the {}",
                output_size,
                if output_size > target.size_in_bytes {
                    "over"
                } else {
                    "well under"
                },
                target.size_in_bytes,
                next_bitrate,
                if next_on_graphics_card {
                    "graphics card"
                } else {
                    "CPU"
                }
            );
            target_bitrate = Some(next_bitrate);
            size_attempt += 1;
        }

        // The best output becomes the output; the others are kept, to be chosen instead
        let mut other_outputs: Vec<OutputOption> = Vec::new();
        if let (Some(target), false) = (target_size, candidates.is_empty()) {
            let best = candidates
                .iter()
                .filter(|(_, size)| *size <= target.size_in_bytes)
                .max_by_key(|(_, size)| *size)
                .or_else(|| candidates.iter().min_by_key(|(_, size)| *size))
                .map(|(path, size)| (path.clone(), *size));
            if let Some((best_path, best_size)) = best {
                for (path, size) in &candidates {
                    if *path == best_path {
                        std::fs::rename(path, &output_file).map_err(|err| err.to_string())?;
                    } else {
                        other_outputs.push(OutputOption {
                            file_path: path.display().to_string(),
                            size: *size,
                        });
                    }
                }
                log::info!(
                    "[ffmpeg] kept the output of {} bytes for the target size of {} bytes",
                    best_size,
                    target.size_in_bytes
                );
            }
        }

        // Clips are made after the video is fully compressed, so every other setting applies to
        // them as it does to the whole video. The video is encoded with a keyframe at each clip
        // boundary, so the clips can be split without encoding it again.
        if let Some(clip_length) = clip_length_seconds {
            let clips = self
                .split_video_into_clips(
                    &output_file,
                    video_id,
                    convert_to_extension,
                    clip_length,
                    Some(batch_id.as_str()),
                )
                .await?;
            std::fs::remove_file(&output_file).ok();
            for output in &other_outputs {
                std::fs::remove_file(&output.file_path).ok();
            }
            let first = clips
                .first()
                .ok_or_else(|| String::from("The video could not be split into clips."))?;
            return Ok(VideoCompressionResult {
                video_id: video_id.to_owned(),
                file_name: first.file_name.clone(),
                file_path: first.file_path.clone(),
                file_metadata: first.file_metadata.clone(),
                other_outputs: Vec::new(),
                clips,
            });
        }

        if convert_to_extension == "gif" {
            log::info!("[ffmpeg] Converting processed video to GIF");

            let temp_video_path = output_file.to_string_lossy().to_string();

            let gif_output_path = self
                .convert_video_to_gif(&temp_video_path, quality as u8, video_id, dimensions, fps)
                .await?;

            std::fs::remove_file(&temp_video_path).ok();
            log::info!(
                "[ffmpeg] Removed temporary video file: {:?}",
                temp_video_path
            );

            let gif_path = gif_output_path.to_string_lossy().to_string();
            let file_metadata = get_file_metadata(&gif_path);
            let gif_file_name = format!("{}.gif", video_id);

            return Ok(VideoCompressionResult {
                video_id: video_id.to_owned(),
                file_name: gif_file_name,
                file_path: gif_path,
                file_metadata: file_metadata.ok(),
                other_outputs: Vec::new(),
                clips: Vec::new(),
            });
        }

        let file_metadata = get_file_metadata(&output_file.to_string_lossy().to_string());
        Ok(VideoCompressionResult {
            video_id: video_id.to_owned(),
            file_name,
            file_path: output_file.display().to_string(),
            file_metadata: file_metadata.ok(),
            other_outputs,
            clips: Vec::new(),
        })
    }

    /// About the size a video comes out at with its settings (`config`, compressed by quality), in
    /// bytes: a short video is compressed whole, a longer one in a few short parts spread over it,
    /// whose size is scaled up to its length. Cancelled like a compression, by `estimate_id`.
    /// - `duration`: the video's length, in seconds
    pub async fn estimate_video_size(
        &mut self,
        estimate_id: &str,
        config: &VideoCompressionConfig,
        duration: f64,
    ) -> Result<u64, String> {
        if config.sequence.is_some() {
            return Err(String::from("Image sequences cannot be sampled."));
        }
        // The parts of the video kept (all of it, unless trimmed)
        let segments: Vec<(f64, f64)> = config
            .trim_segments
            .as_ref()
            .map(|segments| {
                segments
                    .iter()
                    .filter(|segment| segment.end > segment.start)
                    .map(|segment| (segment.start, segment.end))
                    .collect::<Vec<_>>()
            })
            .filter(|segments| !segments.is_empty())
            .unwrap_or_else(|| vec![(0.0, duration)]);
        let kept_length: f64 = segments.iter().map(|(start, end)| end - start).sum();
        if kept_length <= 0.0 {
            return Err("The video has no length".to_string());
        }

        // Short videos whole (exact), longer ones in many short parts spread evenly over the kept
        // length (footage often changes a lot over a video, so a few parts can be far off)
        let parts: Vec<Option<(f64, f64)>> = if kept_length <= ESTIMATE_WHOLE_VIDEO_SECONDS {
            vec![None]
        } else {
            let count = ((kept_length / ESTIMATE_SECONDS_PER_SAMPLE).round() as usize)
                .clamp(ESTIMATE_MIN_SAMPLES, ESTIMATE_MAX_SAMPLES);
            (0..count)
                .map(|index| {
                    let middle = kept_length * (index as f64 + 0.5) / count as f64;
                    // The kept segment the middle falls in (the last one, past its end), & the
                    // part around the middle within it
                    let mut offset = middle;
                    let (start, end) = segments
                        .iter()
                        .find(|(start, end)| {
                            let is_in = offset <= end - start;
                            if !is_in {
                                offset -= end - start;
                            }
                            is_in
                        })
                        .copied()
                        .unwrap_or(segments[segments.len() - 1]);
                    let length = end - start;
                    let part_length = ESTIMATE_SAMPLE_SECONDS.min(length);
                    let part_start = (start + offset.min(length) - part_length / 2.0)
                        .clamp(start, end - part_length);
                    Some((part_start, part_length))
                })
                .collect()
        };

        // Probe once across all samples so each sample encode does not respawn ffprobe 3x.
        let pre_probed = if parts.len() > 1 {
            let probe_audio = async {
                let mut ffprobe =
                    self.probe().ok()?.with_owner_window_opt(self.owner_window.as_deref());
                ffprobe.get_audio_streams(&config.video_path).await.ok()
            };
            let probe_color = async {
                let is_audio = AUDIO_EXTENSIONS.contains(&config.convert_to_extension.as_str());
                if is_audio {
                    return Some(None);
                }
                let mut ffprobe =
                    self.probe().ok()?.with_owner_window_opt(self.owner_window.as_deref());
                let color = ffprobe
                    .get_video_color(&config.video_path)
                    .await
                    .ok()
                    .flatten()
                    .map(|color| {
                        let info = video_dynamic_range::classify(&color);
                        (color, info)
                    });
                Some(color)
            };
            let probe_bitrate = async {
                if config.use_hardware_acceleration == Some(false) {
                    return None;
                }
                Some(self.source_video_bitrate(&config.video_path).await)
            };
            let (audio_streams, source_color, source_video_bitrate) =
                tokio::join!(probe_audio, probe_color, probe_bitrate);
            Some(PreProbedInput {
                audio_streams,
                source_color,
                source_video_bitrate,
            })
        } else {
            None
        };

        // A few parts at a time
        let mut size: u64 = 0;
        let mut encoded_length: f64 = 0.0;
        let mut pending = parts.into_iter().enumerate();
        let mut running = tokio::task::JoinSet::new();
        loop {
            while running.len() < ESTIMATE_PARALLEL_SAMPLES {
                let Some((index, range)) = pending.next() else {
                    break;
                };
                let app = self.app.clone();
                let owner_window = self.owner_window.clone();
                let config = config.clone();
                let estimate_id = estimate_id.to_string();
                let pre_probed = pre_probed.clone();
                running.spawn(async move {
                    let result = match &app {
                        Some(a) => FFMPEG::new(a)?,
                        None => FFMPEG::new_plain()?,
                    }
                        .with_owner_window_opt(owner_window.as_deref())
                        .with_hardware_acceleration(config.use_hardware_acceleration)
                        .with_cpu_thread_limit(config.cpu_threads)
                        .with_input_range(range)
                        .with_pre_probed(pre_probed)
                        .compress_video(
                            &config.video_path,
                            &config.convert_to_extension,
                            config.preset_name.as_deref(),
                            &format!("{}-{}", estimate_id, index),
                            Some(estimate_id.as_str()),
                            &config.audio_config,
                            config.quality,
                            config.dimensions,
                            config.fps.as_deref(),
                            config.video_codec.as_deref(),
                            config.transform_history.as_ref().map(|v| v.as_ref()),
                            config.watermark.as_ref(),
                            config.strip_metadata,
                            config.metadata_config.as_ref(),
                            None,
                            // A part is already taken from the kept segments
                            if range.is_some() {
                                None
                            } else {
                                config.trim_segments.as_ref()
                            },
                            None,
                            config.speed,
                            None,
                            None,
                            config.dynamic_range.as_ref(),
                        )
                        .await?;
                    let path = PathBuf::from(&result.file_path);
                    let part_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    std::fs::remove_file(&path).ok();
                    Ok::<(u64, Option<(f64, f64)>), String>((part_size, range))
                });
            }
            let Some(joined) = running.join_next().await else {
                break;
            };
            match joined.map_err(|err| err.to_string()).and_then(|result| result) {
                Ok((part_size, range)) => {
                    size += part_size;
                    encoded_length += range.map(|(_, length)| length).unwrap_or(kept_length);
                }
                // No more parts are started; those running finish (they are short) & are deleted
                Err(error) => {
                    while running.join_next().await.is_some() {}
                    return Err(error);
                }
            }
        }
        if encoded_length <= 0.0 {
            return Err("Nothing was encoded".to_string());
        }
        let estimate = (size as f64 * kept_length / encoded_length).round() as u64;
        log::info!(
            "[ffmpeg] estimated {} bytes for {:?} ({} bytes for {:.1} of {:.1} seconds)",
            estimate,
            config.video_path,
            size,
            encoded_length,
            kept_length
        );
        Ok(estimate)
    }

    /// Compressed videos in batch
    pub async fn compress_videos_batch(
        &mut self,
        batch_id: &str,
        videos: Vec<VideoCompressionConfig>,
    ) -> Result<BatchCompressionResult, String> {
        let mut results: std::collections::HashMap<String, VideoCompressionResult> =
            std::collections::HashMap::new();
        let total_count = videos.len();

        for (index, video_options) in videos.iter().enumerate() {
            let video_id = &video_options.video_id;

            let app_clone = self.app.clone();
            let batch_id_clone = batch_id.to_string();
            let video_id_clone = video_id.clone();

            // Forward VideoCompressionProgress -> BatchVideoCompressionProgress via native EventBus
            struct AbortOnDrop(Option<tokio::task::JoinHandle<()>>);
            impl Drop for AbortOnDrop {
                fn drop(&mut self) {
                    if let Some(h) = self.0.take() {
                        h.abort();
                    }
                }
            }
            let _progress_listener = {
                let mut rx = crate::core::host::subscribe_events();
                let batch_id_fwd = batch_id_clone.to_owned();
                let video_id_fwd = video_id_clone.clone();
                let handle = crate::core::host::spawn(async move {
                    while let Ok(evt) = rx.recv().await {
                        if evt.name == CustomEvents::VideoCompressionProgress.as_ref() {
                            if let Ok(progress) =
                                serde_json::from_value::<VideoCompressionProgress>(evt.payload)
                            {
                                if progress.video_id == video_id_fwd {
                                    let batch_progress = BatchVideoCompressionProgress {
                                        batch_id: batch_id_fwd.clone(),
                                        current_index: index,
                                        total_count,
                                        video_progress: progress,
                                    };
                                    crate::core::host::emit_event(
                                        CustomEvents::BatchVideoCompressionProgress.as_ref(),
                                        serde_json::to_value(batch_progress)
                                            .unwrap_or(serde_json::Value::Null),
                                    );
                                }
                            }
                        }
                    }
                });
                AbortOnDrop(Some(handle))
            };

            let mut ffmpeg_instance = match self.new_like().map(|f| {
                f.with_owner_window_opt(self.owner_window.as_deref())
                    .with_sequence(video_options.sequence.as_ref())
            }) {
                Ok(f) => f,
                Err(e) => return Err(format!("Failed to create ffmpeg instance: {}", e)),
            };

            let app_clone2 = self.app.clone();
            let batch_id_clone2 = batch_id.to_string();

            let video_path = &video_options.video_path;
            let convert_to_extension = &video_options.convert_to_extension;
            let preset_name = video_options.preset_name.as_deref();
            let batch_id_for_compression = batch_id;
            let audio_config = &video_options.audio_config;
            let quality = video_options.quality;
            let dimensions = video_options.dimensions;
            let fps = video_options.fps.as_deref();
            let video_codec = video_options.video_codec.as_deref();
            let transform_history = video_options.transform_history.as_ref().map(|v| v.as_ref());
            let watermark = video_options.watermark.as_ref();
            let metadata_config = video_options.metadata_config.as_ref();
            let thumbnail_path = video_options.custom_thumbnail_path.as_deref();
            let trim_segments = video_options.trim_segments.as_ref();
            let subtitles_config = video_options.subtitles_config.as_ref();
            let strip_metadata = video_options.strip_metadata;
            let speed = video_options.speed;

            match ffmpeg_instance
                .compress_video(
                    video_path,
                    convert_to_extension,
                    preset_name,
                    video_id,
                    Some(batch_id_for_compression),
                    audio_config,
                    quality,
                    dimensions,
                    fps,
                    video_codec,
                    transform_history,
                    watermark,
                    strip_metadata,
                    metadata_config,
                    thumbnail_path,
                    trim_segments,
                    subtitles_config,
                    speed,
                    video_options.clips.as_ref(),
                    video_options.target_size.as_ref(),
                    video_options.dynamic_range.as_ref(),
                )
                .await
            {
                Ok(result) => {
                    let video_id = result.video_id.clone();
                    results.insert(video_id, result.clone());

                    tokio::spawn(async move {
                        {
                            // To the whole app (any window can be compressing)
                            let window = app_clone2.clone();
                            let individual_compression_result: BatchVideoIndividualCompressionResult =
                                BatchVideoIndividualCompressionResult {
                                    batch_id: batch_id_clone2,
                                    result: result,
                                };
                            crate::core::host::emit_opt(
                                window.as_ref(),
                                CustomEvents::BatchVideoIndividualCompressionCompletion.as_ref(),
                                individual_compression_result,
                            );
                        }
                    });
                }
                Err(e) => {
                    if e == "CANCELLED" {
                        return Err(String::from("CANCELLED"));
                    }
                    log::error!("Failed to compress video at index {}: {}", index, e);
                }
            }
        }

        Ok(BatchCompressionResult { results })
    }

    /// Splits a finished video into clips of `clip_length` seconds (the last one shorter), without
    /// re-encoding: the video was encoded with a keyframe at each clip boundary
    async fn split_video_into_clips(
        &mut self,
        output_file: &Path,
        video_id: &str,
        extension: &str,
        clip_length: f64,
        batch_id: Option<&str>,
    ) -> Result<Vec<VideoClipResult>, String> {
        let output_path = output_file
            .to_str()
            .ok_or_else(|| String::from("Invalid output path."))?;
        let duration = {
            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
            ffprobe
                .get_video_basic_info(output_path)
                .await?
                .duration
                .filter(|duration| *duration > 0.0)
                .ok_or_else(|| String::from("The video's duration could not be read."))?
        };
        if clip_length >= duration {
            return Err(String::from(
                "The clip length must be shorter than the video.",
            ));
        }
        if clip_length < MIN_CLIP_LENGTH_SECONDS {
            return Err(String::from(
                "Each clip must be at least 1 second long.",
            ));
        }

        let ranges = clip_ranges(duration, clip_length);
        if ranges.is_empty() {
            return Err(String::from(
                "The clip length must be shorter than the video.",
            ));
        }
        let clip_count = ranges.len();
        let mut clips = Vec::with_capacity(clip_count);
        for (clip_index, (start, end)) in ranges.into_iter().enumerate() {
            let length = end - start;
            let file_name = format!("{}-clip-{}.{}", video_id, clip_index + 1, extension);
            super::compression_job::check()?;
            let clip_path: PathBuf = [self.assets_dir.clone(), PathBuf::from(&file_name)]
                .iter()
                .collect();
            let clip_path_str = clip_path.display().to_string();

            let mut ffmpeg_cmd = self.get_ffmpeg_command()?;
            ffmpeg_cmd.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{start:.3}"),
                "-i",
                output_path,
                "-t",
                &format!("{length:.3}"),
                "-map",
                "0",
                "-map_metadata",
                "0",
                "-map_chapters",
                "-1",
                "-c",
                "copy",
                "-avoid_negative_ts",
                "make_zero",
            ]);
            if matches!(extension, "mp4" | "m4v" | "mov") {
                ffmpeg_cmd.args(["-movflags", "+faststart"]);
            }
            ffmpeg_cmd.args(["-y", &clip_path_str]);

            let clip_path_for_cleanup = clip_path.clone();
            let cancel_callback: CancelCallback = Arc::new(move || {
                std::fs::remove_file(&clip_path_for_cleanup).ok();
            });
            let cancel_ids = match batch_id {
                Some(batch_id) => vec![video_id.to_string(), batch_id.to_string()],
                None => vec![video_id.to_string()],
            };
            let executor = self.executor_builder()
                .owner_window_opt(self.owner_window.as_deref())
                .command(ffmpeg_cmd)
                .with_cancel_support(cancel_ids, Some(cancel_callback))
                .build()?;
            let result = executor.spawn_and_wait().await?;
            if !result.success() {
                std::fs::remove_file(&clip_path).ok();
                return Err(format!(
                    "Failed to make clip {} of {}.",
                    clip_index + 1,
                    clip_count
                ));
            }

            let file_metadata = get_file_metadata(&clip_path_str).ok();
            clips.push(VideoClipResult {
                index: clip_index + 1,
                start_seconds: start,
                end_seconds: end,
                file_name,
                file_path: clip_path_str,
                file_metadata,
            });
        }

        if clips.is_empty() {
            return Err(String::from("The video could not be split into clips."));
        }
        Ok(clips)
    }

    /// Generates a .jpeg thumbnail image from a video path
    pub async fn generate_video_thumbnail(
        &mut self,
        video_path: &str,
        timestamp: Option<&str>,
    ) -> Result<VideoThumbnail, String> {
        if !Path::exists(Path::new(video_path)) {
            return Err(String::from("File does not exist in given path."));
        }
        // Nothing to take a picture of (e.g. an audio file without cover art): said without running
        // FFmpeg, whose failure would fill the log
        // (when it cannot be read, FFmpeg is still tried)
        let video_streams = {
            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
            ffprobe.get_video_streams(video_path).await
        };
        if video_streams
            .as_ref()
            .is_ok_and(|streams| streams.is_empty())
        {
            return Err(String::from("The media has no picture."));
        }
        // HDR is converted to SDR, as the picture is shown (& cropped on) as an ordinary JPEG
        let hdr_to_sdr = video_streams
            .ok()
            .and_then(|streams| streams.into_iter().next())
            .map(|stream| video_dynamic_range::VideoColor::from(&stream))
            .filter(|color| {
                video_dynamic_range::classify(color).dynamic_range == DynamicRange::Hdr
            })
            .and_then(|color| video_dynamic_range::filter(DynamicRangeOperation::ToSdr, &color));
        self.generate_video_thumbnail_with_filter(video_path, timestamp, hdr_to_sdr.as_deref())
            .await
    }

    /// Generates a `.jpeg` thumbnail using a pre-probed HDR-to-SDR filter so batch import does
    /// not need a second `ffprobe` invocation.
    pub async fn generate_video_thumbnail_with_filter(
        &mut self,
        video_path: &str,
        timestamp: Option<&str>,
        hdr_to_sdr: Option<&str>,
    ) -> Result<VideoThumbnail, String> {
        if !Path::exists(Path::new(video_path)) {
            return Err(String::from("File does not exist in given path."));
        }
        let thumbnail_filter = match hdr_to_sdr {
            Some(filter) => format!("scale=trunc(iw*sar/2)*2:ih,setsar=1,{filter}"),
            None => "scale=trunc(iw*sar/2)*2:ih,setsar=1".to_string(),
        };
        let id = nanoid!();
        let file_name = format!("{}.jpg", id);
        let output_path: PathBuf = [self.assets_dir.clone(), PathBuf::from(&file_name)]
            .iter()
            .collect();

        let timestamp_value = timestamp.unwrap_or("00:00:01.00");

        let mut ffmpeg_cmd = self.get_ffmpeg_command()?;
        ffmpeg_cmd.args([
            "-ss",
            timestamp_value,
            "-i",
            video_path,
            "-vf",
            &thumbnail_filter,
            "-frames:v",
            "1",
            // Without an explicit quality, the jpeg encoder falls back to a 200kb/s bitrate target,
            // giving a visibly soft image (it's also what the transform editor crops on).
            // 4 is visually close to the max (2) at ~40% smaller files. Keep the native resolution,
            // since crop coordinates from the editor are applied to the source in these pixels.
            "-q:v",
            "4",
            "-an",
            "-sn",
            &output_path.display().to_string(),
            "-y",
        ]);

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(ffmpeg_cmd)
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err("Video is corrupted or thumbnail generation failed".to_string());
        }

        Ok(VideoThumbnail {
            id,
            file_name,
            file_path: output_path.display().to_string(),
        })
    }

    /// Extracts a subtitle stream from a video file to a separate subtitle file
    pub async fn extract_subtitle(
        &mut self,
        video_path: &str,
        stream_index: u32,
        output_path: &str,
        output_format: &str,
    ) -> Result<String, String> {
        if !Path::exists(Path::new(video_path)) {
            return Err(String::from("File does not exist in given path."));
        }

        let output_path_buf = PathBuf::from(output_path);

        if let Some(parent_dir) = output_path_buf.parent() {
            if !Path::exists(parent_dir) {
                return Err(String::from("Target directory does not exist."));
            }
        }

        let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
        let subtitle_streams = ffprobe.get_subtitle_streams(video_path).await?;

        let target_stream = match subtitle_streams.iter().find(|s| s.index == stream_index) {
            Some(stream) => stream,
            None => {
                let available_indices: Vec<u32> =
                    subtitle_streams.iter().map(|s| s.index).collect();
                return Err(format!(
                    "Subtitle stream with global index {} not found. Available subtitle stream indices: {:?}",
                    stream_index, available_indices
                ));
            }
        };

        let codec = &target_stream.codec;

        let subtitle_specific_index = subtitle_streams
            .iter()
            .position(|s| s.index == stream_index)
            .unwrap_or(0);

        let ffmpeg_codec = match output_format {
            "vtt" => "webvtt",
            _ => output_format,
        };

        if matches!(
            codec.as_str(),
            "hdmv_pgs_subtitle" | "dvd_subtitle" | "xsub"
        ) {
            return Err(format!(
                "Cannot extract subtitle: Codec '{}' cannot be converted to {}. This is an image-based subtitle format (e.g., Blu-ray PGS or DVD VobSub).",
                codec, output_format.to_uppercase()
            ));
        }

        let mut ffmpeg_cmd = self.get_ffmpeg_command()?;
        ffmpeg_cmd
            .args(["-i", video_path])
            .args(["-map", &format!("0:s:{}", subtitle_specific_index)])
            .args(["-c:s", ffmpeg_codec])
            .arg(&output_path_buf)
            .arg("-y");

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(ffmpeg_cmd)
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            if Path::exists(&output_path_buf) {
                return Err(format!(
                    "Failed to extract subtitle (exit code {}). The subtitle may be in an unsupported format.",
                    result.code()
                ));
            } else {
                return Err(String::from(
                    "Failed to extract subtitle: Output file was not created.",
                ));
            }
        }

        Ok(output_path.to_string())
    }

    pub async fn convert_video_to_gif(
        &mut self,
        video_path: &str,
        quality: u8,
        video_id: &str,
        dimensions: Option<(f64, f64)>,
        fps: Option<&str>,
    ) -> Result<PathBuf, String> {
        let output_filename = format!("{}.gif", video_id);
        let output_path: PathBuf = [self.assets_dir.clone(), PathBuf::from(&output_filename)]
            .iter()
            .collect();

        let output_path_str = output_path
            .to_str()
            .ok_or("Invalid output path")?
            .to_string();

        let video_duration_seconds = {
            let mut ffprobe = self.probe()?.with_owner_window_opt(self.owner_window.as_deref());
            let video_info = ffprobe.get_video_basic_info(video_path).await?;
            video_info.duration.unwrap_or(0.0)
        };

        let video_duration_offset = if video_duration_seconds > 0.0 {
            let hours = (video_duration_seconds / 3600.0) as u32;
            let minutes = ((video_duration_seconds % 3600.0) / 60.0) as u32;
            let seconds = video_duration_seconds % 60.0;
            format!("{:02}:{:02}:{:05.2}", hours, minutes, seconds)
        } else {
            String::from("00:00:00.00")
        };

        let mut ffmpeg_cmd = self.get_ffmpeg_command()?;
        ffmpeg_cmd.args([
            "-i",
            video_path,
            "-pix_fmt",
            "yuv420p", // Convert to 8-bit for yuv4mpegpipe compatibility
            "-f",
            "yuv4mpegpipe",
            "-",
        ]);

        let gifski_quality = quality.clamp(1, 100);
        let mut gifski_args: Vec<String> = vec!["-Q".to_string(), gifski_quality.to_string()];

        if let Some(fps_val) = fps {
            gifski_args.extend(["-r".to_string(), fps_val.to_string()]);
        }

        if let Some((width, height)) = dimensions {
            gifski_args.extend([
                "-W".to_string(),
                width.to_string(),
                "-H".to_string(),
                height.to_string(),
            ]);
        }

        gifski_args.extend(["-o".to_string(), output_path_str, "-".to_string()]);

        let gifski_args_refs: Vec<&str> = gifski_args.iter().map(|s| s.as_str()).collect();

        let image_compressor = self.image_compressor()?.with_owner_window_opt(self.owner_window.as_deref());
        let mut gifski_cmd = image_compressor
            .get_gifski_command()
            .map_err(|e| format!("Gifski command error: {}", e))?;
        gifski_cmd.args(&gifski_args_refs);

        log::info!(
            "[ffmpeg] final ffmpeg -> gifski args: {:?} | {:?}",
            ffmpeg_cmd.get_args(),
            gifski_cmd.get_args()
        );

        let cancel_callback = Arc::new(|| {
            log::info!("CANCELLED Video to GIF conversion");
        });

        let app_clone = self.app.clone();
        let video_id_for_progress = video_id.to_string();
        let video_duration_offset_clone = video_duration_offset.clone();
        let time_regex = Regex::new(r"time=(?P<time>[\d:.]+)").unwrap();

        let stderr_callback = Arc::new(move |process_index: usize, stderr_line: String| {
            if process_index == 0 {
                if let Some(cap) = time_regex.captures(&stderr_line) {
                    if let Some(time) = cap.name("time") {
                        let current_duration = time.as_str();
                        if !current_duration.is_empty() {
                            let combined_duration = if let Some(sum) =
                                utils::duration::add_durations(&[
                                    &video_duration_offset_clone,
                                    current_duration,
                                ]) {
                                sum
                            } else {
                                current_duration.to_string()
                            };

                            let video_progress = VideoCompressionProgress {
                                video_id: video_id_for_progress.clone(),
                                batch_id: String::new(),
                                current_duration: combined_duration,
                            };
                            {
                                // To the whole app (any window can be compressing)
                                let window = app_clone.clone();
                                crate::core::host::emit_opt(
                                    window.as_ref(),
                                    CustomEvents::VideoCompressionProgress.as_ref(),
                                    video_progress,
                                );
                            }
                        }
                    }
                }
            }
        });

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .commands(vec![ffmpeg_cmd, gifski_cmd])
            .with_piped()
            .with_cancel_support(vec![video_id.to_string()], Some(cancel_callback))
            .with_stderr_callback(stderr_callback)
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err("Video to GIF conversion failed".to_string());
        }

        Ok(output_path)
    }
}

/// Builds complete FFmpeg filter complex for video/image post-processing
/// A video up to this long (seconds) is compressed whole for its estimated size
const ESTIMATE_WHOLE_VIDEO_SECONDS: f64 = 15.0;

/// A longer one is compressed in parts this long (seconds), one for about every this many
/// seconds of it (within the fewest & the most), a few at a time, for its estimate
const ESTIMATE_SAMPLE_SECONDS: f64 = 1.5;
const ESTIMATE_SECONDS_PER_SAMPLE: f64 = 20.0;
const ESTIMATE_MIN_SAMPLES: usize = 6;
const ESTIMATE_MAX_SAMPLES: usize = 16;
const ESTIMATE_PARALLEL_SAMPLES: usize = 3;

/// By quality on macOS, a graphics card's bitrate is kept under this part of the source's (see
/// `hardware_encoder::to_hardware_args`), so its output comes out smaller than the original
const HARDWARE_QUALITY_CAP_SHARE: f64 = 0.7;

/// How many times a video is encoded again when it missed its target size
const MAX_TARGET_SIZE_RETRIES: u32 = 3;

/// An output at least this part of its target size (& within it) is kept as it is
const TARGET_SIZE_CLOSE: f64 = 0.85;

/// The part of its target size a retry aims for, leaving room for the encoder's drift
const TARGET_SIZE_AIM: f64 = 0.96;

/// The most a retry's bitrate changes from the previous one's (up or down)
const MAX_TARGET_SIZE_CHANGE: f64 = 4.0;

/// Sent to the window compressing a video when it is encoded again for its target size
const TARGET_SIZE_RETRY_EVENT: &str = "target-size-retry";

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TargetSizeRetry {
    video_id: String,
    /// The encode it is (2 for the first retry)
    pass: u32,
    /// Encoded again on the CPU (instead of the graphics card)
    on_cpu: bool,
}

/// Whether this CPU video codec benefits cleanly from 2-pass VBR in target-size mode.
fn supports_cpu_two_pass(codec: &str) -> bool {
    matches!(codec, "libx264" | "libx265" | "libvpx-vp9" | "mpeg4")
}

/// Inserts `-pass`/`-passlogfile` (or `x265-params` for `libx265`) into a CPU bitrate command to
/// produce `(pass1_args, pass2_args, needs_assets_cwd)`.
fn build_two_pass_args(
    cpu_args: &[String],
    codec: &str,
    log_prefix: &Path,
    log_file_name: &str,
) -> Option<(Vec<String>, Vec<String>, bool)> {
    let y_idx = cpu_args.iter().rposition(|arg| arg == "-y")?;
    if y_idx + 1 >= cpu_args.len() {
        return None;
    }

    // `libx265` reads pass/stats via `-x265-params`; a relative stats filename avoids Windows drive
    // colons breaking `:stats=...`, provided input/output arguments are absolute.
    let uses_x265 = codec == "libx265";
    if uses_x265 {
        let mut idx = 0;
        while idx < cpu_args.len() {
            if cpu_args[idx] == "-i" {
                if let Some(p) = cpu_args.get(idx + 1) {
                    if !Path::new(p).is_absolute() {
                        return None;
                    }
                }
                idx += 2;
                continue;
            }
            idx += 1;
        }
        if !Path::new(&cpu_args[y_idx + 1]).is_absolute() {
            return None;
        }
    }

    let mut existing_x265_params: Option<String> = None;

    // Pass 1 strips container faststart flags, subtitle streams, and attached cover-art maps so it
    // writes only stats to the null muxer cleanly.
    let mut pass1: Vec<String> = Vec::with_capacity(cpu_args.len() + 6);
    let mut i = 0;
    while i < y_idx {
        let arg = cpu_args[i].as_str();
        let next = cpu_args.get(i + 1).map(String::as_str);
        match (arg, next) {
            ("-x265-params", Some(val)) if uses_x265 => {
                existing_x265_params = Some(val.to_string());
                i += 2;
            }
            ("-movflags", Some(_))
            | ("-c:v:1", Some(_))
            | ("-disposition:v:1", Some(_))
            | ("-map", Some("1")) => {
                i += 2;
            }
            (k, Some(_)) if k.starts_with("-c:s:") || k.starts_with("-metadata:s:s:") => {
                i += 2;
            }
            ("-map", Some(target)) if target.contains(":s") => {
                i += 2;
            }
            _ => {
                pass1.push(cpu_args[i].clone());
                i += 1;
            }
        }
    }

    let log_str = log_prefix.to_string_lossy().into_owned();
    let pass_flags = |pass: u8| -> Vec<String> {
        if uses_x265 {
            let mut combined = format!("pass={}:stats={}.x265:log-level=error", pass, log_file_name);
            if let Some(extra) = existing_x265_params.as_deref().filter(|s| !s.is_empty()) {
                combined.push(':');
                combined.push_str(extra);
            }
            vec!["-x265-params".to_string(), combined]
        } else {
            vec![
                "-pass".to_string(),
                pass.to_string(),
                "-passlogfile".to_string(),
                log_str.clone(),
            ]
        }
    };

    pass1.extend(pass_flags(1));
    pass1.extend([
        "-f".to_string(),
        "null".to_string(),
        if cfg!(windows) {
            "NUL".to_string()
        } else {
            "/dev/null".to_string()
        },
    ]);

    let mut pass2 = Vec::with_capacity(cpu_args.len() + 4);
    let mut j = 0;
    while j < y_idx {
        if uses_x265 && cpu_args[j] == "-x265-params" && j + 1 < y_idx {
            j += 2;
            continue;
        }
        pass2.push(cpu_args[j].clone());
        j += 1;
    }
    pass2.extend(pass_flags(2));
    pass2.extend_from_slice(&cpu_args[y_idx..]);

    Some((pass1, pass2, uses_x265))
}

fn cleanup_two_pass_logs(prefix: &Path) {
    let Some(dir) = prefix.parent() else {
        return;
    };
    let Some(stem) = prefix.file_name().and_then(|s| s.to_str()) else {
        return;
    };
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(stem) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

/// The options encoding a video at an average bitrate (in kbit/s), with its peaks kept near it
fn bitrate_args(video_bitrate: u32) -> Vec<String> {
    vec![
        "-b:v:0".to_string(),
        format!("{}k", video_bitrate),
        "-maxrate:v:0".to_string(),
        format!("{}k", video_bitrate.saturating_mul(3) / 2),
        "-bufsize:v:0".to_string(),
        format!("{}k", video_bitrate.saturating_mul(2)),
    ]
}

/// Limits CPU decoding, filtergraph, and encoder threads (`x265`/`svtav1` need encoder-specific
/// pool options because both ignore FFmpeg's `-threads` flag for their worker pools).
fn with_thread_limit(args: &[String], limit: usize) -> Vec<String> {
    let Some(output_option) = args.iter().rposition(|arg| arg == "-y") else {
        return args.to_vec();
    };
    let limit_str = limit.to_string();
    let video_codec = args
        .windows(2)
        .find_map(|pair| (pair[0] == "-c:v:0").then(|| pair[1].as_str()));

    let mut next = Vec::with_capacity(args.len() + 12);
    next.extend([
        "-filter_threads".to_string(),
        limit_str.clone(),
        "-filter_complex_threads".to_string(),
        limit_str.clone(),
    ]);

    let mut i = 0;
    while i < output_option {
        if args[i] == "-i" && i + 1 < output_option {
            next.extend(["-threads".to_string(), limit_str.clone()]);
            next.push(args[i].clone());
            next.push(args[i + 1].clone());
            i += 2;
        } else {
            next.push(args[i].clone());
            i += 1;
        }
    }

    match video_codec {
        Some("libx265") => next.extend(["-x265-params".to_string(), format!("pools={}", limit)]),
        Some("libsvtav1") => next.extend(["-svtav1-params".to_string(), format!("lp={}", limit)]),
        _ => {}
    }
    next.extend(["-threads".to_string(), limit_str]);
    next.extend_from_slice(&args[output_option..]);
    next
}

/// The arguments of an ffmpeg command encoding at a video bitrate (see `bitrate_args`): its
/// bitrate options replaced, & a constant quality (`-crf`) dropped
fn with_bitrate(args: &[String], video_bitrate: u32) -> Vec<String> {
    let mut next = Vec::with_capacity(args.len() + 6);
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-b:v:0" if index + 1 < args.len() => {
                next.extend(bitrate_args(video_bitrate));
                index += 2;
            }
            "-crf" | "-maxrate:v:0" | "-bufsize:v:0" if index + 1 < args.len() => index += 2,
            arg => {
                next.push(arg.to_string());
                index += 1;
            }
        }
    }
    next
}

// Audio files and extracted tracks share the same preset quality scale.
fn audio_bitrate_for_quality(quality: u16) -> u32 {
    match quality {
        0..=20 => 64,
        21..=40 => 96,
        41..=60 => 128,
        61..=80 => 192,
        _ => 256,
    }
}

fn vorbis_sample_rate(source: u32) -> u32 {
    [
        8000_u32, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000,
    ]
    .into_iter()
    .min_by_key(|rate| rate.abs_diff(source))
    .unwrap_or(48000)
}

fn audio_encoder_bitrate_limits(codec: &str, sample_rate: u32, channels: u32) -> (u32, u32) {
    if codec != "libvorbis" {
        return (8, if codec == "libmp3lame" { 320 } else { 256 });
    }
    let rate = vorbis_sample_rate(sample_rate);
    let channels = channels.max(1);
    let minimum = if rate <= 8000 {
        8 * channels
    } else if rate <= 24000 {
        16 * channels
    } else if channels == 1 {
        32
    } else {
        24 * channels
    };
    let per_channel_maximum = if rate <= 8000 {
        32
    } else if rate <= 12000 {
        48
    } else if rate <= 16000 {
        96
    } else if rate <= 24000 {
        64
    } else if rate <= 32000 {
        160
    } else {
        192
    };
    (
        minimum,
        (per_channel_maximum * channels).min(256).max(minimum),
    )
}

fn audio_encoder_sample_rate_args(codec: &str, sample_rate: u32) -> Vec<String> {
    if codec == "libvorbis" {
        vec!["-ar".into(), vorbis_sample_rate(sample_rate).to_string()]
    } else {
        vec![]
    }
}

fn audio_target_encoder_args(codec: &str) -> Vec<String> {
    match codec {
        "libmp3lame" => vec!["-abr".into(), "1".into()],
        "libopus" => vec!["-vbr".into(), "constrained".into()],
        _ => vec![],
    }
}

/// The same encoder configuration is used for quality, custom bitrates and size attempts.
/// Lossless formats ignore bitrate; Vorbis bitrate limits and resampling apply in every mode.
fn audio_output_encoding_args(
    codec: &str,
    sample_rate: u32,
    channels: u32,
    bitrate: Option<u32>,
    target_size: bool,
) -> Vec<String> {
    let mut args = vec!["-c:a".into(), codec.into()];
    if !matches!(codec, "flac" | "alac" | "pcm_s16le") {
        let bitrate = if codec == "libvorbis" {
            let (minimum, maximum) = audio_encoder_bitrate_limits(codec, sample_rate, channels);
            Some(bitrate.unwrap_or(128).clamp(minimum, maximum))
        } else if codec == "libopus" {
            bitrate.map(|value| value.clamp(6, 256 * channels.max(1)))
        } else {
            bitrate
        };
        if let Some(bitrate) = bitrate {
            args.extend(["-b:a".into(), format!("{}k", bitrate)]);
        }
    }
    args.extend(audio_encoder_sample_rate_args(codec, sample_rate));
    if codec == "libopus" && channels > 2 {
        args.extend(["-mapping_family".into(), "1".into()]);
    }
    if target_size {
        args.extend(audio_target_encoder_args(codec));
    }
    args
}

/// Change only the audio bitrate; every retry still reads the original source.
fn with_audio_bitrate(args: &[String], bitrate: u32) -> Vec<String> {
    let mut next = args.to_vec();
    if let Some(index) = next.iter().position(|arg| arg == "-b:a") {
        if let Some(value) = next.get_mut(index + 1) {
            *value = format!("{}k", bitrate);
        }
    }
    next
}

/// An encode for a target size: where it ran, its bitrate (kbit/s) & the size it came out
struct SizeSample {
    on_graphics_card: bool,
    bitrate: u32,
    size: u64,
}

/// The bitrate (kbit/s) of the next encode for a target size, from the earlier encodes on the same
/// encoder (the CPU keeps to a bitrate, while a graphics card often keeps well below it):
/// - none yet (e.g. retrying on the CPU after the graphics card): the bitrate planned for the size
/// - one under & one over the size: between them, where the size is aimed for
/// - otherwise: along the line through the last two, or in proportion to the last one
fn next_target_bitrate(
    samples: &[SizeSample],
    on_graphics_card: bool,
    planned_bitrate: u32,
    target_size: u64,
) -> u32 {
    let same: Vec<&SizeSample> = samples
        .iter()
        .filter(|sample| sample.on_graphics_card == on_graphics_card && sample.size > 0)
        .collect();
    let Some(last) = same.last() else {
        return planned_bitrate;
    };
    let goal = target_size as f64 * TARGET_SIZE_AIM;
    let under = same
        .iter()
        .filter(|sample| sample.size <= target_size)
        .max_by_key(|sample| sample.size);
    let over = same
        .iter()
        .filter(|sample| sample.size > target_size)
        .min_by_key(|sample| sample.size);

    let next = match (under, over) {
        (Some(under), Some(over)) if over.bitrate > under.bitrate => {
            let part = ((goal - under.size as f64) / (over.size as f64 - under.size as f64))
                .clamp(0.1, 0.9);
            under.bitrate as f64 + part * (over.bitrate - under.bitrate) as f64
        }
        _ => {
            let proportional = last.bitrate as f64 * goal / last.size as f64;
            let along_line = same
                .len()
                .checked_sub(2)
                .map(|index| same[index])
                .filter(|previous| previous.bitrate != last.bitrate)
                .map(|previous| {
                    let slope = (last.size as f64 - previous.size as f64)
                        / (last.bitrate as f64 - previous.bitrate as f64);
                    (slope, last.bitrate as f64 + (goal - last.size as f64) / slope)
                })
                .filter(|(slope, _)| slope.is_finite() && *slope > 0.0)
                .map(|(_, bitrate)| bitrate);
            along_line.unwrap_or(proportional).clamp(
                last.bitrate as f64 / MAX_TARGET_SIZE_CHANGE,
                last.bitrate as f64 * MAX_TARGET_SIZE_CHANGE,
            )
        }
    };
    let mut next = next.floor().max(1.0) as u32;
    // Never the same bitrate again (it would come out the same)
    if same.iter().any(|sample| sample.bitrate == next) {
        let factor = if last.size > target_size { 0.93 } else { 1.05 };
        next = ((next as f64) * factor).floor().max(1.0) as u32;
    }
    next
}

/// Maps the 0..=100 quality slider to an encoder CRF (36 at 0, 24 at
/// 100; out-of-range falls back to 28). When a watermark is baked into
/// the encode, subtract 6 (floored at 18): sharp-edged, saturated
/// graphics degrade far faster than photographic content at the same
/// CRF, so the encoder gets headroom to keep them legible.
pub fn quality_to_crf(quality: u16, has_watermark: bool) -> u16 {
    let crf = if (0..=100).contains(&quality) {
        let (min_crf, max_crf) = (24_u16, 36_u16);
        min_crf + (max_crf - min_crf) - ((max_crf - min_crf) * quality) / 100
    } else {
        28
    };
    if has_watermark {
        crf.saturating_sub(6).max(18)
    } else {
        crf
    }
}

/// Combines transforms (crop, rotate, flip) + scale (dimensions) + padding
pub fn build_ffmpeg_filters(
    transform_history: Option<&MediaTransformHistory>,
    dimensions: Option<(f64, f64)>,
    dynamic_range_filter: Option<&str>,
) -> String {
    let mut filters = build_transform_filters(transform_history, dimensions);

    // After the crop & scale, so fewer pixels are converted
    if let Some(filter) = dynamic_range_filter {
        filters.push(filter.to_string());
    }

    // Video encoders (e.g. yuv420p) require even dimensions
    filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string());

    filters.join(",")
}

/// Crop, rotate, flip and scale filters, without any encoder-specific padding
pub fn build_transform_filters(
    transform_history: Option<&MediaTransformHistory>,
    dimensions: Option<(f64, f64)>,
) -> Vec<String> {
    let mut filters: Vec<String> = Vec::new();
    let mut latest_crop: Option<&MediaTransformCrop> = None;
    let mut latest_straighten: Option<f64> = None;

    if let Some(actions) = transform_history {
        for action in actions {
            match action {
                MediaTransform::Rotate { value } => {
                    let angle = *value;
                    match angle % 360 {
                        -90 | 270 => filters.push("transpose=2".to_string()),
                        90 | -270 => filters.push("transpose=1".to_string()),
                        180 | -180 => filters.push("hflip,vflip".to_string()),
                        _ => {}
                    }
                }
                MediaTransform::Flip { value } => {
                    if value.horizontal {
                        filters.push("hflip".to_string());
                    }
                    if value.vertical {
                        filters.push("vflip".to_string());
                    }
                }
                MediaTransform::Crop { value } => {
                    latest_crop = Some(value);
                }
                MediaTransform::Straighten { value } => {
                    latest_straighten = Some(*value);
                }
            }
        }
    }

    // The tilt is around the center, onto a frame that holds the whole tilted picture, which is
    // the area the crop is made in
    if let Some(filter) = latest_straighten.and_then(build_straighten_filter) {
        filters.push(filter);
    }

    // Apply only the last crop
    if let Some(c) = latest_crop {
        let w = c.width.round() as i64;
        let h = c.height.round() as i64;
        let x = c.left.round() as i64;
        let y = c.top.round() as i64;

        filters.push(format!("crop={}:{}:{}:{}", w, h, x, y));
    }

    if let Some((width, height)) = dimensions {
        let w = width.round() as i64;
        let h = height.round() as i64;
        filters.push(format!("scale={}:{}:flags=lanczos", w, h));
    }

    filters
}

/// The `rotate` filter of a slight tilt (clockwise, in degrees); `None` without a tilt. The corners
/// left uncovered are transparent where the format allows it (black otherwise), and are cropped
/// out by the editor.
fn build_straighten_filter(angle: f64) -> Option<String> {
    if !angle.is_finite() || angle.abs() < 0.01 {
        return None;
    }
    let radians = format!("{:.6}", angle.to_radians());
    Some(format!(
        "rotate={radians}:ow=rotw({radians}):oh=roth({radians}):fillcolor=black@0"
    ))
}

#[cfg(test)]
mod thread_limit_tests {
    use super::*;

    #[test]
    fn thread_limit_is_added_before_the_output() {
        let args: Vec<String> = [
            "-i",
            "in.mp4",
            "-c:v:0",
            "libx264",
            "-crf",
            "28",
            "-y",
            "out.mp4",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            with_thread_limit(&args, 4),
            [
                "-filter_threads",
                "4",
                "-filter_complex_threads",
                "4",
                "-threads",
                "4",
                "-i",
                "in.mp4",
                "-c:v:0",
                "libx264",
                "-crf",
                "28",
                "-threads",
                "4",
                "-y",
                "out.mp4",
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>()
        );
    }

    #[test]
    fn cpu_thread_limit_sets_x265_pools_even_across_two_pass() {
        let root = std::env::temp_dir();
        let input = root.join("in.mov");
        let output = root.join("out.mov");
        let args: Vec<String> = [
            "-i",
            input.to_str().unwrap(),
            "-c:v:0",
            "libx265",
            "-b:v:0",
            "1500k",
            "-y",
            output.to_str().unwrap(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let limited = with_thread_limit(&args, 8);
        assert!(limited.windows(2).any(|w| w == ["-x265-params", "pools=8"]));

        let (pass1, pass2, needs_cwd) =
            build_two_pass_args(&limited, "libx265", &root.join("p"), "p").unwrap();
        assert!(needs_cwd);
        for cmd in [&pass1, &pass2] {
            let x265_vals: Vec<&str> = cmd
                .windows(2)
                .filter_map(|w| (w[0] == "-x265-params").then_some(w[1].as_str()))
                .collect();
            assert_eq!(x265_vals.len(), 1);
            assert!(x265_vals[0].contains("pools=8"));
        }
    }
}

#[cfg(test)]
mod transform_filters_tests {
    use super::*;
    use crate::core::domain::MediaTransformFlip;

    #[test]
    fn straighten_is_applied_after_rotations_and_before_the_crop() {
        let history = vec![
            MediaTransform::Straighten { value: 3.0 },
            MediaTransform::Rotate { value: 90 },
            MediaTransform::Flip {
                value: MediaTransformFlip {
                    horizontal: true,
                    vertical: false,
                },
            },
            MediaTransform::Crop {
                value: MediaTransformCrop {
                    top: 10.0,
                    left: 20.0,
                    width: 300.0,
                    height: 200.0,
                },
            },
            MediaTransform::Straighten { value: -2.5 },
        ];
        let filters = build_transform_filters(Some(&history), None);
        assert_eq!(
            filters,
            vec![
                "transpose=1".to_string(),
                "hflip".to_string(),
                "rotate=-0.043633:ow=rotw(-0.043633):oh=roth(-0.043633):fillcolor=black@0"
                    .to_string(),
                "crop=300:200:20:10".to_string(),
            ]
        );
    }

    #[test]
    fn no_tilt_adds_no_filter() {
        let history = vec![MediaTransform::Straighten { value: 0.0 }];
        assert!(build_transform_filters(Some(&history), None).is_empty());
    }
}

#[cfg(test)]
mod audio_target_size_tests {
    use super::*;

    #[test]
    fn audio_retry_preserves_format_codec_and_filters() {
        let args: Vec<String> = [
            "-i",
            "original.wav",
            "-b:a",
            "128k",
            "-c:a",
            "aac",
            "-filter:a:0",
            "atempo=2",
            "output.m4a",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let retry = with_audio_bitrate(&args, 96);
        assert_eq!(retry[3], "96k");
        for index in [0, 1, 2, 4, 5, 6, 7, 8] {
            assert_eq!(retry[index], args[index]);
        }
        assert!(!retry.iter().any(|arg| arg.starts_with("-b:v")));
    }

    #[test]
    fn oversize_audio_retries_below_100_kbps() {
        let samples = [SizeSample {
            on_graphics_card: false,
            bitrate: 64,
            size: 110_000,
        }];
        let next = next_target_bitrate(&samples, false, 64, 100_000);
        assert!(next < 64 && next >= 8);
        assert_eq!(
            audio_encoder_bitrate_limits("libmp3lame", 48000, 2),
            (8, 320)
        );
        assert_eq!(
            audio_encoder_bitrate_limits("libvorbis", 48000, 2),
            (48, 256)
        );
    }

    /// Uses the shipped encoder and retry calculation, with trim and speed filters preserved.
    #[test]
    fn bundled_audio_encoders_reach_target_without_changing_format() {
        let ffmpeg = crate::core::tool_bundle::resolve_tool_path("ffmpeg").unwrap();
        let ffprobe = crate::core::tool_bundle::resolve_tool_path("ffprobe").unwrap();
        struct Work(PathBuf);
        impl Drop for Work {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let work = Work(std::env::temp_dir().join(format!("compresso-audio-size-{}", nanoid!())));
        std::fs::create_dir_all(&work.0).unwrap();
        for (format, selected_codec, expected_codec, sample_rate, channels) in [
            ("mp3", "libmp3lame", "mp3", 48000, 2),
            ("m4a", "aac", "aac", 48000, 2),
            ("ogg", "libvorbis", "vorbis", 48000, 2),
            ("opus", "libopus", "opus", 48000, 2),
            ("ogg", "libopus", "opus", 48000, 2),
            ("ogg", "libvorbis", "vorbis", 192000, 1),
            ("ogg", "libvorbis", "vorbis", 8000, 2),
            ("ogg", "libvorbis", "vorbis", 22050, 1),
            ("ogg", "libvorbis", "vorbis", 44100, 1),
        ] {
            let output = work.0.join(format!("audio.{format}"));
            let mut samples = Vec::new();
            // Force an oversized first attempt to exercise real measured-size retries.
            let (minimum, maximum) =
                audio_encoder_bitrate_limits(selected_codec, sample_rate, channels);
            let mut bitrate =
                (if sample_rate == 192000 { 256 } else { 160 }).clamp(minimum, maximum);
            let input =
                format!("anoisesrc=color=pink:seed=42:duration=30:sample_rate={sample_rate}");
            let channel_count = channels.to_string();
            let limit = 90_000;
            let mut fitted = false;
            for _ in 0..=MAX_TARGET_SIZE_RETRIES {
                let args: Vec<String> = [
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    input.as_str(),
                    "-ac",
                    channel_count.as_str(),
                    "-af",
                    "atrim=start=5:end=25,asetpts=PTS-STARTPTS,atempo=2",
                ]
                .into_iter()
                .map(String::from)
                .collect();
                let mut args = args;
                args.extend(audio_output_encoding_args(
                    selected_codec,
                    sample_rate,
                    channels,
                    Some(bitrate),
                    true,
                ));
                let result = std::process::Command::new(&ffmpeg)
                    .args(args)
                    .arg(&output)
                    .output()
                    .unwrap();
                assert!(
                    result.status.success(),
                    "{format}: {}",
                    String::from_utf8_lossy(&result.stderr)
                );
                let size = std::fs::metadata(&output).unwrap().len();
                samples.push(SizeSample {
                    on_graphics_card: false,
                    bitrate,
                    size,
                });
                if size <= limit {
                    fitted = true;
                    break;
                }
                bitrate = next_target_bitrate(&samples, false, 66, limit).clamp(minimum, maximum);
            }
            assert!(fitted, "{format}/{selected_codec}: no output within target");
            let probe = std::process::Command::new(&ffprobe)
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=codec_name,channels,sample_rate:format=duration",
                    "-of",
                    "json",
                ])
                .arg(&output)
                .output()
                .unwrap();
            assert!(probe.status.success());
            let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            assert_eq!(info["streams"][0]["codec_name"], expected_codec);
            assert_eq!(info["streams"][0]["channels"], channels);
            if selected_codec == "libvorbis" {
                assert_eq!(
                    info["streams"][0]["sample_rate"],
                    vorbis_sample_rate(sample_rate).to_string()
                );
            }
            let duration: f64 = info["format"]["duration"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            assert!((duration - 10.0).abs() < 0.2, "duration was {duration}");
        }
    }

    #[test]
    fn audio_quality_and_target_encoder_compatibility_matrix() {
        let tool = |name: &str| crate::core::tool_bundle::resolve_tool_path(name).unwrap();
        struct Work(PathBuf);
        impl Drop for Work {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let work = Work(std::env::temp_dir().join(format!("compresso-audio-matrix-{}", nanoid!())));
        std::fs::create_dir_all(&work.0).unwrap();
        let mut failures = Vec::new();
        let mut cases = 0;
        for (format, codec, encoded_codec, lossy) in [
            ("mp3", "libmp3lame", "mp3", true),
            ("m4a", "aac", "aac", true),
            ("ogg", "libvorbis", "vorbis", true),
            ("opus", "libopus", "opus", true),
            ("ogg", "libopus", "opus", true),
            ("wav", "pcm_s16le", "pcm_s16le", false),
            ("flac", "flac", "flac", false),
            ("m4a", "alac", "alac", false),
            ("ogg", "flac", "flac", false),
        ] {
            for rate in [8000, 22050, 44100, 48000, 192000] {
                for (channels, layout) in [(1, "mono"), (2, "stereo"), (6, "5.1")] {
                    for target in [false, true] {
                        if target && !lossy {
                            continue;
                        }
                        for bitrate in [64, 128, 256, 320] {
                            cases += 1;
                            let output = work.0.join(format!("audio.{format}"));
                            let input = format!("anullsrc=r={rate}:cl={layout}");
                            let mut args: Vec<String> = [
                                "-v",
                                "error",
                                "-y",
                                "-f",
                                "lavfi",
                                "-i",
                                input.as_str(),
                                "-t",
                                "0.15",
                            ]
                            .into_iter()
                            .map(String::from)
                            .collect();
                            args.extend(audio_output_encoding_args(
                                codec,
                                rate,
                                channels,
                                Some(bitrate),
                                target,
                            ));
                            let result = std::process::Command::new(tool("ffmpeg"))
                                .args(args)
                                .arg(&output)
                                .output()
                                .unwrap();
                            let label = format!("{format}/{codec}, {rate} Hz, {channels} channels, {bitrate} kbps, target={target}");
                            if !result.status.success() {
                                failures.push(format!(
                                    "{label}: {}",
                                    String::from_utf8_lossy(&result.stderr)
                                ));
                                continue;
                            }
                            let probe = std::process::Command::new(tool("ffprobe"))
                                .args([
                                    "-v",
                                    "error",
                                    "-show_entries",
                                    "stream=codec_name,channels",
                                    "-of",
                                    "json",
                                ])
                                .arg(&output)
                                .output()
                                .unwrap();
                            let info: serde_json::Value =
                                serde_json::from_slice(&probe.stdout).unwrap();
                            assert_eq!(info["streams"][0]["codec_name"], encoded_codec, "{label}");
                            let expected_channels = if codec == "libmp3lame" {
                                channels.min(2)
                            } else {
                                channels
                            };
                            assert_eq!(
                                info["streams"][0]["channels"], expected_channels,
                                "{label}"
                            );
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} failures in {cases} cases:\n{}",
            failures.len(),
            failures.join("\n")
        );
        eprintln!("Validated {cases} quality/target encoder combinations.");
    }

    #[test]
    fn target_encoders_stay_inside_selected_containers() {
        for (format, codec) in [
            ("mp3", "libmp3lame"),
            ("m4a", "aac"),
            ("ogg", "libvorbis"),
            ("opus", "libopus"),
        ] {
            assert_eq!(audio_output_codec(format, None), codec);
        }
        assert_eq!(audio_target_encoder_args("libmp3lame"), ["-abr", "1"]);
        assert_eq!(
            audio_target_encoder_args("libopus"),
            ["-vbr", "constrained"]
        );
    }
}

#[cfg(test)]
mod clip_tests {
    use super::*;

    #[test]
    fn splits_into_equal_clips() {
        assert_eq!(
            clip_ranges(300.0, 60.0),
            vec![
                (0.0, 60.0),
                (60.0, 120.0),
                (120.0, 180.0),
                (180.0, 240.0),
                (240.0, 300.0),
            ]
        );
    }

    #[test]
    fn last_clip_keeps_the_remainder() {
        assert_eq!(
            clip_ranges(125.0, 60.0),
            vec![(0.0, 60.0), (60.0, 120.0), (120.0, 125.0)]
        );
    }

    #[test]
    fn tiny_remainder_after_one_clip_is_kept_so_the_video_is_split() {
        assert_eq!(
            clip_ranges(60.5, 60.0),
            vec![(0.0, 60.0), (60.0, 60.5)]
        );
    }

    #[test]
    fn tiny_container_timing_remainder_joins_the_last_clip() {
        assert_eq!(
            clip_ranges(300.04, 60.0),
            vec![
                (0.0, 60.0),
                (60.0, 120.0),
                (120.0, 180.0),
                (180.0, 240.0),
                (240.0, 300.04),
            ]
        );
    }

    #[test]
    fn no_clips_when_the_length_covers_the_video() {
        assert!(clip_ranges(120.0, 180.0).is_empty());
        assert!(clip_ranges(120.0, 120.0).is_empty());
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn ignores_zero_and_header_bytes_until_payload_writes() {
        let mut tracker = FfmpegProgressTracker::default();
        assert_eq!(tracker.feed_line("total_size=0\n"), None);
        assert_eq!(tracker.feed_line("out_time=N/A\n"), None);
        assert_eq!(tracker.feed_line("total_size=48\n"), None);
        assert_eq!(tracker.feed_line("out_time=00:00:00.458333\n"), None);
        assert_eq!(tracker.feed_line("total_size=1024\n"), None);
        assert_eq!(
            tracker.feed_line("out_time=00:00:00.458333\n").as_deref(),
            Some("00:00:00.458333")
        );
    }

    #[test]
    fn handles_cr_and_crlf_and_unknown_total_size() {
        let mut tracker = FfmpegProgressTracker::default();
        assert_eq!(tracker.feed_line("out_time=-00:00:00.000000\r"), None);
        assert_eq!(tracker.feed_line("out_time=00:00:00.000000\r"), None);
        assert_eq!(tracker.feed_line("total_size=N/A\r\n"), None);
        assert_eq!(
            tracker.feed_line("out_time=00:00:01.920000\r").as_deref(),
            Some("00:00:01.920000")
        );
    }

    #[test]
    fn two_pass_tracker_splits_progress_across_analysis_and_encode() {
        let mut pass1 = FfmpegProgressTracker::with_pass(0.5, 0.0, false);
        assert_eq!(pass1.feed_line("total_size=0\n"), None);
        assert_eq!(
            pass1.feed_line("out_time=00:00:10.000000\n").as_deref(),
            Some("00:00:05.000000")
        );

        let mut pass2 = FfmpegProgressTracker::with_pass(0.5, 5.0, true);
        assert_eq!(pass2.feed_line("total_size=4096\n"), None);
        assert_eq!(
            pass2.feed_line("out_time=00:00:10.000000\n").as_deref(),
            Some("00:00:10.000000")
        );
    }
}

pub(crate) struct TempWatermarkGuard(Option<PathBuf>);

impl Drop for TempWatermarkGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            std::fs::remove_file(path).ok();
        }
    }
}

fn hash01_expr(step_expr: &str, factor: f64) -> String {
    format!(
        "abs(sin(({step_expr}+1)*{factor:.4})*43758.5453)-floor(abs(sin(({step_expr}+1)*{factor:.4})*43758.5453))"
    )
}

/// Returns `(rx_expr, ry_expr)` in `[0, 1]` cycling across disjoint screen regions
/// (Diagonal A -> Diagonal B -> Center) so consecutive jumps are never near each other.
fn separated_jump_exprs(step_expr: &str, seed: f64, start_from_center: bool) -> (String, String) {
    let seed_int = seed.abs().floor() as i64;
    let group = if start_from_center {
        format!("mod({step_expr}-1,3)")
    } else {
        format!("mod({step_expr}+{seed_int},3)")
    };
    let pick_hash = hash01_expr(step_expr, 31.415 + seed * 1.73);
    let pick = format!("gte(({pick_hash}),0.5)");
    let ux = hash01_expr(step_expr, 12.9898 + seed * 1.37);
    let uy = hash01_expr(step_expr, 78.233 + seed * 2.91);

    let rx_body = format!(
        "if(eq({group},0),if({pick},0.72,0)+0.28*({ux}),if(eq({group},1),if({pick},0,0.72)+0.28*({ux}),0.42+0.16*({ux})))"
    );
    let ry_body = format!(
        "if(eq({group},0),if({pick},0.72,0)+0.28*({uy}),if(eq({group},1),if({pick},0.72,0)+0.28*({uy}),0.42+0.16*({uy})))"
    );
    if start_from_center {
        (
            format!("if(eq({step_expr},0),0.5,{rx_body})"),
            format!("if(eq({step_expr},0),0.5,{ry_body})"),
        )
    } else {
        (rx_body, ry_body)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatermarkOverlayFormat {
    Yuv420,
    Yuv420p10,
    Rgb,
}

/// Maps source-video watermark time ranges through active trim segments, input sub-range
/// sampling, and playback speed into an FFmpeg `overlay` `enable` expression evaluated on
/// output video timestamps (`t`). Returns `None` when the watermark stays visible throughout.
pub fn resolve_watermark_enable_expr(
    time_ranges: Option<&[VideoTrimSegment]>,
    trim_segments: Option<&[VideoTrimSegment]>,
    input_range: Option<(f64, f64)>,
    speed: Option<f32>,
) -> Option<String> {
    let raw_ranges = time_ranges.filter(|ranges| !ranges.is_empty())?;
    let mut wm_intervals: Vec<(f64, f64)> = raw_ranges
        .iter()
        .filter(|r| r.start.is_finite() && r.end.is_finite())
        .map(|r| (r.start.max(0.0), r.end.max(0.0)))
        .filter(|(s, e)| *e > *s + 1e-4)
        .collect();
    if wm_intervals.is_empty() {
        return Some(String::from("0"));
    }

    wm_intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged_wm: Vec<(f64, f64)> = Vec::with_capacity(wm_intervals.len());
    for (s, e) in wm_intervals {
        if let Some(last) = merged_wm.last_mut() {
            if s <= last.1 + 1e-4 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged_wm.push((s, e));
    }

    let speed_factor = speed
        .filter(|s| s.is_finite() && *s > 0.0)
        .map(|s| s.clamp(0.25, 4.0) as f64)
        .unwrap_or(1.0);

    let mut output_windows: Vec<(f64, f64)> = if let Some((sample_start, sample_len)) = input_range {
        let seg_start = sample_start.max(0.0);
        let seg_end = seg_start + sample_len.max(0.0);
        if seg_end <= seg_start + 1e-4 {
            Vec::new()
        } else {
            merged_wm
                .iter()
                .filter_map(|&(ws, we)| {
                    let os = ws.max(seg_start);
                    let oe = we.min(seg_end);
                    (oe > os + 1e-4)
                        .then_some(((os - seg_start) / speed_factor, (oe - seg_start) / speed_factor))
                })
                .collect()
        }
    } else if let Some(trims) = trim_segments.filter(|t| !t.is_empty()) {
        let mut windows = Vec::new();
        let mut out_offset = 0.0_f64;
        for seg in trims {
            let seg_start = seg.start.max(0.0);
            let seg_end = seg.end.max(seg_start);
            if seg_end <= seg_start + 1e-4 {
                continue;
            }
            for &(ws, we) in &merged_wm {
                let os = ws.max(seg_start);
                let oe = we.min(seg_end);
                if oe > os + 1e-4 {
                    windows.push((
                        (out_offset + (os - seg_start)) / speed_factor,
                        (out_offset + (oe - seg_start)) / speed_factor,
                    ));
                }
            }
            out_offset += seg_end - seg_start;
        }
        windows
    } else {
        merged_wm
            .into_iter()
            .map(|(s, e)| (s / speed_factor, e / speed_factor))
            .collect()
    };

    if output_windows.is_empty() {
        return Some(String::from("0"));
    }

    let mut merged_output: Vec<(f64, f64)> = Vec::with_capacity(output_windows.len());
    for (s, e) in output_windows.drain(..) {
        if let Some(last) = merged_output.last_mut() {
            if (s - last.1).abs() <= 1e-4 || (s >= last.0 && s <= last.1 + 1e-4) {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged_output.push((s, e));
    }

    Some(
        merged_output
            .into_iter()
            .map(|(s, e)| format!("between(t,{s:.3},{e:.3})"))
            .collect::<Vec<_>>()
            .join("+"),
    )
}

/// Overlays a watermark image onto `base_label` and outputs to `out_label`.
/// Saturation (`0..=200`, `100` unchanged) and opacity (`0..=100`) preserve alpha.
pub fn build_watermark_filter(
    wm_input_idx: usize,
    base_label: &str,
    out_label: &str,
    watermark: &VideoWatermarkConfig,
    overlay_format: WatermarkOverlayFormat,
    is_looping_wm: bool,
    time_enable_expr: Option<&str>,
) -> String {
    let x = if watermark.x.is_finite() {
        watermark.x.clamp(0.0, 1.0)
    } else {
        0.05
    };
    let y = if watermark.y.is_finite() {
        watermark.y.clamp(0.0, 1.0)
    } else {
        0.05
    };
    let width = if watermark.width.is_finite() {
        watermark.width.clamp(0.02, 1.0)
    } else {
        0.2
    };
    let opacity = if watermark.opacity.is_finite() {
        (watermark.opacity / 100.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let saturation = if watermark.saturation.is_finite() {
        (watermark.saturation / 100.0).clamp(0.0, 2.0)
    } else {
        1.0
    };

    let mut wm_chain = vec!["format=rgba".to_string()];
    if (saturation - 1.0).abs() > 0.001 {
        wm_chain.push(format!("hue=s={saturation:.4}"));
    }
    if opacity < 0.999 {
        wm_chain.push(format!("colorchannelmixer=aa={opacity:.4}"));
    }
    let overlay_format = match overlay_format {
        WatermarkOverlayFormat::Yuv420 => "",
        WatermarkOverlayFormat::Yuv420p10 => ":format=yuv420p10",
        WatermarkOverlayFormat::Rgb => ":format=rgb",
    };
    let shortest_arg = if is_looping_wm { ":shortest=1" } else { "" };

    let time_enable_arg = match time_enable_expr {
        Some(expr) => format!(":enable='{expr}'"),
        None => String::new(),
    };

    let (bx, by, bw, bh) = if watermark.is_dynamic {
        if let Some(ref b) = watermark.dynamic_bounds {
            let bx = if b.x.is_finite() { b.x.clamp(0.0, 0.9) } else { 0.0 };
            let by = if b.y.is_finite() { b.y.clamp(0.0, 0.9) } else { 0.0 };
            let bw = if b.width.is_finite() {
                b.width.clamp(0.1, 1.0 - bx)
            } else {
                1.0 - bx
            };
            let bh = if b.height.is_finite() {
                b.height.clamp(0.1, 1.0 - by)
            } else {
                1.0 - by
            };
            (bx, by, bw, bh)
        } else {
            (0.0, 0.0, 1.0, 1.0)
        }
    } else {
        (0.0, 0.0, 1.0, 1.0)
    };
    let is_custom_bounds = bx > 0.0 || by > 0.0 || bw < 1.0 || bh < 1.0;

    let overlay_args = if watermark.is_dynamic {
        let interval = watermark
            .dynamic_interval
            .filter(|v| v.is_finite())
            .unwrap_or(3.0)
            .clamp(1.0, 30.0);
        let speed = watermark
            .dynamic_speed
            .filter(|v| v.is_finite())
            .unwrap_or(1.0)
            .clamp(0.2, 5.0);
        let seed = watermark
            .dynamic_seed
            .filter(|v| v.is_finite())
            .unwrap_or(1.0);
        let mode = watermark.dynamic_mode.as_deref().unwrap_or("randomJump");
        let start_from_center = watermark.dynamic_start_from_center;
        let step_expr = format!("floor(t/{interval:.4})");

        let (rx, ry, enable_arg) = match mode {
            "bounce" => {
                let px = 8.0 / speed;
                let py = 5.3 / speed;
                let seed_int = seed.abs().floor() as i64;
                let ox = if start_from_center {
                    if seed_int % 2 == 0 { 0.25 } else { 0.75 }
                } else {
                    (seed * 0.173).abs().fract()
                };
                let oy = if start_from_center {
                    if (seed_int / 2) % 2 == 0 { 0.25 } else { 0.75 }
                } else {
                    (seed * 0.317).abs().fract()
                };
                let rx = format!(
                    "abs(2*((t/{px:.6}+{ox:.6})-floor((t/{px:.6}+{ox:.6})+0.5)))"
                );
                let ry = format!(
                    "abs(2*((t/{py:.6}+{oy:.6})-floor((t/{py:.6}+{oy:.6})+0.5)))"
                );
                (rx, ry, time_enable_arg.clone())
            }
            "cornerHop" => {
                let col_hash = hash01_expr(&step_expr, 39.346 + seed * 1.93);
                let col = format!("floor(({col_hash})*3)");
                let seed_int = seed.abs().floor() as i64;
                let is_bottom = format!("eq(mod({step_expr}+{seed_int},2),1)");
                let rx_hop = format!("if(eq({col},0),0.04,if(eq({col},1),0.5,0.96))");
                let ry_hop = format!("if({is_bottom},0.96,0.04)");
                let (rx, ry) = if start_from_center {
                    (
                        format!("if(eq({step_expr},0),0.5,{rx_hop})"),
                        format!("if(eq({step_expr},0),0.5,{ry_hop})"),
                    )
                } else {
                    (rx_hop, ry_hop)
                };
                (rx, ry, time_enable_arg.clone())
            }
            "pulse" => {
                let (rx, ry) = separated_jump_exprs(&step_expr, seed, start_from_center);
                let start_hash = hash01_expr(&step_expr, 51.17 + seed * 3.13);
                let start_frac = format!("if(eq({step_expr},0),0,0.55*({start_hash}))");
                let cycle_frac = format!("mod(t,{interval:.4})/{interval:.4}");
                let pulse_expr = format!("between({cycle_frac},{start_frac},{start_frac}+0.35)");
                let combined_enable = match time_enable_expr {
                    Some("0") => String::from(":enable='0'"),
                    Some(window_expr) => format!(":enable='({window_expr})*{pulse_expr}'"),
                    None => format!(":enable='{pulse_expr}'"),
                };
                (rx, ry, combined_enable)
            }
            _ => {
                let (rx, ry) = separated_jump_exprs(&step_expr, seed, start_from_center);
                (rx, ry, time_enable_arg.clone())
            }
        };

        if is_custom_bounds {
            format!(
                "x='round(W*{bx:.6}+max(0,W*{bw:.6}-w)*({rx}))':y='round(H*{by:.6}+max(0,H*{bh:.6}-h)*({ry}))'{enable_arg}{shortest_arg}{overlay_format}"
            )
        } else {
            format!(
                "x='round(max(0,W-w)*({rx}))':y='round(max(0,H-h)*({ry}))'{enable_arg}{shortest_arg}{overlay_format}"
            )
        }
    } else {
        format!(
            "x='min(max(0,round(W*{x:.6})),max(0,W-w))':y='min(max(0,round(H*{y:.6})),max(0,H-h))'{time_enable_arg}{shortest_arg}{overlay_format}"
        )
    };

    let scale_w_expr = if is_custom_bounds {
        format!("max(1,trunc(min(rw*{width:.6},min(rw*{bw:.6},rh*{bh:.6}*iw/ih))))")
    } else {
        format!("max(1,trunc(min(rw*{width:.6},rh*iw/ih)))")
    };

    format!(
        "[{wm_input_idx}:v:0]{wm_filters}[wm_fx];\
         [{base_label}]split[wm_base][wm_ref];\
         [wm_fx][wm_ref]scale=w='{scale_w_expr}':h=-1:flags=lanczos[wm_scaled];\
         [wm_base][wm_scaled]overlay={overlay_args}[{out_label}]",
        wm_filters = wm_chain.join(",")
    )
}

#[cfg(test)]
mod watermark_filter_tests {
    use super::*;

    fn base_cfg() -> VideoWatermarkConfig {
        VideoWatermarkConfig {
            image_path: "logo.png".into(),
            x: 0.75,
            y: 0.8,
            width: 0.2,
            opacity: 50.0,
            saturation: 0.0,
            is_dynamic: false,
            dynamic_mode: None,
            dynamic_interval: None,
            dynamic_speed: None,
            dynamic_seed: None,
            dynamic_start_from_center: false,
            time_ranges: None,
            dynamic_bounds: None,
        }
    }

    #[test]
    fn quality_to_crf_gives_watermarked_encodes_headroom() {
        // Unchanged mapping without a watermark.
        assert_eq!(quality_to_crf(50, false), 30);
        assert_eq!(quality_to_crf(100, false), 24);
        assert_eq!(quality_to_crf(0, false), 36);
        assert_eq!(quality_to_crf(101, false), 28);
        // Watermarked: -6, floored at 18.
        assert_eq!(quality_to_crf(50, true), 24);
        assert_eq!(quality_to_crf(100, true), 18);
        assert_eq!(quality_to_crf(0, true), 30);
        assert_eq!(quality_to_crf(101, true), 22);
    }

    #[test]
    fn builds_watermark_filter_with_grayscale_and_opacity() {
        let cfg = base_cfg();
        let filter = build_watermark_filter(
            1,
            "prewm",
            "outv",
            &cfg,
            WatermarkOverlayFormat::Yuv420,
            false,
            None,
        );
        assert!(filter.contains("[1:v:0]format=rgba,hue=s=0.0000,colorchannelmixer=aa=0.5000[wm_fx]"));
        assert!(filter.contains(
            "scale=w='max(1,trunc(min(rw*0.200000,rh*iw/ih)))':h=-1:flags=lanczos[wm_scaled]"
        ));
        assert!(filter.contains(
            "overlay=x='min(max(0,round(W*0.750000)),max(0,W-w))':y='min(max(0,round(H*0.800000)),max(0,H-h))'[outv]"
        ));
    }

    #[test]
    fn builds_hdr_watermark_filter_without_redundant_filters() {
        let mut cfg = base_cfg();
        cfg.x = 0.1;
        cfg.y = 0.2;
        cfg.width = 0.3;
        cfg.opacity = 100.0;
        cfg.saturation = 100.0;
        let filter = build_watermark_filter(
            2,
            "prewm",
            "outv",
            &cfg,
            WatermarkOverlayFormat::Yuv420p10,
            false,
            None,
        );
        assert!(filter.contains("[2:v:0]format=rgba[wm_fx]"));
        assert!(filter.contains(":format=yuv420p10[outv]"));
    }

    #[test]
    fn builds_rgb_watermark_filter_for_images() {
        let cfg = base_cfg();
        let filter = build_watermark_filter(
            1,
            "0:v:0",
            "outv",
            &cfg,
            WatermarkOverlayFormat::Rgb,
            false,
            None,
        );
        assert!(filter.contains(":format=rgb[outv]"));
    }

    #[test]
    fn builds_all_four_dynamic_watermark_modes() {
        for mode in ["randomJump", "bounce", "cornerHop", "pulse"] {
            let mut cfg = base_cfg();
            cfg.is_dynamic = true;
            cfg.dynamic_mode = Some(mode.to_string());
            cfg.dynamic_interval = Some(4.0);
            cfg.dynamic_speed = Some(1.5);
            cfg.dynamic_seed = Some(3.0);
            let filter = build_watermark_filter(
                1,
                "prewm",
                "outv",
                &cfg,
                WatermarkOverlayFormat::Yuv420,
                true,
                None,
            );
            assert!(filter.contains("overlay=x='round(max(0,W-w)*"));
            assert!(filter.contains(":y='round(max(0,H-h)*"));
            assert!(filter.contains("rh*iw/ih"));
            assert!(filter.contains(":shortest=1"));
            if mode == "pulse" {
                assert!(filter.contains(":enable='between("));
            }
        }
    }

    #[test]
    fn builds_start_from_center_dynamic_watermark_modes() {
        for mode in ["randomJump", "bounce", "cornerHop", "pulse"] {
            let mut cfg = base_cfg();
            cfg.is_dynamic = true;
            cfg.dynamic_mode = Some(mode.to_string());
            cfg.dynamic_start_from_center = true;
            let filter = build_watermark_filter(
                1,
                "prewm",
                "outv",
                &cfg,
                WatermarkOverlayFormat::Yuv420,
                false,
                None,
            );
            if mode == "bounce" {
                assert!(filter.contains("+0.750000") || filter.contains("+0.250000"));
            } else {
                assert!(filter.contains("if(eq(floor(t/3.0000),0),0.5,"));
            }
        }
    }

    #[test]
    fn resolves_watermark_enable_expr_across_trims_and_speed() {
        let ranges = vec![
            VideoTrimSegment { start: 2.0, end: 8.0 },
            VideoTrimSegment { start: 20.0, end: 26.0 },
        ];
        let trims = vec![
            VideoTrimSegment { start: 5.0, end: 10.0 },
            VideoTrimSegment { start: 18.0, end: 24.0 },
        ];
        // [5..10] overlaps [2..8] on [5..8] -> output [0..3]; at 2x speed -> [0..1.5]
        // [18..24] overlaps [20..26] on [20..24] -> output offset 5 + [2..6] = [7..11]; at 2x -> [3.5..5.5]
        let expr = resolve_watermark_enable_expr(Some(&ranges), Some(&trims), None, Some(2.0));
        assert_eq!(
            expr.as_deref(),
            Some("between(t,0.000,1.500)+between(t,3.500,5.500)")
        );

        let cut_out_trims = vec![VideoTrimSegment { start: 10.0, end: 15.0 }];
        assert_eq!(
            resolve_watermark_enable_expr(Some(&ranges), Some(&cut_out_trims), None, None)
                .as_deref(),
            Some("0")
        );

        let mut pulse_cfg = base_cfg();
        pulse_cfg.is_dynamic = true;
        pulse_cfg.dynamic_mode = Some(String::from("pulse"));
        let pulse_filter = build_watermark_filter(
            1,
            "prewm",
            "outv",
            &pulse_cfg,
            WatermarkOverlayFormat::Yuv420,
            false,
            expr.as_deref(),
        );
        assert!(pulse_filter.contains(
            ":enable='(between(t,0.000,1.500)+between(t,3.500,5.500))*between("
        ));
    }

    #[test]
    fn constrains_dynamic_watermark_within_dynamic_bounds() {
        let mut cfg = base_cfg();
        cfg.is_dynamic = true;
        cfg.dynamic_mode = Some(String::from("bounce"));
        cfg.dynamic_bounds = Some(crate::core::domain::WatermarkBounds {
            x: 0.1,
            y: 0.25,
            width: 0.8,
            height: 0.5,
        });
        let filter = build_watermark_filter(
            1,
            "prewm",
            "outv",
            &cfg,
            WatermarkOverlayFormat::Yuv420,
            false,
            None,
        );
        assert!(filter.contains("min(rw*0.200000,min(rw*0.800000,rh*0.500000*iw/ih))"));
        assert!(filter.contains("overlay=x='round(W*0.100000+max(0,W*0.800000-w)*("));
        assert!(filter.contains(":y='round(H*0.250000+max(0,H*0.500000-h)*("));
    }
}

#[cfg(test)]
mod voice_denoise_tests {
    use super::*;

    fn voice_audio() -> AudioConfig {
        AudioConfig {
            volume: 100,
            denoise_voice: Some(true),
            audio_channel_config: None,
            bitrate: None,
            audio_codec: None,
            selected_audio_tracks: None,
            external_audio_paths: None,
        }
    }

    #[tokio::test]
    async fn cancels_real_voice_jobs_at_each_stage_and_removes_partial_files() {
        use crate::core::host::trigger_cancel;
        use crate::core::tools::{tool_command, BundledTool};
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("recording.wav");
        assert!(tool_command(BundledTool::Ffmpeg)
            .unwrap()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=220:duration=4"
            ])
            .arg(&input)
            .status()
            .unwrap()
            .success());
        let mut encoder = FFMPEG::new_plain().unwrap();
        encoder.assets_dir = dir.path().to_owned();
        let app = AppHandle::new();
        // Audio-only progress spans 0..7.5% decode, 7.5..75% inference, then encoding.
        for (threshold, upper, by_batch) in
            [(0., 0.075, true), (0.2, 0.75, false), (0.75, 1., true)]
        {
            let id = nanoid!();
            let batch = nanoid!();
            let watched = id.clone();
            let cancel = if by_batch { batch.clone() } else { id.clone() };
            let events = Arc::new(std::sync::Mutex::new(Vec::new()));
            let copy = events.clone();
            let listener = app.listen_any(
                CustomEvents::VideoCompressionProgress.as_ref(),
                move |evt| {
                    let progress: VideoCompressionProgress =
                        serde_json::from_str(evt.payload()).unwrap();
                    if progress.video_id != watched {
                        return;
                    }
                    let fraction =
                        parse_ffmpeg_duration_secs(&progress.current_duration).unwrap() / 4.;
                    copy.lock().unwrap().push(fraction);
                    if fraction > threshold {
                        trigger_cancel(std::slice::from_ref(&cancel));
                    }
                },
            );
            let result = encoder
                .compress_video(
                    input.to_str().unwrap(),
                    "mp3",
                    Some("ironclad"),
                    &id,
                    Some(&batch),
                    &voice_audio(),
                    50,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(true),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await;
            app.unlisten(listener);
            let values = events.lock().unwrap();
            assert_eq!(result.err().as_deref(), Some("CANCELLED"), "{values:?}");
            assert!(values.windows(2).all(|v| v[0] < v[1]), "{values:?}");
            assert!(
                values.last().is_some_and(|v| *v > threshold && *v <= upper),
                "{values:?}"
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[tokio::test]
    async fn reordered_speech_markers_stay_aligned_at_slow_and_fast_speeds() {
        use crate::core::tools::{tool_command, BundledTool};
        let dir = tempfile::tempdir().unwrap();
        let marker = |name: &str, center: f32| {
            let path = dir.path().join(name);
            let mut samples = Vec::new();
            for i in 0..(16000 * 4) {
                let t = i as f32 / 16000.;
                let phase = std::f32::consts::TAU * (135. * t + 4. * (9. * t).sin());
                let voice: f32 = (1..=10).map(|n| (phase * n as f32).sin() / n as f32).sum();
                let sample = voice * 0.4 * (-((t - center) / 0.08).powi(2)).exp();
                samples.extend_from_slice(&sample.to_le_bytes());
            }
            let mut result = tool_command(BundledTool::Ffmpeg).unwrap();
            result
                .args([
                    "-v", "error", "-f", "f32le", "-ar", "16000", "-ac", "1", "-i",
                ])
                .arg(&path)
                .arg(path.with_extension("wav"));
            std::fs::write(&path, samples).unwrap();
            assert!(result.status().unwrap().success());
            path.with_extension("wav")
        };
        let first = marker("first.pcm", 0.5);
        let second = marker("second.pcm", 2.4);
        let extra = marker("extra.pcm", 1.65);
        let source = dir.path().join("markers.mkv");
        assert!(tool_command(BundledTool::Ffmpeg)
            .unwrap()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x120:r=30:d=4",
                "-i"
            ])
            .arg(first)
            .arg("-i")
            .arg(second)
            .args([
                "-map",
                "0:V:0",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-c:a",
                "pcm_s16le"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success());
        let audio = AudioConfig {
            selected_audio_tracks: Some(vec![1, 0]),
            external_audio_paths: Some(vec![extra.display().to_string()]),
            ..voice_audio()
        };
        let trim = vec![
            VideoTrimSegment {
                start: 0.2,
                end: 1.2,
            },
            VideoTrimSegment { start: 2., end: 3. },
        ];
        let mut encoder = FFMPEG::new_plain()
            .unwrap()
            .with_hardware_acceleration(Some(false));
        encoder.assets_dir = dir.path().to_owned();
        for speed in [0.8, 1.25] {
            let out = encoder
                .compress_video(
                    source.to_str().unwrap(),
                    "mp4",
                    Some("ironclad"),
                    &nanoid!(),
                    None,
                    &audio,
                    50,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(true),
                    None,
                    None,
                    Some(&trim),
                    None,
                    Some(speed),
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();
            let probe = tool_command(BundledTool::Ffprobe)
                .unwrap()
                .args([
                    "-v",
                    "error",
                    "-of",
                    "json",
                    "-show_entries",
                    "stream=start_time,duration",
                ])
                .arg(&out.file_path)
                .output()
                .unwrap();
            let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let streams = info["streams"].as_array().unwrap();
            assert_eq!(streams.len(), 4, "{info}");
            for stream in streams {
                let duration = stream["duration"].as_str().unwrap().parse::<f32>().unwrap();
                assert!((duration - 2. / speed).abs() < 0.1, "{info}");
                let start = stream["start_time"]
                    .as_str()
                    .unwrap()
                    .parse::<f32>()
                    .unwrap();
                assert!(start.abs() < 0.04, "{info}");
            }
            for (index, marker) in [1.4, 0.3, 1.65].iter().enumerate() {
                let raw = tool_command(BundledTool::Ffmpeg)
                    .unwrap()
                    .args([
                        "-v",
                        "error",
                        "-i",
                        &out.file_path,
                        "-map",
                        &format!("0:a:{index}"),
                        "-ar",
                        "16000",
                        "-ac",
                        "1",
                        "-f",
                        "f32le",
                        "-",
                    ])
                    .output()
                    .unwrap();
                assert!(raw.status.success());
                let (mut total, mut moment) = (0., 0.);
                for (n, chunk) in raw.stdout.as_chunks::<4>().0.iter().enumerate() {
                    let power = f32::from_le_bytes(*chunk).powi(2);
                    total += power;
                    moment += power * n as f32;
                }
                let actual = moment / total / 16000.;
                let expected = marker / speed;
                assert!(
                    (actual - expected).abs() < 0.055,
                    "track {index}, speed {speed}, expected {expected}, got {actual}"
                );
            }
        }
    }

    #[tokio::test]
    async fn audio_quality_controls_encoded_bitrate_with_and_without_denoising() {
        use crate::core::tools::{tool_command, BundledTool};
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.wav");
        let source = tool_command(BundledTool::Ffmpeg)
            .unwrap()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
            ])
            .arg(&input)
            .output()
            .unwrap();
        assert!(source.status.success());
        let mut encoder = FFMPEG::new_plain().unwrap();
        encoder.assets_dir = dir.path().to_path_buf();
        for denoise_voice in [None, Some(true)] {
            let mut cases = vec![(20, None, 64), (50, None, 128), (80, Some(96), 96)];
            // 16 kHz MP3 has a lower bitrate ceiling than 44.1 kHz MP3.
            if denoise_voice.is_none() {
                cases.extend([(40, None, 96), (80, None, 192), (100, None, 256)]);
            }
            for (quality, bitrate, expected) in cases {
                let audio = AudioConfig {
                    volume: 100,
                    denoise_voice,
                    audio_channel_config: None,
                    bitrate,
                    audio_codec: None,
                    selected_audio_tracks: None,
                    external_audio_paths: None,
                };
                let out = encoder
                    .compress_video(
                        input.to_str().unwrap(),
                        "mp3",
                        Some("ironclad"),
                        &nanoid!(),
                        None,
                        &audio,
                        quality,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(true),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                    .unwrap();
                let probe = tool_command(BundledTool::Ffprobe)
                    .unwrap()
                    .args([
                        "-v",
                        "error",
                        "-select_streams",
                        "a:0",
                        "-of",
                        "json",
                        "-show_entries",
                        "stream=bit_rate,sample_rate",
                    ])
                    .arg(&out.file_path)
                    .output()
                    .unwrap();
                let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
                let stream = &data["streams"][0];
                assert_eq!(stream["bit_rate"], (expected * 1000).to_string(), "{data}");
                assert_eq!(
                    stream["sample_rate"],
                    if denoise_voice.is_some() {
                        "16000"
                    } else {
                        "44100"
                    }
                );
            }
        }
    }

    #[tokio::test]
    async fn voice_denoise_encodes_audio_extraction_and_video_tracks() {
        use crate::core::tools::{tool_command, BundledTool};
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.mp4");
        let attached = dir.path().join("mic.wav");
        let make = |args: &[&str], path: &Path| {
            let result = tool_command(BundledTool::Ffmpeg)
                .unwrap()
                .args(["-v", "error"])
                .args(args)
                .arg(path)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x120:d=2",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=r=48000:d=2:seed=73",
                "-map",
                "0:V:0",
                "-map",
                "1:a",
                "-map",
                "1:a",
                "-ac",
                "2",
            ],
            &source,
        );
        make(
            &["-f", "lavfi", "-i", "sine=frequency=440:duration=2"],
            &attached,
        );
        let trim = vec![
            VideoTrimSegment {
                start: 0.1,
                end: 0.7,
            },
            VideoTrimSegment {
                start: 1.0,
                end: 1.6,
            },
        ];
        for (input, ext, tracks) in [
            (&attached, "m4a", 1),
            (&source, "m4a", 1),
            (&source, "mp4", 3),
        ] {
            let audio = AudioConfig {
                volume: 90,
                denoise_voice: Some(true),
                audio_channel_config: None,
                bitrate: None,
                audio_codec: None,
                selected_audio_tracks: (input == &source).then(|| vec![1, 0]),
                external_audio_paths: (ext == "mp4").then(|| vec![attached.display().to_string()]),
            };
            let mut encoder = FFMPEG::new_plain()
                .unwrap()
                .with_hardware_acceleration(Some(false));
            encoder.assets_dir = dir.path().to_path_buf();
            let out = encoder
                .compress_video(
                    input.to_str().unwrap(),
                    ext,
                    None,
                    &nanoid!(),
                    None,
                    &audio,
                    50,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(true),
                    None,
                    None,
                    Some(&trim),
                    None,
                    Some(1.2),
                    None,
                    None,
                    None,
                )
                .await
                .unwrap_or_else(|err| panic!("{input:?} to {ext}: {err}"));
            let probe = tool_command(BundledTool::Ffprobe)
                .unwrap()
                .args([
                    "-v",
                    "error",
                    "-of",
                    "json",
                    "-show_entries",
                    "stream=codec_type,sample_rate,channels,duration",
                ])
                .arg(&out.file_path)
                .output()
                .unwrap();
            let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let streams = data["streams"].as_array().unwrap();
            assert_eq!(streams.len(), tracks + usize::from(ext == "mp4"), "{data}");
            let audio: Vec<_> = streams
                .iter()
                .filter(|s| s["codec_type"] == "audio")
                .collect();
            assert_eq!(audio.len(), tracks, "{data}");
            for stream in audio {
                assert_eq!(stream["sample_rate"], "16000", "{data}");
                assert_eq!(stream["channels"], 1, "{data}");
                let duration = stream["duration"].as_str().unwrap().parse::<f64>().unwrap();
                assert!((duration - 1.0).abs() < 0.13, "{data}");
            }
            assert!(!dir
                .path()
                .read_dir()
                .unwrap()
                .any(|e| e.unwrap().path().is_dir()));
        }
    }

    #[test]
    fn builds_internal_denoise_filters_for_trim_and_mono_pan() {
        let trim_single = vec![VideoTrimSegment {
            start: 1.5,
            end: 4.0,
        }];
        assert_eq!(
            build_internal_denoise_filter(1, Some(&trim_single), Some("pan=mono|c0=c1")).as_deref(),
            Some("[0:a:1]atrim=1.5:4,asetpts=PTS-STARTPTS,pan=mono|c0=c1[denoise_in]")
        );

        let trim_multi = vec![
            VideoTrimSegment {
                start: 0.0,
                end: 1.0,
            },
            VideoTrimSegment {
                start: 3.0,
                end: 5.0,
            },
        ];
        assert_eq!(
            build_internal_denoise_filter(0, Some(&trim_multi), None).as_deref(),
            Some("[0:a:0]atrim=0:1,asetpts=PTS-STARTPTS[da0]; [0:a:0]atrim=3:5,asetpts=PTS-STARTPTS[da1]; [da0][da1] concat=n=2:v=0:a=1[denoise_in]")
        );

        assert_eq!(build_internal_denoise_filter(0, None, None), None);
    }

    #[test]
    fn bundled_ffmpeg_reads_f32_denoised_wav_and_transcodes() {
        let samples = 0.05_f32.to_le_bytes().repeat(3200); // 200 ms @ 16 kHz

        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("denoised.wav");
        let m4a_path = dir.path().join("out.m4a");
        let pcm = dir.path().join("input.f32");
        std::fs::write(&pcm, samples).unwrap();
        VoiceProgress::new(
            None,
            "wav-test",
            "wav-batch",
            Arc::default(),
            0.2,
            1.0,
            1,
            true,
        )
        .infer(0, &pcm, &wav_path)
        .unwrap();

        let output = crate::core::tool_bundle::command_plain("ffmpeg")
            .unwrap()
            .args(["-v", "error", "-y", "-i"])
            .arg(&wav_path)
            .args(["-c:a", "aac", "-b:a", "96k"])
            .arg(&m4a_path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "ffmpeg failed reading f32 wav: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(std::fs::metadata(&m4a_path).unwrap().len() > 0);
    }
}

#[cfg(test)]
mod sequence_integration_tests {
    use super::*;
    use crate::core::sequence::{detect_sequences, sequence_config_from_group};
    use crate::core::tools::{tool_command, BundledTool};

    fn silent_audio() -> AudioConfig {
        AudioConfig {
            volume: 0,
            audio_channel_config: None,
            bitrate: None,
            audio_codec: None,
            selected_audio_tracks: None,
            external_audio_paths: None,
            denoise_voice: None,
        }
    }

    fn generate_frames(dir: &Path, names: &[&str], uneven: bool) -> Vec<PathBuf> {
        for (i, name) in names.iter().enumerate() {
            let path = dir.join(name);
            let size = if uneven && i % 2 == 1 { "80x80" } else { "64x64" };
            let color = ["red", "green", "blue", "yellow", "purple", "cyan"][i % 6];
            let status = tool_command(BundledTool::Ffmpeg)
                .unwrap()
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=c={color}:s={size}:d=0.05"),
                    "-frames:v",
                    "1",
                ])
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success(), "generate frame {name}");
        }
        names.iter().map(|name| dir.join(name)).collect()
    }

    fn sequence_for(files: &[PathBuf], fps: f64) -> VideoSequenceConfig {
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 1);
        sequence_config_from_group(&groups[0], fps)
    }

    fn encoder_for(dir: &Path, sequence: Option<&VideoSequenceConfig>) -> FFMPEG {
        let mut encoder = FFMPEG::new_plain()
            .unwrap()
            .with_hardware_acceleration(Some(false))
            .with_sequence(sequence);
        encoder.assets_dir = dir.to_path_buf();
        encoder
    }

    async fn encode(
        dir: &Path,
        first_frame: &Path,
        sequence: &VideoSequenceConfig,
        ext: &str,
        clips: Option<&VideoClipsConfig>,
    ) -> Result<VideoCompressionResult, String> {
        encoder_for(dir, Some(sequence))
            .compress_video(
                first_frame.to_str().unwrap(),
                ext,
                Some("ironclad"),
                "seq-test",
                None,
                &silent_audio(),
                50,
                None,
                None,
                None,
                None,
                None,
                Some(true),
                None,
                None,
                None,
                None,
                None,
                clips,
                None,
                None,
            )
            .await
    }

    #[tokio::test]
    async fn continuous_sequence_encodes_mp4_and_clips() {
        let dir = tempfile::tempdir().unwrap();
        let files = generate_frames(
            dir.path(),
            &[
                "frame_0001.png",
                "frame_0002.png",
                "frame_0003.png",
                "frame_0004.png",
            ],
            false,
        );
        let sequence = sequence_for(&files, 1.0);
        assert_eq!(sequence.input_mode, "sequence");
        assert_eq!(sequence.frame_count, 4);
        let out = encode(dir.path(), &files[0], &sequence, "mp4", None)
            .await
            .expect("encode continuous sequence");
        assert!(Path::new(&out.file_path).is_file());
        assert!(std::fs::metadata(&out.file_path).unwrap().len() > 0);
        assert!(!dir.path().join("seq-test-concat.txt").exists());
        std::fs::remove_file(&out.file_path).ok();

        let clips = VideoClipsConfig {
            duration_seconds: 2.0,
        };
        let split = encode(dir.path(), &files[0], &sequence, "mp4", Some(&clips))
            .await
            .expect("split sequence into clips");
        assert_eq!(split.clips.len(), 2, "4 frames at 1 fps / 2s clips");
        for clip in &split.clips {
            assert!(Path::new(&clip.file_path).is_file());
            std::fs::remove_file(&clip.file_path).ok();
        }
    }

    #[tokio::test]
    async fn gap_and_uneven_width_use_concat_list_and_remove_it() {
        let dir = tempfile::tempdir().unwrap();
        let files = generate_frames(
            dir.path(),
            &["frame_1.png", "frame_2.png", "frame_10.png"],
            true,
        );
        let sequence = sequence_for(&files, 10.0);
        assert_eq!(sequence.input_mode, "concat");
        assert_eq!(sequence.frame_count, 3);
        let out = encode(dir.path(), &files[0], &sequence, "mp4", None)
            .await
            .expect("encode concat sequence");
        assert!(Path::new(&out.file_path).is_file());
        assert!(std::fs::metadata(&out.file_path).unwrap().len() > 0);
        assert!(
            !dir.path().join("seq-test-concat.txt").exists(),
            "concat list must be removed when done"
        );
        std::fs::remove_file(&out.file_path).ok();
    }

    #[tokio::test]
    async fn sequence_exports_gif() {
        let dir = tempfile::tempdir().unwrap();
        let files = generate_frames(
            dir.path(),
            &["frame_0001.png", "frame_0002.png", "frame_0003.png"],
            false,
        );
        let sequence = sequence_for(&files, 10.0);
        let out = encode(dir.path(), &files[0], &sequence, "gif", None)
            .await
            .expect("encode sequence as gif");
        assert!(out.file_path.ends_with(".gif"));
        assert!(Path::new(&out.file_path).is_file());
        assert!(std::fs::metadata(&out.file_path).unwrap().len() > 0);
    }

    #[tokio::test]
    async fn sequence_rejects_sampling_and_input_range() {
        let dir = tempfile::tempdir().unwrap();
        let files = generate_frames(dir.path(), &["frame_0001.png", "frame_0002.png"], false);
        let sequence = sequence_for(&files, 10.0);
        let config = VideoCompressionConfig {
            sequence: Some(sequence.clone()),
            ..serde_json::from_str(
                r#"{
                    "videoId": "seq", "videoPath": "frame_0001.png",
                    "convertToExtension": "mp4", "quality": 50,
                    "audioConfig": {"volume": 0}
                }"#,
            )
            .unwrap()
        };
        let err = encoder_for(dir.path(), None)
            .estimate_video_size("estimate", &config, 1.0)
            .await
            .unwrap_err();
        assert_eq!(err, "Image sequences cannot be sampled.");

        let err = encoder_for(dir.path(), Some(&sequence))
            .with_input_range(Some((0.0, 0.5)))
            .compress_video(
                files[0].to_str().unwrap(),
                "mp4",
                Some("ironclad"),
                "seq-range",
                None,
                &silent_audio(),
                50,
                None,
                None,
                None,
                None,
                None,
                Some(true),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(err, "Image sequences cannot be sampled.");
    }
}

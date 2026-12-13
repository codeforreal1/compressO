//! Native media collection, FFprobe inspection, and thumbnail generation.
//!
//! Follows `AGENTS.md` Rule #4: ALWAYS uses `-select_streams V:0` (and `[0:V:0]`)
//! so attached MJPEG cover-art streams on MP4s are skipped for video probing/thumbnails.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::paths::app_cache_dir;
use super::tools::{tool_command, BundledTool};

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mts", "m2ts", "ts", "flv", "wmv", "ogv", "3gp",
];
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "avif", "heic", "heif", "jxl", "gif", "bmp", "tiff", "tif", "svg",
];
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "wav", "flac", "ogg", "opus", "aac", "wma", "aiff", "aif",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
}

impl MediaKind {
    pub fn from_extension(ext: &str) -> Option<Self> {
        let lower = ext.to_ascii_lowercase();
        if VIDEO_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Video)
        } else if IMAGE_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Image)
        } else if AUDIO_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Audio)
        } else {
            None
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Image => "Image",
            Self::Audio => "Audio",
        }
    }
}

/// One audio stream of a media file (for the Tracks selector).
#[derive(Debug, Clone)]
pub struct ProbedAudioTrack {
    pub codec: String,
    pub channels: u32,
    pub language: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProbedMedia {
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    pub relative_dir: Option<String>,
    pub kind: MediaKind,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<f64>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub bitrate_bps: Option<u64>,
    pub thumbnail_path: Option<PathBuf>,
    /// HDR/SDR classification of the main video stream, when probed
    /// (drives the HDR Boost / Remove HDR settings row).
    pub dynamic_range_info: Option<crate::core::video_dynamic_range::VideoDynamicRangeInfo>,
    /// All audio streams, in file order (Tracks selector).
    pub audio_tracks: Vec<ProbedAudioTrack>,
}

/// Expand files and folders recursively into supported `(path, relative_dir)` pairs.
pub fn collect_media_paths(inputs: &[PathBuf]) -> Vec<(PathBuf, Option<String>)> {
    let mut out = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let root_name = input
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            walk_dir(input, &root_name, &mut out);
        } else if input.is_file() && is_supported_media(input) {
            out.push((input.clone(), None));
        }
    }
    out
}

fn walk_dir(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, Option<String>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        if path.is_dir() {
            let sub_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let next_rel = if rel.is_empty() {
                sub_name.to_string()
            } else {
                format!("{rel}/{sub_name}")
            };
            walk_dir(&path, &next_rel, out);
        } else if path.is_file() && is_supported_media(&path) {
            let rel_opt = if rel.is_empty() {
                None
            } else {
                Some(rel.to_string())
            };
            out.push((path, rel_opt));
        }
    }
}

pub fn is_supported_media(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .and_then(MediaKind::from_extension)
        .is_some()
}

/// Probe a single media file using bundled `ffprobe` and generate a cached thumbnail.
pub fn probe_media(path: PathBuf, relative_dir: Option<String>) -> Result<ProbedMedia, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = MediaKind::from_extension(&ext)
        .ok_or_else(|| format!("Unsupported file type: .{ext}"))?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("media")
        .to_string();
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    size_bytes.hash(&mut hasher);
    let hash = hasher.finish();
    let id = format!("media-{hash:x}");

    let mut width = None;
    let mut height = None;
    let mut duration_secs = None;
    let mut fps = None;
    let mut video_codec = None;
    let mut audio_codec = None;
    let mut bitrate_bps = None;
    let mut dynamic_range_info = None;
    let mut audio_tracks: Vec<ProbedAudioTrack> = Vec::new();

    // Probe video/image primary stream using `-select_streams V:0` (skips attached cover art)
    if matches!(kind, MediaKind::Video | MediaKind::Image) {
        if let Ok(mut cmd) = tool_command(BundledTool::Ffprobe) {
            let out = cmd
                .args([
                    "-v",
                    "quiet",
                    "-print_format",
                    "json",
                    "-show_format",
                    "-show_streams",
                    "-select_streams",
                    "V:0",
                ])
                .arg(&path)
                .output();
            if let Ok(out) = out {
                if out.status.success() {
                    if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                        if let Some(stream) = val
                            .get("streams")
                            .and_then(|s| s.as_array())
                            .and_then(|a| a.first())
                        {
                            width = stream.get("width").and_then(|v| v.as_u64()).map(|n| n as u32);
                            height = stream
                                .get("height")
                                .and_then(|v| v.as_u64())
                                .map(|n| n as u32);
                            // Display dimensions: a quarter-turn
                            // rotation (phone photos/videos) swaps
                            // width/height (Tauri ffprobe parity).
                            // Without this the preview box uses the
                            // stored landscape dims while the decoder
                            // shows the rotated portrait bitmap, so
                            // the image renders cropped.
                            let rotation = stream
                                .get("side_data_list")
                                .and_then(|v| v.as_array())
                                .and_then(|arr| {
                                    arr.iter().find_map(|sd| {
                                        sd.get("rotation").and_then(|r| r.as_f64())
                                    })
                                })
                                .or_else(|| {
                                    stream
                                        .get("tags")
                                        .and_then(|t| t.get("rotate"))
                                        .and_then(|v| v.as_str())
                                        .and_then(|v| v.parse::<f64>().ok())
                                });
                            if rotation
                                .map(|r| (r.round() as i64).rem_euclid(180) == 90)
                                .unwrap_or(false)
                            {
                                std::mem::swap(&mut width, &mut height);
                            }
                            video_codec = stream
                                .get("codec_name")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            fps = stream
                                .get("avg_frame_rate")
                                .or_else(|| stream.get("r_frame_rate"))
                                .and_then(|v| v.as_str())
                                .and_then(parse_fraction);
                            dynamic_range_info =
                                Some(crate::core::ffprobe::dynamic_range_of_stream(stream));
                        }
                        if let Some(fmt) = val.get("format") {
                            duration_secs = fmt
                                .get("duration")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<f64>().ok());
                            bitrate_bps = fmt
                                .get("bit_rate")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<u64>().ok());
                        }
                    }
                }
            }
        }
    }

    // Probe audio stream (`a:0`) for both Video and Audio files
    if matches!(kind, MediaKind::Video | MediaKind::Audio) {
        if let Ok(mut cmd) = tool_command(BundledTool::Ffprobe) {
            let out = cmd
                .args([
                    "-v",
                    "quiet",
                    "-print_format",
                    "json",
                    "-show_format",
                    "-show_streams",
                    "-select_streams",
                    "a",
                ])
                .arg(&path)
                .output();
            if let Ok(out) = out {
                if out.status.success() {
                    if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                        if let Some(streams) = val.get("streams").and_then(|s| s.as_array()) {
                            for stream in streams {
                                let codec = stream
                                    .get("codec_name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                if audio_codec.is_none() && !codec.is_empty() {
                                    audio_codec = Some(codec.clone());
                                }
                                let tag = |key: &str| {
                                    stream
                                        .get("tags")
                                        .and_then(|t| t.get(key))
                                        .and_then(|v| v.as_str())
                                        .map(str::to_string)
                                };
                                audio_tracks.push(ProbedAudioTrack {
                                    codec,
                                    channels: stream
                                        .get("channels")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0) as u32,
                                    language: tag("language"),
                                    title: tag("title"),
                                });
                            }
                        }
                        if duration_secs.is_none() {
                            if let Some(fmt) = val.get("format") {
                                duration_secs = fmt
                                    .get("duration")
                                    .and_then(|v| v.as_str())
                                    .and_then(|s| s.parse::<f64>().ok());
                                if bitrate_bps.is_none() {
                                    bitrate_bps = fmt
                                        .get("bit_rate")
                                        .and_then(|v| v.as_str())
                                        .and_then(|s| s.parse::<u64>().ok());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Images: ffprobe does not surface JPEG EXIF orientation, so read
    // it directly (Tauri orientation parity) and swap to display dims.
    // Without this, portrait phone photos get a landscape preview box
    // while the (autorotated) preview bitmap is portrait, cropping it.
    if matches!(kind, MediaKind::Image) {
        if crate::core::orientation::get_image_orientation(path.to_str().unwrap_or_default())
            .is_some_and(crate::core::orientation::swaps_width_and_height)
        {
            std::mem::swap(&mut width, &mut height);
        }
    }

    // Generate or select thumbnail
    let thumbnail_path = match kind {
        // Downscaled preview (1280px) so the first paint does not
        // decode the full-resolution original on the render thread.
        MediaKind::Image => Some(
            generate_image_preview(&path, hash).unwrap_or_else(|| path.clone()),
        ),
        MediaKind::Video => generate_video_thumbnail(&path, hash),
        // Cover art (attached picture) when the audio file has one.
        // Only attempt extraction when ffprobe found a picture
        // stream — otherwise ffmpeg's `-map 0:V:0` errors noisily.
        MediaKind::Audio if video_codec.is_some() => generate_video_thumbnail(&path, hash),
        MediaKind::Audio => None,
    };

    Ok(ProbedMedia {
        id,
        path,
        file_name,
        extension: ext,
        relative_dir,
        kind,
        size_bytes,
        width,
        height,
        duration_secs,
        fps,
        video_codec,
        audio_codec,
        bitrate_bps,
        thumbnail_path,
        dynamic_range_info,
        audio_tracks,
    })
}

fn generate_video_thumbnail(path: &Path, hash: u64) -> Option<PathBuf> {
    let cache_dir = app_cache_dir()?.join("thumbnails");
    let _ = std::fs::create_dir_all(&cache_dir);
    let thumb = cache_dir.join(format!("{hash:x}.jpg"));
    if thumb.is_file() {
        return Some(thumb);
    }
    let mut cmd = tool_command(BundledTool::Ffmpeg).ok()?;
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let status = cmd
        .args(["-y", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=480:-2",
            "-q:v",
            "4",
        ])
        .arg(&thumb)
        .status()
        .ok()?;
    if status.success() && thumb.is_file() {
        Some(thumb)
    } else {
        None
    }
}

/// Thumbnail-sized copy of a still image (max 480px on the long side) so
/// batch grids and fast first paints never decode full 12–48 MP originals into RAM/VRAM.
/// Uses `.png` for alpha-capable formats (PNG, WebP, GIF, AVIF, etc.) so transparency
/// is preserved instead of exposing hidden RGB bytes under alpha=0 in a `.jpg`.
fn generate_image_preview(path: &Path, hash: u64) -> Option<PathBuf> {
    let cache_dir = app_cache_dir()?.join("thumbnails");
    let _ = std::fs::create_dir_all(&cache_dir);
    let ext_lower = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let keep_alpha = matches!(
        ext_lower.as_str(),
        "png" | "webp" | "gif" | "avif" | "tiff" | "tif" | "heic" | "heif" | "jxl" | "svg"
    );
    let thumb = cache_dir.join(if keep_alpha {
        format!("{hash:x}-thumb480.png")
    } else {
        format!("{hash:x}-thumb480.jpg")
    });
    if thumb.is_file() {
        return Some(thumb);
    }
    let mut cmd = tool_command(BundledTool::Ffmpeg).ok()?;
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.args(["-y", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale='if(gte(iw,ih),min(480,iw),-2)':'if(gte(iw,ih),-2,min(480,ih))'",
        ]);
    if !keep_alpha {
        cmd.args(["-q:v", "4"]);
    }
    let status = cmd.arg(&thumb).status().ok()?;
    if status.success() && thumb.is_file() {
        Some(thumb)
    } else {
        None
    }
}

fn parse_fraction(s: &str) -> Option<f64> {
    let (num, den) = s.split_once('/')?;
    let n = num.parse::<f64>().ok()?;
    let d = den.parse::<f64>().ok()?;
    if d > 0.0 && n > 0.0 {
        Some(n / d)
    } else {
        None
    }
}

pub fn format_duration(secs: f64) -> String {
    let total = secs.round().max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

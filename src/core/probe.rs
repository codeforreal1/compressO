//! Native media collection, FFprobe inspection, and thumbnail generation.
//!
//! Follows `AGENTS.md` Rule #4: ALWAYS uses `-select_streams V:0` (and `[0:V:0]`)
//! so attached MJPEG cover-art streams on MP4s are skipped for video probing/thumbnails.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::contract::spec::{
    AUDIO_INPUT_EXTENSIONS, DOCUMENT_INPUT_EXTENSIONS, IMAGE_INPUT_EXTENSIONS,
    VIDEO_INPUT_EXTENSIONS,
};
use super::domain::VideoSequenceConfig;
use super::paths::app_cache_dir;
use super::sequence::{sequence_config_from_group, SequenceGroup, DEFAULT_INPUT_FPS};
use super::tools::{tool_command, BundledTool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
    Document,
}

impl MediaKind {
    pub fn from_extension(ext: &str) -> Option<Self> {
        let lower = ext.to_ascii_lowercase();
        // Check images before videos so `.gif` is classified as Image.
        if IMAGE_INPUT_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Image)
        } else if VIDEO_INPUT_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Video)
        } else if AUDIO_INPUT_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Audio)
        } else if DOCUMENT_INPUT_EXTENSIONS.contains(&lower.as_str()) {
            Some(Self::Document)
        } else {
            None
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Image => "Image",
            Self::Audio => "Audio",
            Self::Document => "Document",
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
    pub metadata: super::domain::MediaMetadataConfig,
    pub(crate) source_stamp: Option<crate::sys::fs_ops::SourceStamp>,
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub extension: String,
    /// Detected MIME type (Tauri `fileMetadata.mimeType` parity).
    pub mime_type: String,
    pub relative_dir: Option<String>,
    pub kind: MediaKind,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_secs: Option<f64>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub(crate) preview_matrix: Option<super::video_player::packed::Matrix>,
    pub audio_codec: Option<String>,
    pub bitrate_bps: Option<u64>,
    pub thumbnail_path: Option<PathBuf>,
    /// HDR/SDR classification of the main video stream, when probed
    /// (drives the HDR Boost / Remove HDR settings row).
    pub dynamic_range_info: Option<crate::core::video_dynamic_range::VideoDynamicRangeInfo>,
    /// All audio streams, in file order (Tracks selector).
    pub audio_tracks: Vec<ProbedAudioTrack>,
    /// Document inspection info for `MediaKind::Document`.
    pub document_info: Option<crate::core::domain::DocumentBasicInfo>,
    /// Image-sequence info when numbered images were folded into one video entry.
    pub sequence: Option<VideoSequenceConfig>,
}

impl ProbedMedia {
    pub fn trash_source(&self, enabled: bool) -> Option<&Path> {
        // Never replace or trash an original when it is a frame of an image sequence
        (enabled
            && self.sequence.is_none()
            && crate::sys::fs_ops::SourceStamp::eligible(&self.path, self.source_stamp))
        .then_some(self.path.as_path())
    }

    /// Show known output values while inspecting it. Never fill missing fields from the source.
    pub(crate) fn output_stub(path: PathBuf, size_bytes: u64, fallback: MediaKind) -> Self {
        let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        Self {
            metadata: Default::default(),
            file_name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            kind: MediaKind::from_extension(&extension).unwrap_or(fallback),
            source_stamp: None, path, extension, size_bytes,
            id: String::new(), mime_type: String::new(), relative_dir: None,
            width: None, height: None, duration_secs: None, fps: None,
            video_codec: None, preview_matrix: None, audio_codec: None, bitrate_bps: None,
            thumbnail_path: None, dynamic_range_info: None, audio_tracks: Vec::new(),
            document_info: None, sequence: None,
        }
    }
}

/// Input frame rate a detected image sequence starts with (editable in the preview).
pub const DEFAULT_SEQUENCE_FPS: f64 = DEFAULT_INPUT_FPS;

/// Folds a detected image sequence into one video entry whose frames are the input.
/// The first frame is kept as the entry's path and thumbnail; the sequence's frame count and
/// input frame rate give its duration.
pub fn probe_sequence(group: &SequenceGroup, fps: f64) -> Result<ProbedMedia, String> {
    let first_frame = group
        .frames
        .first()
        .map(|frame| frame.path.clone())
        .ok_or_else(|| String::from("The image sequence has no frames."))?;
    let relative_dir = first_frame
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .map(str::to_string);
    let mut media = probe(first_frame, relative_dir, true)?;
    let config = sequence_config_from_group(group, fps);
    let fps = config.fps.parse::<f64>().unwrap_or(DEFAULT_SEQUENCE_FPS);
    let size_bytes: u64 = group
        .frames
        .iter()
        .filter_map(|frame| std::fs::metadata(&frame.path).ok())
        .map(|m| m.len())
        .sum();
    media.kind = MediaKind::Video;
    media.extension = String::from("mp4");
    media.mime_type = String::from("video/mp4");
    media.size_bytes = size_bytes;
    media.duration_secs = Some(config.frame_count as f64 / fps);
    media.fps = Some(fps);
    media.video_codec = None;
    media.audio_codec = None;
    media.audio_tracks.clear();
    media.bitrate_bps = None;
    media.dynamic_range_info = None;
    media.metadata = Default::default();
    media.sequence = Some(config);
    Ok(media)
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
    probe(path, relative_dir, true)
}

/// Inspect an existing output without generating another preview or thumbnail.
pub(crate) fn probe_details(path: PathBuf) -> Result<ProbedMedia, String> {
    probe(path, None, false)
}

fn probe(path: PathBuf, relative_dir: Option<String>, thumbnail: bool) -> Result<ProbedMedia, String> {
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
    let source_stamp = crate::sys::fs_ops::SourceStamp::read(&path);
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut mime_type = crate::sys::fs::get_file_metadata(&path.to_string_lossy())
        .map(|m| m.mime_type)
        .unwrap_or_default();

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
    let mut preview_matrix = None;
    let mut audio_codec = None;
    let mut bitrate_bps = None;
    let mut dynamic_range_info = None;
    let mut audio_tracks: Vec<ProbedAudioTrack> = Vec::new();
    let mut document_info = None;

    if crate::core::ooxml::is_ooxml_extension(&ext) {
        // Office files use the document glyph, even when the archive contains a thumbnail.
        document_info = Some(crate::core::ooxml::inspect_ooxml(&path, None)?.0);
        // Signature detection often sees only the outer ZIP container.
        mime_type = match ext.as_str() {
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            _ => unreachable!(),
        }.into();
    } else if kind == MediaKind::Document {
        match crate::core::document::inspect_pdf(&path) {
            Ok(info) => {
                width = if info.width_pt > 0.0 { Some(info.width_pt.round() as u32) } else { None };
                height = if info.height_pt > 0.0 { Some(info.height_pt.round() as u32) } else { None };
                document_info = Some(info);
            }
            Err(err) => {
                log::warn!("Failed to inspect document '{}': {}", path.display(), err);
            }
        }
    }

    let mut metadata = super::domain::MediaMetadataConfig::default();
    // Probe video/image primary stream using `-select_streams V:0` (skips attached cover art).
    // SVGs are vector XML (ffprobe reports 0x0 or fails), so read their dimensions via usvg directly.
    if ext == "svg" {
        if let Ok((w, h)) = crate::sys::fs::get_svg_dimension(&path.to_string_lossy()) {
            if w > 0 && h > 0 {
                width = Some(w);
                height = Some(h);
            }
        }
    } else if matches!(kind, MediaKind::Video | MediaKind::Image) {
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
                    "-show_entries", "format:stream:program_tags",
                ])
                .arg(&path)
                .output();
            if let Ok(out) = out {
                if out.status.success() {
                    if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                        if kind == MediaKind::Video { metadata.read_probe(&val, &ext); }
                        if let Some(stream) = val
                            .get("streams")
                            .and_then(|s| s.as_array())
                            .and_then(|a| a.first())
                        {
                            width = stream
                                .get("width")
                                .and_then(|v| v.as_u64())
                                .filter(|&n| n > 0)
                                .map(|n| n as u32);
                            height = stream
                                .get("height")
                                .and_then(|v| v.as_u64())
                                .filter(|&n| n > 0)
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
                            preview_matrix = super::video_player::packed::matrix(stream);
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
                        if kind == MediaKind::Audio { metadata.read_probe(&val, &ext); }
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

    // Images: if ffprobe returned 0x0 or failed (e.g., 50000x50000 JPEGs that
    // exceed FFmpeg's pixel limit), read header-only dimensions via `image`.
    if matches!(kind, MediaKind::Image) && (width.is_none() || height.is_none()) {
        if let Ok((w, h)) = image::image_dimensions(&path) {
            if w > 0 && h > 0 {
                width = Some(w);
                height = Some(h);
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

    // Generate or select thumbnail (never fall back to raw full-res image path:
    // GPUI decodes Image::file to full RGBA in RAM, so a gigapixel photo would
    // spike RAM to 10+ GB). If thumbnail generation fails, cards show the
    // lightweight fallback icon/placeholder instead.
    let thumbnail_path = match kind {
        _ if !thumbnail => None,
        MediaKind::Image => generate_image_preview(&path, hash),
        MediaKind::Video => generate_video_thumbnail(&path, hash),
        // Cover art (attached picture) when the audio file has one.
        // Only attempt extraction when ffprobe found a picture
        // stream — otherwise ffmpeg's `-map 0:V:0` errors noisily.
        MediaKind::Audio if video_codec.is_some() => generate_video_thumbnail(&path, hash),
        MediaKind::Audio => None,
        MediaKind::Document if ext != "pdf" => None,
        MediaKind::Document => generate_pdf_thumbnail(&path, hash).map(|(p, w, h)| {
            width = Some(w);
            height = Some(h);
            p
        }),
    };

    Ok(ProbedMedia {
        metadata,
        source_stamp,
        id,
        path,
        file_name,
        extension: ext,
        mime_type,
        relative_dir,
        kind,
        size_bytes,
        width,
        height,
        duration_secs,
        fps,
        video_codec,
        preview_matrix,
        audio_codec,
        bitrate_bps,
        thumbnail_path,
        dynamic_range_info,
        audio_tracks,
        document_info,
        sequence: None,
    })
}

fn generate_pdf_thumbnail(path: &Path, hash: u64) -> Option<(PathBuf, u32, u32)> {
    let cache_dir = app_cache_dir()?.join("thumbnails");
    let _ = std::fs::create_dir_all(&cache_dir);
    let thumb = cache_dir.join(format!("{hash:x}-doc.png"));
    if thumb.is_file() {
        if let Ok((w, h)) = image::image_dimensions(&thumb) {
            if w > 0 && h > 0 {
                return Some((thumb, w, h));
            }
        }
    }
    let (w, h) = crate::core::document::render_pdf_thumbnail(path, &thumb, 360)
        .ok()
        .flatten()?;
    Some((thumb, w, h))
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
    if ext_lower == "svg" {
        let comp = crate::core::image::ImageCompressor::new_plain().ok()?;
        let scale = crate::sys::fs::get_svg_dimension(&path.to_string_lossy())
            .ok()
            .and_then(|(w, h)| {
                let long = w.max(h) as f32;
                (long > 0.0).then(|| (480.0 / long).clamp(0.1, 16.0))
            })
            .unwrap_or(1.0);
        if comp
            .convert_svg_to_raster_img(
                &path.to_string_lossy(),
                &thumb.to_string_lossy(),
                "png",
                Some(scale),
            )
            .is_ok()
            && thumb.is_file()
        {
            return Some(thumb);
        }
        return None;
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
    let status = cmd.arg(&thumb).status().ok();
    if status.is_some_and(|s| s.success()) && thumb.is_file() {
        return Some(thumb);
    }
    // Fallback for JXL / HEIC / HEIF where bundled ffmpeg cannot decode: use bundled djxl/heif-dec
    // into a temp PNG and immediately downscale to <=480px so batch thumbnails never hold 4K-8K PNGs.
    if crate::core::image_codecs::is_modern(&ext_lower) {
        let decoder = if ext_lower == "jxl" { "djxl" } else { "heif-dec" };
        let work = tempfile::tempdir_in(&cache_dir).ok()?;
        let raw_tmp = work.path().join("output.png");
        let mut dec = crate::core::tool_bundle::command_plain(decoder).ok()?;
        dec.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if ext_lower == "jxl" {
            dec.arg(path).arg(&raw_tmp);
        } else {
            let input = format!("input.{ext_lower}");
            crate::core::image_codecs::prepare_decoder_input(path, &work.path().join(&input)).ok()?;
            dec.current_dir(work.path()).args(["--quiet", &input, "output.png"]);
        }
        if dec.status().ok().is_some_and(|s| s.success()) && raw_tmp.is_file() {
            let scaled = tool_command(BundledTool::Ffmpeg)
                .ok()
                .and_then(|mut ff| {
                    ff.stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .args(["-y", "-v", "error", "-i"])
                        .arg(&raw_tmp)
                        .args([
                            "-frames:v",
                            "1",
                            "-vf",
                            "scale='if(gte(iw,ih),min(480,iw),-2)':'if(gte(iw,ih),-2,min(480,ih))'",
                        ])
                        .arg(&thumb)
                        .status()
                        .ok()
                })
                .is_some_and(|s| s.success());
            let _ = std::fs::remove_file(&raw_tmp);
            if scaled && thumb.is_file() {
                return Some(thumb);
            }
        } else {
            let _ = std::fs::remove_file(&raw_tmp);
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_never_replaces_or_trashes_original_frames() {
        let mut media = ProbedMedia::output_stub(
            PathBuf::from("frames/frame_0001.png"),
            100,
            MediaKind::Video,
        );
        media.sequence = Some(VideoSequenceConfig {
            fps: "30".into(),
            input_mode: "sequence".into(),
            directory: "frames".into(),
            pattern: Some("frame_%04d.png".into()),
            start_number: Some(1),
            frames: None,
            frame_count: 3,
        });
        assert!(media.trash_source(true).is_none());
    }
}

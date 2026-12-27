//! Headless, WebView-independent runner for the unified `drop_queue` (dropped items, clipboard
//! items, watched folders, CLI jobs, and MCP jobs). Runs three concurrent lanes (`video`, `audio`,
//! `image`) using `core::settings`, `core::presets`, `core::planning`, `core::contract`, and the
//! window-optional `core` encoders (`compress_media_batch_headless`, `FFPROBE`, `FFMPEG`).

use crate::sys::fs_ops::SourceStamp;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nanoid::nanoid;
use serde_json::{json, Value};
use crate::core::host::{AppHandle, EventListenerGuard};
use tokio::sync::Mutex as AsyncMutex;

use crate::core::contract::{one_shot::file_edits, spec, translate};
use crate::core::domain::{
    AudioChannelConfig, AudioConfig, BatchMediaCompressionProgress, CustomEvents,
    DocumentCompressionConfig, DocumentMetadataConfig, DocumentPageOutput,
    ImageCompressionConfig, ImageTargetSize,
    MediaCompressionProgress, MediaCompressionResult, MediaItemConfig,
    MediaTransformHistory, MonoSource, SvgConfig, TargetSize,
    VideoClipsConfig, VideoCompressionConfig, VideoTrimSegment,
};
use crate::core::ffmpeg::FFMPEG;
use crate::core::ffprobe::FFPROBE;
use crate::core::image_dynamic_range::{
    inspect_source, DynamicRange, ImageDynamicRangeConfig, ImageDynamicRangeInfo,
    ImageDynamicRangeMode, MAX_BOOST_INTENSITY,
};
use crate::core::planning::{
    self, apply_file_name_template, get_transforms_for_media,
    plan_audio_target_size, plan_video_target_size, preset_name_for_template, resolve_preset_choice_id,
    resolve_preset_output, supports_image_target_size, PortableFlip, PortableTransform,
    ResolvedPresetOutput, VideoTargetSizeInput,
};
use crate::core::presets::{PresetsStoreData, StoredPreset};
use crate::core::settings::{DomainSettings, SaveLocation};
use crate::sys::fs::{
    ensure_assets_dir, get_file_metadata, get_image_dimension, get_svg_dimension,
    PERMISSION_DENIED_ERROR,
};
use crate::sys::history::{self, HistoryEntry};
use crate::core::batch::compress_media_batch_headless;
use crate::core::compression_status::is_compressing;
use crate::core::drop_queue::{
    self, DropQueueItem, DropQueueItemStatus, DropQueueItemUpdate,
};
use crate::sys::fs_ops::{copy_files_to_clipboard, get_available_path, move_file, ClipboardFile};

use crate::core::contract::spec::{
    AUDIO_INPUT_EXTENSIONS as INPUT_AUDIO_EXTENSIONS,
    AUDIO_OUTPUT_FORMATS as AUDIO_OUTPUT_EXTENSIONS,
    DOCUMENT_INPUT_EXTENSIONS as INPUT_DOCUMENT_EXTENSIONS,
    IMAGE_INPUT_EXTENSIONS as INPUT_IMAGE_EXTENSIONS,
    IMAGE_INPUT_ONLY_EXTENSIONS,
    VIDEO_CONTAINER_FORMATS as VIDEO_WRITABLE_EXTENSIONS,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lane {
    Video,
    Audio,
    Image,
    Document,
}

const LANES: [Lane; 4] = [Lane::Video, Lane::Audio, Lane::Image, Lane::Document];

static IS_RUNNING: AtomicBool = AtomicBool::new(false);
static IS_RUN_REQUESTED: AtomicBool = AtomicBool::new(false);
static QUALITY_ESTIMATES: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
static TOP_FOLDERS: OnceLock<AsyncMutex<HashMap<String, String>>> = OnceLock::new();

fn quality_estimates() -> &'static Mutex<HashMap<String, u64>> {
    QUALITY_ESTIMATES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn top_folders_cache() -> &'static AsyncMutex<HashMap<String, String>> {
    TOP_FOLDERS.get_or_init(|| AsyncMutex::new(HashMap::new()))
}

fn extension_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn lane_for_path(path: &str) -> Lane {
    let ext = extension_lower(path);
    if INPUT_AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        Lane::Audio
    } else if INPUT_IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        Lane::Image
    } else if INPUT_DOCUMENT_EXTENSIONS.contains(&ext.as_str()) {
        Lane::Document
    } else {
        Lane::Video
    }
}

fn is_audio_output_ext(ext: &str) -> bool {
    AUDIO_OUTPUT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

fn get_audio_file_output_extension(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "mp3" => "mp3",
        "m4a" => "m4a",
        "wav" => "wav",
        "flac" => "flac",
        "ogg" => "ogg",
        "opus" => "opus",
        "aac" | "m4b" => "m4a",
        "aiff" | "aif" => "wav",
        "oga" => "ogg",
        _ => "mp3",
    }
}

fn get_output_video_container(convert_to: &str, source_ext: &str) -> String {
    let ext = if convert_to == "-" || convert_to.is_empty() {
        source_ext
    } else {
        convert_to
    };
    match ext.to_ascii_lowercase().as_str() {
        "m4v" => String::from("mp4"),
        "mts" | "m2ts" => String::from("ts"),
        other => other.to_string(),
    }
}

fn get_output_file_name(original_name: &str, _source_ext: &str, output_ext: Option<&str>) -> String {
    match output_ext.filter(|ext| !ext.is_empty()) {
        Some(ext) => {
            let (stem, _) = planning::split_file_name(original_name);
            format!("{stem}.{ext}")
        }
        None => original_name.to_string(),
    }
}

pub(crate) fn parse_duration_ms(text: &str) -> f64 {
    let parts: Vec<&str> = text.trim().split(':').collect();
    let mut seconds = 0.0;
    for part in parts {
        let Ok(val) = part.parse::<f64>() else {
            return 0.0;
        };
        seconds = seconds * 60.0 + val;
    }
    seconds * 1000.0
}

/// Starts or schedules the headless queue runner whenever waiting items exist.
pub fn ensure_started(app_handle: &AppHandle) {
    if IS_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        IS_RUN_REQUESTED.store(true, Ordering::SeqCst);
        return;
    }
    IS_RUN_REQUESTED.store(false, Ordering::SeqCst);
    let app = app_handle.clone();
    crate::core::host::spawn(async move {
        run_queue_loop(app.clone()).await;
        IS_RUNNING.store(false, Ordering::SeqCst);
        if IS_RUN_REQUESTED.swap(false, Ordering::SeqCst)
            || (drop_queue::has_waiting_items(&app) && !drop_queue::is_drop_queue_paused())
        {
            ensure_started(&app);
        }
    });
}

async fn run_queue_loop(app_handle: AppHandle) {
    // A login launch can start watchers before first-run extraction finishes.
    // Leave jobs waiting until the GPUI installation has been published.
    while super::tool_bundle::is_preparing() && !drop_queue::is_drop_queue_paused() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    // Reset items left marked as compressing (e.g. if a previous run was interrupted).
    for item in drop_queue::get_drop_queue(app_handle.clone()) {
        if item.status == DropQueueItemStatus::Compressing {
            drop_queue::update_item(
                &app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Waiting),
                    progress: Some(0.0),
                    ..Default::default()
                },
            );
        }
    }

    let is_paused = Arc::new(AtomicBool::new(false));
    let has_compressed = Arc::new(AtomicBool::new(false));
    let compressed_ids = Arc::new(Mutex::new(Vec::<String>::new()));
    let active_lanes = Arc::new(AtomicUsize::new(0));

    let run_lane = |lane: Lane| {
        let app_handle = app_handle.clone();
        let is_paused = is_paused.clone();
        let has_compressed = has_compressed.clone();
        let compressed_ids = compressed_ids.clone();
        let active_lanes = active_lanes.clone();
        async move {
            let max_concurrent = if lane == Lane::Image {
                crate::core::cpu_limit::image_lane_concurrency()
            } else {
                1
            };
            let mut in_flight = tokio::task::JoinSet::new();

            loop {
                active_lanes.fetch_add(1, Ordering::SeqCst);
                let mut processed = false;
                let mut exit_lane = false;

                if drop_queue::is_drop_queue_paused() {
                    is_paused.store(true, Ordering::SeqCst);
                    exit_lane = true;
                } else {
                    while is_compressing(&app_handle) && !drop_queue::is_drop_queue_paused() {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    if drop_queue::is_drop_queue_paused() {
                        is_paused.store(true, Ordering::SeqCst);
                        exit_lane = true;
                    } else {
                        while in_flight.len() < max_concurrent && !drop_queue::is_drop_queue_paused()
                        {
                            let mut candidates: Vec<DropQueueItem> =
                                drop_queue::get_drop_queue(app_handle.clone())
                                    .into_iter()
                                    .filter(|item| {
                                        item.status == DropQueueItemStatus::Waiting
                                            && lane_for_path(&item.path) == lane
                                    })
                                    .collect();
                            candidates.sort_by_key(|item| {
                                (item.watch_folder_id.is_some(), item.queue_order)
                            });

                            let Some(next) = candidates.into_iter().next() else {
                                break;
                            };
                            processed = true;
                            // Claim immediately before spawning so concurrent workers pick distinct items.
                            drop_queue::update_item(
                                &app_handle,
                                &next.id,
                                DropQueueItemUpdate {
                                    status: Some(DropQueueItemStatus::Compressing),
                                    progress: Some(0.0),
                                    ..Default::default()
                                },
                            );
                            if let Ok(mut ids) = compressed_ids.lock() {
                                ids.push(next.id.clone());
                            }
                            let app = app_handle.clone();
                            in_flight.spawn(async move { compress_queue_item(&app, &next).await });
                        }
                    }
                }

                if let Some(joined) = in_flight.join_next().await {
                    processed = true;
                    if joined.unwrap_or(false) {
                        has_compressed.store(true, Ordering::SeqCst);
                    }
                }

                let remaining_active = active_lanes.fetch_sub(1, Ordering::SeqCst) - 1;
                if exit_lane {
                    while let Some(joined) = in_flight.join_next().await {
                        if joined.unwrap_or(false) {
                            has_compressed.store(true, Ordering::SeqCst);
                        }
                    }
                    return;
                }
                if !processed && in_flight.is_empty() {
                    if remaining_active == 0 || is_paused.load(Ordering::SeqCst) {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
            }
        }
    };

    tokio::join!(
        run_lane(LANES[0]),
        run_lane(LANES[1]),
        run_lane(LANES[2]),
        run_lane(LANES[3]),
    );

    if !is_paused.load(Ordering::SeqCst) {
        let ids = compressed_ids
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let was_stopped = drop_queue::get_drop_queue(app_handle.clone())
            .iter()
            .any(|item| item.status == DropQueueItemStatus::Cancelled && ids.contains(&item.id));
        if !was_stopped && has_compressed.load(Ordering::SeqCst) {
            let settings = crate::core::settings::get(&app_handle);
            if settings.play_completion_sound {
                crate::sys::sound::play_completion_sound();
            }
        }
    }
}

struct PreparedQueueItem {
    media_config: MediaItemConfig,
    original_name: String,
    source_extension: String,
    original_size: u64,
    output_duration_ms: f64,
    media_type: &'static str,
    preset_id: String,
    preset_output: ResolvedPresetOutput,
    preset_name: Option<String>,
    contract: Value,
}

fn effective_queue_contract(
    explicit_contract: Option<&Value>,
    preset: Option<&StoredPreset>,
    media_type: &str,
    cli_ext: Option<&str>,
) -> Value {
    let mut contract = explicit_contract.cloned().unwrap_or_else(|| match preset {
        Some(preset) => translate::preset_to_contract(preset),
        None => translate::preset_to_contract(&translate::standard_preset(media_type)),
    });
    if let Some(ext) = cli_ext.filter(|ext| !ext.is_empty()) {
        if let Some(settings_obj) = contract.get_mut("settings").and_then(|v| v.as_object_mut()) {
            settings_obj.insert(String::from("format"), Value::String(ext.to_string()));
        }
    }
    contract
}

fn queue_contract<'a>(item: &'a DropQueueItem, media_type: &str) -> Option<&'a Value> {
    item.cli_job.as_ref().and_then(|job| match media_type {
        "video" => job.contracts.video.as_ref(),
        "image" => job.contracts.image.as_ref(),
        "audio" => job.contracts.audio.as_ref(),
        "document" => job.contracts.document.as_ref(),
        _ => None,
    })
}

fn queue_preset_id(
    item: &DropQueueItem,
    media_type: &str,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
) -> String {
    if let Some(job) = &item.cli_job {
        let choice = match media_type {
            "video" => job.preset_ids.video.as_deref(),
            "image" => job.preset_ids.image.as_deref(),
            "audio" => job.preset_ids.audio.as_deref(),
            "document" => job.preset_ids.document.as_deref(),
            _ => None,
        };
        return resolve_preset_choice_id(choice, media_type, presets);
    }
    if let Some(folder_id) = &item.watch_folder_id {
        let choice = settings
            .watched_folders
            .iter()
            .find(|f| &f.id == folder_id)
            .and_then(|f| f.preset_ids.as_ref())
            .and_then(|pids| match media_type {
                "video" => pids.video.as_deref(),
                "image" => pids.image.as_deref(),
                "audio" => pids.audio.as_deref(),
                "document" => pids.document.as_deref(),
                _ => None,
            });
        return resolve_preset_choice_id(choice, media_type, presets);
    }
    let choice = match media_type {
        "video" => Some(settings.drop_zone_video_preset_id.as_str()),
        "image" => Some(settings.drop_zone_image_preset_id.as_str()),
        "audio" => Some(settings.drop_zone_audio_preset_id.as_str()),
        "document" => Some(settings.drop_zone_document_preset_id.as_str()),
        _ => None,
    };
    resolve_preset_choice_id(choice, media_type, presets)
}

fn parse_portable_transform(value: &Value) -> Option<PortableTransform> {
    let obj = value.as_object()?;
    let rotate = obj.get("rotate").and_then(|v| v.as_i64()).unwrap_or(0);
    let flip = obj.get("flip").and_then(|v| v.as_object());
    let horizontal = flip
        .and_then(|f| f.get("horizontal"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let vertical = flip
        .and_then(|f| f.get("vertical"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let aspect_ratio = obj
        .get("aspectRatio")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Some(PortableTransform {
        rotate,
        flip: PortableFlip {
            horizontal,
            vertical,
        },
        aspect_ratio,
    })
}

fn transformed_dimensions(
    dims: (f64, f64),
    history: Option<&[crate::core::domain::MediaTransform]>,
) -> (f64, f64) {
    let Some(actions) = history else {
        return dims;
    };
    let mut is_quarter_turned = false;
    let mut straighten = 0.0f64;
    let mut crop: Option<(f64, f64)> = None;
    for action in actions {
        match action {
            crate::core::domain::MediaTransform::Rotate { value }
                if value.rem_euclid(180) == 90 =>
            {
                is_quarter_turned = !is_quarter_turned;
            }
            crate::core::domain::MediaTransform::Straighten { value } => {
                straighten = *value;
            }
            crate::core::domain::MediaTransform::Crop { value } => {
                crop = Some((value.width, value.height));
            }
            _ => {}
        }
    }
    if let Some(cropped) = crop {
        return cropped;
    }
    let turned = if is_quarter_turned {
        (dims.1, dims.0)
    } else {
        dims
    };
    if straighten.abs() <= f64::EPSILON {
        return turned;
    }
    let rad = straighten.abs().to_radians();
    let w = turned.0 * rad.cos() + turned.1 * rad.sin();
    let h = turned.0 * rad.sin() + turned.1 * rad.cos();
    (w.round(), h.round())
}

fn longer_side_dimensions(dims: (f64, f64), longer_side: f64) -> Option<(f64, f64)> {
    let (w, h) = dims;
    if longer_side <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let orig = w.max(h);
    let scale = longer_side / orig;
    let to_even = |val: f64| ((val / 2.0).round() * 2.0).max(2.0);
    Some((to_even(w * scale), to_even(h * scale)))
}

fn parse_dynamic_range(value: Option<&Value>) -> Option<ImageDynamicRangeConfig> {
    let obj = value.and_then(|v| v.as_object())?;
    let mode = match obj.get("mode").and_then(|v| v.as_str()) {
        Some("boost") => ImageDynamicRangeMode::Boost,
        Some("sdr") => ImageDynamicRangeMode::Sdr,
        _ => ImageDynamicRangeMode::Original,
    };
    let intensity = obj
        .get("intensity")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(2.0);
    Some(ImageDynamicRangeConfig { mode, intensity })
}

pub(crate) fn image_dynamic_range_operation(
    config: Option<&ImageDynamicRangeConfig>,
    info: Option<&ImageDynamicRangeInfo>,
    output: &str,
) -> Option<ImageDynamicRangeConfig> {
    let info = info.filter(|i| i.supported)?;
    let config = config?;
    let supports_boost = matches!(output, "png" | "jxl")
        || (info.supports_hdr_jpeg && matches!(output, "jpg" | "jpeg"));
    if config.mode == ImageDynamicRangeMode::Boost && !supports_boost {
        return None;
    }
    if (info.dynamic_range == DynamicRange::Sdr && config.mode == ImageDynamicRangeMode::Boost)
        || (info.dynamic_range == DynamicRange::Hdr && config.mode == ImageDynamicRangeMode::Sdr)
    {
        let intensity = if config.intensity.is_finite() {
            config.intensity.clamp(1.0, MAX_BOOST_INTENSITY)
        } else {
            2.0
        };
        return Some(ImageDynamicRangeConfig {
            mode: config.mode,
            intensity,
        });
    }
    None
}

pub(crate) fn is_hdr_jpeg_output(
    output: &str,
    op: Option<&ImageDynamicRangeConfig>,
    info: Option<&ImageDynamicRangeInfo>,
) -> bool {
    matches!(output, "jpg" | "jpeg")
        && info.is_some_and(|i| {
            i.supports_hdr_jpeg
                && (op.is_some_and(|o| o.mode == ImageDynamicRangeMode::Boost)
                    || (i.supported
                        && i.dynamic_range == DynamicRange::Hdr
                        && op.is_none_or(|o| o.mode != ImageDynamicRangeMode::Sdr)))
        })
}

pub(crate) fn is_hdr_png_output(
    output: &str,
    op: Option<&ImageDynamicRangeConfig>,
    info: Option<&ImageDynamicRangeInfo>,
) -> bool {
    output == "png"
        && (op.is_some_and(|o| o.mode == ImageDynamicRangeMode::Boost)
            || info.is_some_and(|i| {
                i.dynamic_range == DynamicRange::Hdr
                    && op.is_none_or(|o| o.mode != ImageDynamicRangeMode::Sdr)
            }))
}

fn parse_audio_config_fields(
    preset_settings: Option<&Value>,
    has_audio: Option<bool>,
    container: Option<&str>,
    cli_job_tracks: Option<Vec<usize>>,
) -> (AudioConfig, bool) {
    let skip_all_audio = has_audio == Some(false);
    let audio_val = preset_settings.and_then(|s| s.get("audioConfig"));
    let custom_codec_enabled = !skip_all_audio
        && preset_settings
            .and_then(|s| s.get("shouldEnableCustomAudioCodec"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let mut audio_codec = if custom_codec_enabled {
        audio_val
            .and_then(|a| a.get("audioCodec"))
            .and_then(|v| v.as_str())
            .filter(|s| *s != "-" && !s.is_empty())
            .map(str::to_string)
    } else {
        None
    };
    let mut audio_codec_skipped = false;
    if let (Some(cont), Some(codec)) = (container, audio_codec.as_deref()) {
        if let Some(public_codec) = spec::internal_to_audio_codec(codec) {
            if !spec::is_audio_codec_compatible(public_codec, cont) {
                audio_codec = None;
                audio_codec_skipped = true;
            }
        }
    }

    let volume = if skip_all_audio {
        100
    } else {
        audio_val
            .and_then(|a| a.get("volume"))
            .and_then(Value::as_f64)
            .unwrap_or(100.0)
            .round()
            .clamp(0.0, 200.0) as u16
    };

    let custom_channel = !skip_all_audio
        && preset_settings
            .and_then(|s| s.get("shouldEnableCustomChannel"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let channel_config = if custom_channel && volume != 0 {
        audio_val
            .and_then(|a| a.get("audioChannelConfig"))
            .and_then(|v| v.as_object())
            .map(|ch| AudioChannelConfig {
                channel_layout: ch
                    .get("channelLayout")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                mono_source: ch.get("monoSource").and_then(|m| m.as_object()).map(|m| MonoSource {
                    left: m.get("left").and_then(|v| v.as_bool()).unwrap_or(true),
                    right: m.get("right").and_then(|v| v.as_bool()).unwrap_or(true),
                }),
                stereo_swap_channels: ch.get("stereoSwapChannels").and_then(|v| v.as_bool()),
            })
    } else {
        None
    };

    let custom_bitrate = !skip_all_audio
        && preset_settings
            .and_then(|s| s.get("shouldEnableCustomBitrate"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let bitrate = if custom_bitrate && volume != 0 {
        audio_val
            .and_then(|a| a.get("bitrate"))
            .and_then(|v| v.as_u64())
            .map(|b| b as u32)
    } else {
        None
    };

    (
        AudioConfig {
            volume,
            denoise_voice: audio_val
                .and_then(|a| a.get("denoiseVoice"))
                .and_then(|v| v.as_bool())
                .filter(|&enabled| enabled && !skip_all_audio && volume != 0),
            audio_channel_config: channel_config,
            bitrate,
            audio_codec,
            selected_audio_tracks: cli_job_tracks.or_else(|| {
                audio_val
                    .and_then(|a| a.get("selectedAudioTracks"))
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_u64().map(|n| n as usize))
                            .collect()
                    })
            }),
            external_audio_paths: None,
        },
        audio_codec_skipped,
    )
}

async fn prepare_queue_item(
    app_handle: &AppHandle,
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
) -> Result<PreparedQueueItem, String> {
    let metadata = get_file_metadata(&item.path)?;
    let source_ext = extension_lower(&metadata.file_name);
    let hw_accel = item
        .cli_job
        .as_ref()
        .and_then(|j| j.use_hardware_acceleration)
        .unwrap_or(settings.use_hardware_acceleration);
    let retry_cpu = item
        .cli_job
        .as_ref()
        .and_then(|j| j.reach_target_sizes_without_acceleration)
        .unwrap_or(settings.retry_target_size_on_cpu);
    let cpu_threads = item.cli_job.as_ref().and_then(|j| j.cpu_threads);
    let cli_ext = item
        .cli_job
        .as_ref()
        .and_then(|j| j.convert_to_extension.as_deref())
        .map(str::to_ascii_lowercase);

    if item.sequence.is_some() {
        return prepare_sequence_item(
            item,
            settings,
            presets,
            &metadata,
            hw_accel,
            cpu_threads,
            cli_ext.as_deref(),
        )
        .await;
    }

    if INPUT_AUDIO_EXTENSIONS.contains(&source_ext.as_str()) {
        return prepare_audio_item(
            app_handle,
            item,
            settings,
            presets,
            &metadata,
            &source_ext,
            hw_accel,
            cpu_threads,
            cli_ext.as_deref(),
        )
        .await;
    }

    if INPUT_DOCUMENT_EXTENSIONS.contains(&source_ext.as_str()) {
        return prepare_document_item(
            item,
            settings,
            presets,
            &metadata,
            &source_ext,
            cli_ext.as_deref(),
        )
        .await;
    }

    if metadata.mime_type.starts_with("video") {
        return prepare_video_item(
            app_handle,
            item,
            settings,
            presets,
            &metadata,
            &source_ext,
            hw_accel,
            retry_cpu,
            cpu_threads,
            cli_ext.as_deref(),
        )
        .await;
    }

    prepare_image_item(
        app_handle,
        item,
        settings,
        presets,
        &metadata,
        &source_ext,
        cli_ext.as_deref(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn prepare_audio_item(
    app_handle: &AppHandle,
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
    metadata: &crate::core::domain::FileMetadata,
    source_ext: &str,
    hw_accel: bool,
    cpu_threads: Option<usize>,
    cli_ext: Option<&str>,
) -> Result<PreparedQueueItem, String> {
    let contract = queue_contract(item, "audio").cloned();
    let preset_id = if contract.is_some() {
        String::from("cli-contract")
    } else {
        queue_preset_id(item, "audio", settings, presets)
    };
    let preset: Option<StoredPreset> = if let Some(c) = &contract {
        Some(translate::contract_to_preset(String::from("cli-contract"), c))
    } else if preset_id != "standard" {
        presets.presets.iter().find(|p| p.id == preset_id).cloned()
    } else {
        None
    };

    let mut probe = FFPROBE::new(app_handle)?;
    let basic_info = probe.get_video_basic_info(&item.path).await.ok();
    let duration = basic_info.as_ref().and_then(|i| i.duration);

    let psettings = preset.as_ref().map(|p| &p.settings);
    let mut output_ext = cli_ext
        .map(str::to_string)
        .or_else(|| {
            psettings
                .and_then(|s| s.get("convertToExtension"))
                .and_then(|v| v.as_str())
                .filter(|s| *s != "-")
                .map(str::to_string)
        })
        .unwrap_or_else(|| get_audio_file_output_extension(source_ext).to_string());
    if !is_audio_output_ext(&output_ext) {
        output_ext = get_audio_file_output_extension(source_ext).to_string();
    }

    let quality = psettings
        .and_then(|s| s.get("quality"))
        .and_then(|v| v.as_u64())
        .unwrap_or(50) as u16;
    let should_use_target_size = psettings
        .and_then(|s| s.get("shouldUseTargetSize"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let target_size_mb = psettings
        .and_then(|s| s.get("targetSizeInMB"))
        .and_then(|v| v.as_f64())
        .unwrap_or(10.0);
    let speed = if psettings
        .and_then(|s| s.get("shouldEnableCustomSpeed"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        psettings
            .and_then(|s| s.get("customSpeed"))
            .and_then(|v| v.as_f64())
            .filter(|v| (*v - 1.0).abs() > f64::EPSILON)
            .map(|v| v as f32)
    } else {
        None
    };
    let mut strip_metadata = psettings
        .and_then(|s| s.get("shouldStripMetadata"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let (mut audio_config, _) = parse_audio_config_fields(
        psettings,
        None,
        Some(&output_ext),
        item.cli_job.as_ref().and_then(|j| j.selected_audio_tracks.clone()),
    );
    let edits = contract.as_ref().map(file_edits).unwrap_or_default();
    strip_metadata &= !edits.keep_metadata;
    let metadata_config = edits.metadata;

    let mut output_duration_ms = duration.unwrap_or(0.0) * 1000.0;
    if let Some(spd) = speed {
        output_duration_ms /= (spd as f64).clamp(0.25, 4.0);
    }

    let target_size = if should_use_target_size {
        if !planning::supports_audio_target_size(&output_ext, audio_config.audio_codec.as_deref()) {
            return Err(String::from("Target size is not supported for lossless audio."));
        }
        let streams = probe.get_audio_streams(&item.path).await.ok();
        let stream = streams.as_ref().and_then(|s| s.first());
        let sample_rate = stream.and_then(|s| s.sample_rate.parse::<u32>().ok());
        let channels = if audio_config
            .audio_channel_config
            .as_ref()
            .and_then(|c| c.channel_layout.as_deref())
            == Some("mono")
        {
            Some(1)
        } else {
            stream.and_then(|s| s.channels.parse::<u32>().ok())
        };
        let plan = plan_audio_target_size(
            target_size_mb,
            output_duration_ms / 1000.0,
            &output_ext,
            audio_config.audio_codec.as_deref(),
            sample_rate,
            channels,
        )
        .ok_or_else(|| String::from("Audio duration is unknown for target size."))?;
        if plan.is_too_small {
            return Err(format!(
                "Target size is too small (minimum {:.1} MB).",
                plan.minimum_size_in_mb
            ));
        }
        if audio_config.volume != 0 {
            audio_config.bitrate = Some(plan.bitrate);
        }
        Some(TargetSize {
            size_in_bytes: plan.size_in_bytes,
            video_bitrate: 0,
            audio_bitrate: Some(plan.bitrate),
            retry_on_cpu: false,
            quality_first: false,
        })
    } else {
        None
    };

    let (preset_output, preset_name) = resolve_output_for_item(&preset, &preset_id, contract.as_ref(), settings, presets);

    Ok(PreparedQueueItem {
        media_config: MediaItemConfig {
            video_config: Some(VideoCompressionConfig {
                video_id: item.id.clone(),
                video_path: item.path.clone(),
                convert_to_extension: output_ext,
                preset_name: Some(String::from("ironclad")),
                audio_config,
                quality,
                dimensions: None,
                fps: None,
                video_codec: None,
                transform_history: None,
                watermark: None,
                strip_metadata: Some(strip_metadata),
                metadata_config,
                custom_thumbnail_path: None,
                should_enable_custom_thumbnail: None,
                trim_segments: item.cli_job.as_ref().and_then(|job| job.trim_segments.clone()),
                subtitles_config: None,
                speed,
                target_size,
                dynamic_range: None,
                use_hardware_acceleration: Some(hw_accel),
                cpu_threads,
                clips: None,
                sequence: None,
            }),
            image_config: None,
            document_config: None,
        },
        original_name: metadata.file_name.clone(),
        source_extension: source_ext.to_string(),
        original_size: metadata.size,
        output_duration_ms,
        media_type: "audio",
        preset_id,
        preset_output,
        preset_name,
        contract: effective_queue_contract(contract.as_ref(), preset.as_ref(), "audio", cli_ext),
    })
}

/// Prepares a folded image sequence as a video item: quality encoding with the frames as input,
/// without audio, trim, transforms, subtitles, dynamic range or target size.
async fn prepare_sequence_item(
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
    metadata: &crate::core::domain::FileMetadata,
    hw_accel: bool,
    cpu_threads: Option<usize>,
    cli_ext: Option<&str>,
) -> Result<PreparedQueueItem, String> {
    let sequence = item
        .sequence
        .as_ref()
        .ok_or_else(|| String::from("Missing image sequence."))?;
    let contract = queue_contract(item, "video").cloned();
    let preset_id = if contract.is_some() {
        String::from("cli-contract")
    } else {
        queue_preset_id(item, "video", settings, presets)
    };
    let preset: Option<StoredPreset> = if let Some(c) = &contract {
        Some(translate::contract_to_preset(String::from("cli-contract"), c))
    } else if preset_id != "standard" {
        presets.presets.iter().find(|p| p.id == preset_id).cloned()
    } else {
        None
    };
    let psettings = preset.as_ref().map(|p| &p.settings);
    let mut convert_to_ext = cli_ext
        .map(str::to_string)
        .or_else(|| {
            psettings
                .and_then(|s| s.get("convertToExtension"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| String::from("mp4"));
    if convert_to_ext == "-" || is_audio_output_ext(&convert_to_ext) {
        convert_to_ext = String::from("mp4");
    }
    let quality = psettings
        .and_then(|s| s.get("quality"))
        .and_then(|v| v.as_u64())
        .unwrap_or(50) as u16;
    let speed = psettings
        .and_then(|s| s.get("shouldEnableCustomSpeed"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        .then(|| {
            psettings
                .and_then(|s| s.get("customSpeed"))
                .and_then(|v| v.as_f64())
                .filter(|v| (*v - 1.0).abs() > f64::EPSILON)
                .map(|v| v as f32)
        })
        .flatten();
    let strip_metadata = psettings
        .and_then(|s| s.get("shouldStripMetadata"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let fps = sequence
        .fps
        .parse::<f64>()
        .unwrap_or(crate::core::sequence::DEFAULT_INPUT_FPS);
    let duration = sequence.frame_count as f64 / fps.max(0.001);
    let mut output_duration_ms = duration * 1000.0;
    if let Some(spd) = speed {
        output_duration_ms /= (spd as f64).clamp(0.25, 4.0);
    }
    if convert_to_ext == "gif" {
        output_duration_ms *= 2.0;
    }
    let dims = image::image_dimensions(&item.path)
        .ok()
        .map(|(w, h)| (w as f64, h as f64));
    let final_dimensions = psettings
        .and_then(|s| s.get("resolution"))
        .and_then(|v| v.as_f64())
        .filter(|r| *r > 0.0)
        .and_then(|res| dims.and_then(|d| longer_side_dimensions(d, res)));
    let clips = if psettings
        .and_then(|s| s.get("shouldEnableClips"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && convert_to_ext != "gif"
    {
        let mode = psettings
            .and_then(|s| s.get("clipsMode"))
            .and_then(|v| v.as_str())
            .unwrap_or("count");
        let clip_duration = if mode == "count" {
            let count = psettings
                .and_then(|s| s.get("clipCount"))
                .and_then(|v| v.as_u64())
                .unwrap_or(2)
                .max(2) as f64;
            (output_duration_ms / 1000.0) / count
        } else {
            psettings
                .and_then(|s| s.get("clipLengthInSeconds"))
                .and_then(|v| v.as_f64())
                .unwrap_or(60.0)
        };
        if clip_duration >= 1.0 && (output_duration_ms / 1000.0) > clip_duration {
            Some(VideoClipsConfig {
                duration_seconds: clip_duration,
            })
        } else {
            None
        }
    } else {
        None
    };
    let original_size = sequence
        .frames
        .as_ref()
        .map(|frames| {
            frames
                .iter()
                .filter_map(|path| std::fs::metadata(path).ok())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(metadata.size);
    let (preset_output, preset_name) =
        resolve_output_for_item(&preset, &preset_id, contract.as_ref(), settings, presets);

    Ok(PreparedQueueItem {
        media_config: MediaItemConfig {
            video_config: Some(VideoCompressionConfig {
                video_id: item.id.clone(),
                video_path: item.path.clone(),
                convert_to_extension: convert_to_ext,
                preset_name: Some(String::from("ironclad")),
                audio_config: AudioConfig {
                    volume: 0,
                    audio_channel_config: None,
                    bitrate: None,
                    audio_codec: None,
                    selected_audio_tracks: None,
                    external_audio_paths: None,
                    denoise_voice: None,
                },
                quality,
                dimensions: final_dimensions,
                fps: None,
                video_codec: None,
                transform_history: None,
                watermark: None,
                strip_metadata: Some(strip_metadata),
                metadata_config: None,
                custom_thumbnail_path: None,
                should_enable_custom_thumbnail: None,
                trim_segments: None,
                subtitles_config: None,
                speed,
                target_size: None,
                dynamic_range: None,
                use_hardware_acceleration: Some(hw_accel),
                cpu_threads,
                clips,
                sequence: Some(sequence.clone()),
            }),
            image_config: None,
            document_config: None,
        },
        original_name: metadata.file_name.clone(),
        source_extension: extension_lower(&metadata.file_name),
        original_size,
        output_duration_ms,
        media_type: "video",
        preset_id,
        preset_output,
        preset_name,
        contract: effective_queue_contract(contract.as_ref(), preset.as_ref(), "video", cli_ext),
    })
}

#[allow(clippy::too_many_arguments)]
async fn prepare_video_item(
    app_handle: &AppHandle,
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
    metadata: &crate::core::domain::FileMetadata,
    source_ext: &str,
    hw_accel: bool,
    retry_cpu: bool,
    cpu_threads: Option<usize>,
    cli_ext: Option<&str>,
) -> Result<PreparedQueueItem, String> {
    let contract = queue_contract(item, "video").cloned();
    let preset_id = if contract.is_some() {
        String::from("cli-contract")
    } else {
        queue_preset_id(item, "video", settings, presets)
    };
    let preset: Option<StoredPreset> = if let Some(c) = &contract {
        Some(translate::contract_to_preset(String::from("cli-contract"), c))
    } else if preset_id != "standard" {
        presets.presets.iter().find(|p| p.id == preset_id).cloned()
    } else {
        None
    };

    let mut probe = FFPROBE::new(app_handle)?;
    let basic_info = probe.get_video_basic_info(&item.path).await?;
    let dims = basic_info
        .dimensions
        .filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0);
    let source_fps = basic_info.fps.map(|f| f as f64);
    let duration = basic_info.duration;

    let has_audio = if preset.is_some() || contract.is_some() {
        probe
            .get_audio_streams(&item.path)
            .await
            .ok()
            .map(|streams| !streams.is_empty())
    } else {
        None
    };

    let psettings = preset.as_ref().map(|p| &p.settings);
    let mut convert_to_ext = cli_ext
        .map(str::to_string)
        .or_else(|| {
            psettings
                .and_then(|s| s.get("convertToExtension"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| String::from("-"));

    if has_audio == Some(false) && is_audio_output_ext(&convert_to_ext) {
        convert_to_ext = String::from("-");
    }
    if convert_to_ext == "-" {
        if VIDEO_WRITABLE_EXTENSIONS.contains(&source_ext) {
            convert_to_ext = source_ext.to_string();
        } else {
            convert_to_ext = source_ext.to_string();
        }
    }
    let container = get_output_video_container(&convert_to_ext, source_ext);

    let should_disable_compression = psettings
        .and_then(|s| s.get("shouldDisableCompression"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let quality = psettings
        .and_then(|s| s.get("quality"))
        .and_then(|v| v.as_u64())
        .unwrap_or(50) as u16;
    let should_use_target_size = psettings
        .and_then(|s| s.get("shouldUseTargetSize"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let target_size_mb = psettings
        .and_then(|s| s.get("targetSizeInMB"))
        .and_then(|v| v.as_f64())
        .unwrap_or(10.0);

    let mut video_codec = if psettings
        .and_then(|s| s.get("shouldEnableCustomVideoCodec"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        psettings
            .and_then(|s| s.get("customVideoCodec"))
            .and_then(|v| v.as_str())
            .filter(|s| *s != "-" && !s.is_empty())
            .map(str::to_string)
    } else {
        None
    };
    if let Some(codec) = video_codec.as_deref() {
        if let Some(public) = spec::internal_to_video_codec(codec) {
            if !spec::is_video_codec_compatible(public, &container) {
                video_codec = None;
            }
        }
    }

    let custom_fps = if psettings
        .and_then(|s| s.get("shouldEnableCustomFPS"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        psettings
            .and_then(|s| s.get("customFPS"))
            .and_then(|v| v.as_u64())
            .map(|f| f as f64)
    } else {
        None
    };

    let speed = if psettings
        .and_then(|s| s.get("shouldEnableCustomSpeed"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        psettings
            .and_then(|s| s.get("customSpeed"))
            .and_then(|v| v.as_f64())
            .filter(|v| (*v - 1.0).abs() > f64::EPSILON)
            .map(|v| v as f32)
    } else {
        None
    };

    let mut strip_metadata = psettings
        .and_then(|s| s.get("shouldStripMetadata"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let dynamic_range = parse_dynamic_range(psettings.and_then(|s| s.get("dynamicRange")));

    let transform_history: Option<MediaTransformHistory> = if !is_audio_output_ext(&convert_to_ext) {
        psettings
            .and_then(|s| s.get("transform"))
            .and_then(parse_portable_transform)
            .and_then(|portable| {
                let (w, h) = dims?;
                get_transforms_for_media(&portable, w, h).map(|resolved| resolved.transform_history)
            })
    } else {
        None
    };

    let preset_resolution = psettings
        .and_then(|s| s.get("resolution"))
        .and_then(|v| v.as_f64())
        .filter(|r| *r > 0.0);
    let out_dims_after_transform =
        dims.map(|d| transformed_dimensions(d, transform_history.as_deref()));
    let mut final_dimensions = preset_resolution
        .and_then(|res| out_dims_after_transform.and_then(|d| longer_side_dimensions(d, res)));

    let (mut audio_config, _) = parse_audio_config_fields(
        psettings,
        has_audio,
        Some(&container),
        item.cli_job.as_ref().and_then(|j| j.selected_audio_tracks.clone()),
    );

    let edits = contract.as_ref().map(file_edits).unwrap_or_default();
    strip_metadata &= !edits.keep_metadata;
    let metadata_config = edits.metadata;
    let custom_thumbnail_path = edits.thumbnail;
    let should_enable_custom_thumbnail = custom_thumbnail_path.as_ref().map(|_| true);
    let subtitles_config = edits.subtitles;
    let watermark = edits.watermark.filter(|_| !is_audio_output_ext(&convert_to_ext));

    let mut output_duration_ms = duration.unwrap_or(0.0) * 1000.0;
    if let Some(spd) = speed {
        output_duration_ms /= (spd as f64).clamp(0.25, 4.0);
    }
    if convert_to_ext == "gif" {
        output_duration_ms *= 2.0;
    }

    let clips = if psettings
        .and_then(|s| s.get("shouldEnableClips"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && convert_to_ext != "gif"
        && !is_audio_output_ext(&convert_to_ext)
    {
        let mode = psettings
            .and_then(|s| s.get("clipsMode"))
            .and_then(|v| v.as_str())
            .unwrap_or("count");
        let clip_duration = if mode == "count" {
            let count = psettings
                .and_then(|s| s.get("clipCount"))
                .and_then(|v| v.as_u64())
                .unwrap_or(2)
                .max(2) as f64;
            (output_duration_ms / 1000.0) / count
        } else {
            psettings
                .and_then(|s| s.get("clipLengthInSeconds"))
                .and_then(|v| v.as_f64())
                .unwrap_or(60.0)
        };
        if clip_duration >= 1.0 && (output_duration_ms / 1000.0) > clip_duration {
            Some(VideoClipsConfig {
                duration_seconds: clip_duration,
            })
        } else {
            None
        }
    } else {
        None
    };

    let mut final_fps = custom_fps.map(|f| (f.round() as u32).to_string());
    let mut target_size: Option<TargetSize> = None;

    if should_use_target_size && convert_to_ext != "gif" {
        if is_audio_output_ext(&convert_to_ext) {
            if !planning::supports_audio_target_size(
                &convert_to_ext,
                audio_config.audio_codec.as_deref(),
            ) {
                return Err(String::from("Target size is not supported for lossless audio."));
            }
            let streams = probe.get_audio_streams(&item.path).await.ok();
            let stream = streams.as_ref().and_then(|s| s.first());
            let sample_rate = stream.and_then(|s| s.sample_rate.parse::<u32>().ok());
            let channels = if audio_config
                .audio_channel_config
                .as_ref()
                .and_then(|c| c.channel_layout.as_deref())
                == Some("mono")
            {
                Some(1)
            } else {
                stream.and_then(|s| s.channels.parse::<u32>().ok())
            };
            let plan = plan_audio_target_size(
                target_size_mb,
                output_duration_ms / 1000.0,
                &convert_to_ext,
                audio_config.audio_codec.as_deref(),
                sample_rate,
                channels,
            )
            .ok_or_else(|| String::from("Audio duration is unknown for target size."))?;
            if plan.is_too_small {
                return Err(format!(
                    "Target size is too small (minimum {:.1} MB).",
                    plan.minimum_size_in_mb
                ));
            }
            if audio_config.volume != 0 {
                audio_config.bitrate = Some(plan.bitrate);
            }
            target_size = Some(TargetSize {
                size_in_bytes: plan.size_in_bytes,
                video_bitrate: 0,
                audio_bitrate: Some(plan.bitrate),
                retry_on_cpu: false,
                quality_first: false,
            });
        } else if let (Some(dur), Some(base_dims)) = (duration.filter(|d| *d > 0.0), out_dims_after_transform) {
            let plan_dims = final_dimensions.unwrap_or(base_dims);
            let plan_fps = match custom_fps {
                Some(cf) => Some(source_fps.map_or(cf, |sf| cf.min(sf))),
                None => source_fps,
            };
            let plan_codec = video_codec.clone().or_else(|| {
                if container == "webm" {
                    Some(String::from("libvpx-vp9"))
                } else {
                    None
                }
            });
            let track_count = if audio_config.volume == 0 {
                0
            } else if has_audio == Some(false) {
                0
            } else {
                1
            };
            let quality_cfg = VideoCompressionConfig {
                video_id: item.id.clone(),
                video_path: item.path.clone(),
                convert_to_extension: convert_to_ext.clone(),
                preset_name: Some(String::from("ironclad")),
                audio_config: audio_config.clone(),
                quality,
                dimensions: final_dimensions,
                fps: final_fps.clone(),
                video_codec: video_codec.clone(),
                transform_history: transform_history.clone(),
                watermark: watermark.clone(),
                strip_metadata: Some(strip_metadata),
                metadata_config: metadata_config.clone(),
                custom_thumbnail_path: custom_thumbnail_path.clone(),
                should_enable_custom_thumbnail,
                trim_segments: item.cli_job.as_ref().and_then(|job| job.trim_segments.clone()),
                subtitles_config: subtitles_config.clone(),
                speed,
                target_size: None,
                dynamic_range: dynamic_range.clone(),
                use_hardware_acceleration: Some(hw_accel),
                cpu_threads,
                clips: None,
                sequence: None,
            };
            let est_size = estimate_quality_size_cached(
                app_handle,
                &quality_cfg,
                dur,
                hw_accel,
                cpu_threads,
            )
            .await;

            let plan = plan_video_target_size(&VideoTargetSizeInput {
                target_size_in_mb: target_size_mb,
                duration_in_seconds: output_duration_ms / 1000.0,
                width: plan_dims.0,
                height: plan_dims.1,
                fps: plan_fps,
                source_size_in_bytes: Some(metadata.size),
                source_duration_in_seconds: Some(dur),
                audio_track_count: track_count,
                audio_bitrate: audio_config.bitrate,
                video_codec: plan_codec,
                quality_size_in_bytes: est_size,
            });
            if !plan.fits_at_quality {
                if plan.is_resolution_lowered {
                    final_dimensions = Some((plan.dimensions[0] as f64, plan.dimensions[1] as f64));
                }
                if let Some(fps_val) = plan.fps {
                    final_fps = Some((fps_val.round() as u32).to_string());
                }
                if audio_config.volume != 0 {
                    if let Some(ab) = plan.audio_bitrate {
                        audio_config.bitrate = Some(ab);
                    }
                }
            }
            target_size = Some(TargetSize {
                size_in_bytes: plan.size_in_bytes,
                video_bitrate: plan.video_bitrate,
                audio_bitrate: None,
                retry_on_cpu: hw_accel && retry_cpu,
                quality_first: plan.fits_at_quality,
            });
        }
    }

    let (effective_preset_name, effective_quality) =
        if is_audio_output_ext(&convert_to_ext) || target_size.is_some() || !should_disable_compression {
            (Some(String::from("ironclad")), quality)
        } else {
            (None, 101)
        };

    let (preset_output, preset_name) =
        resolve_output_for_item(&preset, &preset_id, contract.as_ref(), settings, presets);

    Ok(PreparedQueueItem {
        media_config: MediaItemConfig {
            video_config: Some(VideoCompressionConfig {
                video_id: item.id.clone(),
                video_path: item.path.clone(),
                convert_to_extension: convert_to_ext,
                preset_name: effective_preset_name,
                audio_config,
                quality: effective_quality,
                dimensions: final_dimensions,
                fps: final_fps,
                video_codec,
                transform_history,
                watermark,
                strip_metadata: Some(strip_metadata),
                metadata_config,
                custom_thumbnail_path,
                should_enable_custom_thumbnail,
                trim_segments: item.cli_job.as_ref().and_then(|job| job.trim_segments.clone()),
                subtitles_config,
                speed,
                target_size,
                dynamic_range,
                use_hardware_acceleration: Some(hw_accel),
                cpu_threads,
                clips,
                sequence: None,
            }),
            image_config: None,
            document_config: None,
        },
        original_name: metadata.file_name.clone(),
        source_extension: source_ext.to_string(),
        original_size: metadata.size,
        output_duration_ms,
        media_type: "video",
        preset_id,
        preset_output,
        preset_name,
        contract: effective_queue_contract(contract.as_ref(), preset.as_ref(), "video", cli_ext),
    })
}

async fn prepare_image_item(
    app_handle: &AppHandle,
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
    metadata: &crate::core::domain::FileMetadata,
    source_ext: &str,
    cli_ext: Option<&str>,
) -> Result<PreparedQueueItem, String> {
    if crate::core::image_info::ImageInfo::is_animated_webp(&item.path) {
        return Err(String::from("Animated WebP images are not supported."));
    }
    let contract = queue_contract(item, "image").cloned();
    let preset_id = if contract.is_some() {
        String::from("cli-contract")
    } else {
        queue_preset_id(item, "image", settings, presets)
    };
    let preset: Option<StoredPreset> = if let Some(c) = &contract {
        Some(translate::contract_to_preset(String::from("cli-contract"), c))
    } else if preset_id != "standard" {
        presets.presets.iter().find(|p| p.id == preset_id).cloned()
    } else {
        None
    };

    let dims = if source_ext == "svg" {
        get_svg_dimension(&item.path).ok()
    } else {
        get_image_dimension(&item.path).ok()
    }
    .filter(|(w, h)| *w > 0 && *h > 0)
    .map(|(w, h)| (w as f64, h as f64));

    let dynamic_range_info = Box::pin(inspect_source(app_handle, &item.path, None, &[]))
        .await
        .ok()
        .map(|(info, _)| info);

    let psettings = preset.as_ref().map(|p| &p.settings);
    let mut convert_to_ext = cli_ext
        .map(str::to_string)
        .or_else(|| {
            psettings
                .and_then(|s| s.get("convertToExtension"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| String::from("-"));

    if source_ext == "gif" {
        convert_to_ext = String::from("-");
    } else if IMAGE_INPUT_ONLY_EXTENSIONS.contains(&source_ext) && convert_to_ext == "-" {
        convert_to_ext = String::from("png");
    }

    let image_output = if convert_to_ext == "-" {
        source_ext.to_string()
    } else {
        convert_to_ext.clone()
    };

    let requested_dr = parse_dynamic_range(psettings.and_then(|s| s.get("dynamicRange")));
    let image_op =
        image_dynamic_range_operation(requested_dr.as_ref(), dynamic_range_info.as_ref(), &image_output);

    let transform_history: Option<MediaTransformHistory> =
        if source_ext != "svg" && image_output != "svg" {
            psettings
                .and_then(|s| s.get("transform"))
                .and_then(parse_portable_transform)
                .and_then(|portable| {
                    let (w, h) = dims?;
                    get_transforms_for_media(&portable, w, h)
                        .map(|resolved| resolved.transform_history)
                })
        } else {
            None
        };

    let dims_after_transform =
        dims.map(|d| transformed_dimensions(d, transform_history.as_deref()));
    let preset_resolution = psettings
        .and_then(|s| s.get("resolution"))
        .and_then(|v| v.as_f64())
        .filter(|r| *r > 0.0);
    let output_dimensions = if source_ext != "svg" && image_output != "svg" {
        preset_resolution.and_then(|res| {
            dims_after_transform.and_then(|d| longer_side_dimensions(d, res))
        })
    } else {
        None
    };

    let preset_lossless = psettings
        .and_then(|s| s.get("isLossless"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let image_is_lossless = (preset_lossless
        && !is_hdr_jpeg_output(&image_output, image_op.as_ref(), dynamic_range_info.as_ref()))
        || is_hdr_png_output(&image_output, image_op.as_ref(), dynamic_range_info.as_ref());
    let quality = if image_is_lossless {
        100
    } else {
        psettings
            .and_then(|s| s.get("quality"))
            .and_then(|v| v.as_u64())
            .unwrap_or(50) as u8
    };
    let strip_metadata = psettings
        .and_then(|s| s.get("shouldStripMetadata"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let svg_scale_factor = psettings
        .and_then(|s| s.get("svgScaleFactor"))
        .and_then(|v| v.as_f64())
        .map(|v| v as f32);
    let svg_config = if psettings
        .and_then(|s| s.get("shouldEnableAdvancedSvgSetting"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        psettings
            .and_then(|s| s.get("svgConfig"))
            .and_then(|v| serde_json::from_value::<SvgConfig>(v.clone()).ok())
    } else {
        None
    };

    let should_use_target_size = psettings
        .and_then(|s| s.get("shouldUseTargetSize"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let target_size = if should_use_target_size
        && supports_image_target_size(Some(source_ext), Some(&convert_to_ext))
    {
        let kb = psettings
            .and_then(|s| s.get("targetSizeInKB"))
            .and_then(|v| v.as_f64())
            .unwrap_or(500.0);
        Some(ImageTargetSize {
            size_in_bytes: (kb * 1000.0).round() as u64,
            dimensions: output_dimensions.or(dims_after_transform),
        })
    } else {
        None
    };

    let watermark = if image_output != "svg" {
        contract
            .as_ref()
            .and_then(|c| file_edits(c).watermark)
    } else {
        None
    };

    let (preset_output, preset_name) =
        resolve_output_for_item(&preset, &preset_id, contract.as_ref(), settings, presets);

    Ok(PreparedQueueItem {
        media_config: MediaItemConfig {
            video_config: None,
            image_config: Some(ImageCompressionConfig {
                hdr_jpeg_base_path: None,
                dynamic_range: image_op,
                image_id: item.id.clone(),
                image_path: item.path.clone(),
                convert_to_extension: image_output,
                svg_scale_factor,
                is_lossless: Some(image_is_lossless),
                quality,
                strip_metadata: Some(strip_metadata),
                svg_config,
                dimensions: output_dimensions,
                transform_history,
                watermark,
                target_size,
            }),
            document_config: None,
        },
        original_name: metadata.file_name.clone(),
        source_extension: source_ext.to_string(),
        original_size: metadata.size,
        output_duration_ms: 0.0,
        media_type: "image",
        preset_id,
        preset_output,
        preset_name,
        contract: effective_queue_contract(contract.as_ref(), preset.as_ref(), "image", cli_ext),
    })
}

/// One-shot document metadata (`settings.metadata.set`); presets never carry it
fn document_metadata_from_contract(contract: Option<&Value>) -> Option<DocumentMetadataConfig> {
    let set = contract?["settings"]["metadata"]["set"].as_object()?;
    let opt_str = |key: &str| {
        set.get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Some(DocumentMetadataConfig {
        title: opt_str("title"),
        author: opt_str("author"),
        subject: opt_str("subject"),
        keywords: opt_str("keywords"),
    })
}

async fn prepare_document_item(
    item: &DropQueueItem,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
    metadata: &crate::core::domain::FileMetadata,
    source_ext: &str,
    cli_ext: Option<&str>,
) -> Result<PreparedQueueItem, String> {
    let contract = queue_contract(item, "document").cloned();
    let (preset_id, preset) = if let Some(ref c) = contract {
        let mut p = translate::contract_to_preset(String::from("contract"), c);
        if let Some(ext) = cli_ext.filter(|e| !e.is_empty()) {
            if let Some(obj) = p.settings.as_object_mut() {
                obj.insert(String::from("convertToExtension"), Value::String(ext.to_string()));
            }
        }
        (String::from("contract"), Some(p))
    } else {
        let pid = queue_preset_id(item, "document", settings, presets);
        let p = if pid == "standard" {
            None
        } else {
            presets.presets.iter().find(|p| p.id == pid).cloned()
        };
        (pid, p)
    };

    let psettings = preset.as_ref().map(|p| &p.settings);
    let convert_to_ext = cli_ext
        .map(str::to_string)
        .or_else(|| {
            psettings
                .and_then(|s| s.get("convertToExtension"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| String::from("-"));

    // Validate explicit Office format requests.
    let contract_format = contract
        .as_ref()
        .and_then(|c| c["settings"]["format"].as_str())
        .filter(|format| !format.is_empty());
    if let Some(requested) = contract_format.or(cli_ext) {
        if let Some(message) = crate::core::ooxml::office_conversion_error(source_ext, requested) {
            return Err(message);
        }
    }

    let document_output = crate::core::document::document_output_extension(source_ext, &convert_to_ext);
    let mut history_contract =
        effective_queue_contract(contract.as_ref(), preset.as_ref(), "document", cli_ext);
    if crate::core::ooxml::is_ooxml_extension(source_ext) {
        history_contract["settings"]["format"] = if document_output == "pdf" || crate::core::contract::spec::is_document_image_format(&document_output) {
            Value::String(document_output.clone())
        } else {
            Value::Null
        };
    }

    if document_output != "pdf" && history_contract["settings"]["modify"]["split"] == true {
        if contract.is_some() {
            return Err("Splitting requires PDF output.".into());
        }
        // A reusable same-as-input preset only splits inputs that resolve to PDF.
        if let Some(edits) = history_contract["settings"]["modify"].as_object_mut() {
            edits.remove("split");
        }
    }
    let edits = &history_contract["settings"]["modify"];
    if (edits["pages"].is_array() || edits["rotate"].is_object()) && document_output != "pdf"
        && !crate::core::contract::spec::is_document_image_format(&document_output)
    {
        return Err("Page changes require PDF or image output.".into());
    }
    let merge_inputs = item.cli_job.as_ref().map(|j| j.merge_inputs.clone()).unwrap_or_default();
    let mut original_size = metadata.size;
    if !merge_inputs.is_empty() {
        original_size = 0;
        for path in &merge_inputs {
            original_size += tokio::fs::metadata(path).await.map_err(|e| e.to_string())?.len();
        }
    }
    let shared = translate::document_config(
        psettings.unwrap_or(&Value::Null), source_ext, &document_output,
    );

    let (preset_output, preset_name) =
        resolve_output_for_item(&preset, &preset_id, contract.as_ref(), settings, presets);

    Ok(PreparedQueueItem {
        media_config: MediaItemConfig {
            video_config: None,
            image_config: None,
            document_config: Some(DocumentCompressionConfig {
                document_id: item.id.clone(),
                document_path: item.path.clone(),
                metadata: document_metadata_from_contract(contract.as_ref()),
                selected_pages: serde_json::from_value(edits["pages"].clone()).ok(),
                page_rotations: serde_json::from_value(edits["rotate"].clone()).ok(),
                merge_inputs,
                ..shared
            }),
        },
        original_name: metadata.file_name.clone(),
        source_extension: source_ext.to_string(),
        original_size,
        output_duration_ms: 0.0,
        media_type: "document",
        preset_id,
        preset_output,
        preset_name,
        contract: history_contract,
    })
}

fn resolve_output_for_item(
    preset: &Option<StoredPreset>,
    preset_id: &str,
    contract: Option<&Value>,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
) -> (ResolvedPresetOutput, Option<String>) {
    if let Some(c) = contract {
        let mut fake_presets = presets.clone();
        if let Some(p) = preset {
            fake_presets.presets.push(p.clone());
        }
        let resolved = resolve_preset_output(Some(preset_id), &fake_presets, settings);
        let name = c["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Custom contract")
            .to_string();
        (resolved, Some(name))
    } else {
        let resolved = resolve_preset_output(Some(preset_id), presets, settings);
        (resolved, None)
    }
}

async fn estimate_quality_size_cached(
    app_handle: &AppHandle,
    config: &VideoCompressionConfig,
    duration: f64,
    hw_accel: bool,
    cpu_threads: Option<usize>,
) -> Option<u64> {
    let mut key_val = serde_json::to_value(config).ok()?;
    if let Some(obj) = key_val.as_object_mut() {
        obj.remove("videoId");
        obj.insert(String::from("useHardwareAcceleration"), json!(hw_accel));
    }
    let key = key_val.to_string();
    if let Ok(cache) = quality_estimates().lock() {
        if let Some(&cached) = cache.get(&key) {
            return Some(cached);
        }
    }
    let mut ffmpeg = FFMPEG::new(app_handle)
        .ok()?
        .with_hardware_acceleration(Some(hw_accel))
        .with_cpu_thread_limit(cpu_threads);
    let est = ffmpeg
        .estimate_video_size(&format!("estimate-{}", nanoid!()), config, duration)
        .await
        .ok()?;
    if let Ok(mut cache) = quality_estimates().lock() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(key, est);
    }
    Some(est)
}

#[derive(Clone)]
struct OutputFileEntry {
    path: String,
    size: u64,
    file_name: String,
}

// Keep page order across retries, even when the first page fails.
#[derive(Clone, Debug)]
pub(crate) struct PageRetry {
    history_id: String,
    pages: Vec<PageSave>,
    file_dates: Option<SourceStamp>,
    trash_source: Option<(String, SourceStamp)>,
}

#[derive(Clone, Debug)]
enum PageSave {
    Pending { source: String, destination: String },
    Saved(String),
}

impl PageRetry {
    async fn save(&mut self, app: &AppHandle) -> DropQueueItemUpdate {
        let mut pending = Vec::new();
        let mut saved = Vec::new();
        for page in &mut self.pages {
            if let PageSave::Pending { source, destination } = page {
                match move_file(app.clone(), source, destination, None, self.file_dates).await {
                    Ok(result) => *page = PageSave::Saved(result.path),
                    Err(_) => pending.push(source.clone()),
                }
            }
            if let PageSave::Saved(path) = page {
                saved.push(path.clone());
            }
        }
        let failed = !pending.is_empty();
        let requested = self.trash_source.is_some();
        let replaced = !failed && self.trash_source.take().is_some_and(|(src, stamp)| {
            if !SourceStamp::eligible(Path::new(&src), Some(stamp)) { return false; }
            crate::sys::fs_ops::trash_after_save(Path::new(&src), &saved.iter().map(Path::new).collect::<Vec<_>>())
        });
        DropQueueItemUpdate {
            replaced_original: Some(replaced),
            status: Some(if failed { DropQueueItemStatus::Failed } else { DropQueueItemStatus::Done }),
            progress: Some(100.0),
            saved_path: saved.first().cloned(),
            saved_paths: Some(saved),
            output_paths: Some(pending),
            reason: if failed { Some("saveFailed".into()) } else {
                (requested && !replaced).then(|| "trashFailed".into())
            },
            message: if failed { Some(crate::i18n::t("queue.saveFailed").to_owned()) } else {
                (requested && !replaced).then(|| crate::i18n::t("settings.output.saving.replaceOriginal.failed").to_owned())
            },
            page_retry: failed.then(|| self.clone()),
            ..Default::default()
        }
    }
}

enum SaveOutcome {
    Pages(Box<DropQueueItemUpdate>),
    Saved {
        saved_paths: Vec<String>,
        replaced_original: bool,
        trash_failed: bool,
    },
    SkippedLarger,
    NoSaveLocation,
    Failed,
}

fn document_page_entries(pages: &[DocumentPageOutput], original_stem: &str) -> Vec<OutputFileEntry> {
    pages
        .iter()
        .map(|page| {
            let ext = std::path::Path::new(&page.file_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string();
            let page_number = if page.original_page > 0 {
                page.original_page
            } else {
                page.index
            };
            let suffix = if ext.is_empty() {
                format!(" - Page {page_number}")
            } else {
                format!(" - Page {page_number}.{ext}")
            };
            OutputFileEntry {
                path: page.file_path.clone(),
                size: page.file_metadata.as_ref().map(|m| m.size).unwrap_or(0),
                file_name: format!("{original_stem}{suffix}"),
            }
        })
        .collect()
}

fn preserve_file_dates(contract: &Value, merged: bool) -> bool {
    !merged && contract["settings"]["stripFileDates"] == false
}

async fn save_queue_outputs(
    app_handle: &AppHandle,
    item: &DropQueueItem,
    prepared: &PreparedQueueItem,
    outputs: &[OutputFileEntry],
    source_stamp: Option<SourceStamp>,
    page_history_id: Option<&str>,
    output_size: u64,
    settings: &DomainSettings,
    presets: &PresetsStoreData,
) -> SaveOutcome {
    let cli_job = item.cli_job.as_ref();
    let save_larger_outputs = cli_job
        .and_then(|j| j.skip_larger_outputs)
        .map(|skip| !skip)
        .unwrap_or(settings.save_larger_outputs);

    let cli_output_folder = cli_job
        .and_then(|j| j.output_folder.as_deref())
        .filter(|s| !s.is_empty());
    let save_location = if cli_output_folder.is_some() {
        SaveLocation::FixedFolder
    } else {
        prepared.preset_output.save_location
    };
    let save_folder = cli_output_folder
        .map(str::to_string)
        .or_else(|| prepared.preset_output.save_folder.clone());

    let output_template = if let Some(tpl) = cli_job.and_then(|j| j.file_name_template.as_deref()) {
        planning::sanitize_file_name_part(tpl)
    } else if let Some(prefix) = cli_job.and_then(|j| j.file_name_prefix.as_deref()) {
        planning::migrate_prefix_to_template(Some(&planning::sanitize_file_name_part(prefix)))
    } else {
        prepared.preset_output.file_name_template.clone()
    };

    let auto_savable = save_location == SaveLocation::SameFolder
        || (save_location == SaveLocation::FixedFolder
            && save_folder.as_deref().is_some_and(|f| !f.is_empty()));
    if !auto_savable {
        return SaveOutcome::NoSaveLocation;
    }

    let preserve_folder_structure = cli_job
        .and_then(|j| j.preserve_folder_structure)
        .unwrap_or(settings.preserve_folder_structure);
    let merged = cli_job.is_some_and(|job| !job.merge_inputs.is_empty());
    let file_dates = source_stamp.filter(|_| preserve_file_dates(&prepared.contract, merged));
    let replace_original_files = !merged
        && item.sequence.is_none()
        && cli_job
            .and_then(|j| j.replace_original_files)
            .unwrap_or(settings.replace_original_files);

    if !save_larger_outputs && prepared.original_size > 0 && output_size > prepared.original_size {
        return SaveOutcome::SkippedLarger;
    }
    if outputs.is_empty() {
        return SaveOutcome::Failed;
    }

    let is_fixed_folder = save_location == SaveLocation::FixedFolder;
    let base_dir = if is_fixed_folder {
        save_folder.unwrap_or_default()
    } else {
        Path::new(&item.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    };

    let mut destination_dir = PathBuf::from(&base_dir);
    if is_fixed_folder && preserve_folder_structure && !item.relative_dir.is_empty() {
        let mut parts = item.relative_dir.split('/');
        let top_folder = parts.next().unwrap_or("");
        if !top_folder.is_empty() {
            let key = format!("{}\n{}\n{}", item.group_id, base_dir, top_folder);
            let mut cache = top_folders_cache().lock().await;
            let dest_top = if let Some(existing) = cache.get(&key) {
                existing.clone()
            } else {
                let candidate = PathBuf::from(&base_dir)
                    .join(top_folder)
                    .to_string_lossy()
                    .to_string();
                let Ok(avail) = get_available_path(&candidate, true).await else {
                    return SaveOutcome::Failed;
                };
                if cache.len() > 256 {
                    cache.clear();
                }
                cache.insert(key, avail.clone());
                avail
            };
            drop(cache);
            let mut path = PathBuf::from(dest_top);
            for sub in parts {
                if !sub.is_empty() {
                    path.push(sub);
                }
            }
            destination_dir = path;
        }
    }

    let exact_file_name = if cli_output_folder.is_some() && outputs.len() == 1 {
        cli_job
            .and_then(|j| j.output_file_name.as_deref())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let template_preset_name = prepared
        .preset_name
        .clone()
        .unwrap_or_else(|| preset_name_for_template(Some(&prepared.preset_id), presets));

    let mut pages = Vec::new();
    let mut saved_paths = Vec::with_capacity(outputs.len());
    let mut replaced_original = false;
    let mut used_fallback = false;
    for file in outputs {
        let file_name = match exact_file_name {
            Some(exact) => exact.to_string(),
            None => apply_file_name_template(
                &file.file_name,
                Some(&output_template),
                Some(&template_preset_name),
            ),
        };
        let target_path = destination_dir.join(&file_name);
        if page_history_id.is_some() {
            pages.push(PageSave::Pending {
                source: file.path.clone(),
                destination: target_path.to_string_lossy().into_owned(),
            });
            continue;
        }
        let replace_arg = if replace_original_files && outputs.len() == 1 && SourceStamp::eligible(Path::new(&item.path), source_stamp) {
            Some(item.path.clone())
        } else {
            None
        };
        match move_file(
            app_handle.clone(),
            &file.path,
            &target_path.to_string_lossy(),
            replace_arg,
            file_dates,
        )
        .await
        {
            Ok(moved) => {
                saved_paths.push(moved.path);
                if moved.replaced_original {
                    replaced_original = true;
                }
            }
            Err(_) => {
                if is_fixed_folder {
                    return SaveOutcome::Failed;
                }
                let Ok(assets) = ensure_assets_dir(app_handle) else {
                    return SaveOutcome::Failed;
                };
                used_fallback = true;
                let fallback = assets.join(&file_name);
                let Ok(moved) = move_file(
                    app_handle.clone(),
                    &file.path,
                    &fallback.to_string_lossy(),
                    None,
                    file_dates,
                )
                .await
                else {
                    return SaveOutcome::Failed;
                };
                saved_paths.push(moved.path);
            }
        }
    }

    if let Some(id) = page_history_id {
        let mut retry = PageRetry {
            history_id: id.to_owned(), pages,
            file_dates,
            trash_source: source_stamp.filter(|_| replace_original_files).map(|stamp| (item.path.clone(), stamp)),
        };
        return SaveOutcome::Pages(Box::new(retry.save(app_handle).await));
    }
    if replace_original_files && outputs.len() > 1 && !used_fallback && saved_paths.len() == outputs.len() && SourceStamp::eligible(Path::new(&item.path), source_stamp) {
        replaced_original = crate::sys::fs_ops::trash_after_save(
            Path::new(&item.path), &saved_paths.iter().map(Path::new).collect::<Vec<_>>(),
        );
    }
    SaveOutcome::Saved {
        saved_paths,
        replaced_original,
        trash_failed: replace_original_files && !replaced_original,
    }
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn should_copy_drop_output(item: &DropQueueItem, settings: &DomainSettings) -> bool {
    settings.copy_output_to_clipboard && item.cli_job.is_none() && item.watch_folder_id.is_none()
}

async fn finish_page_save(
    app: &AppHandle,
    item: &DropQueueItem,
    settings: &DomainSettings,
    update: DropQueueItemUpdate,
) {
    if should_copy_drop_output(item, settings) && update.page_retry.is_none() {
        let files = update.saved_paths.iter().flatten()
            .map(|path| ClipboardFile { path: path.clone(), file_name: None })
            .collect();
        if let Err(err) = copy_files_to_clipboard(app.clone(), files).await {
            log::warn!("[clipboard] Could not copy output: {err}");
        }
    }
    drop_queue::update_item(app, &item.id, update);
}

async fn compress_queue_item(app_handle: &AppHandle, item: &DropQueueItem) -> bool {
    drop_queue::update_item(
        app_handle,
        &item.id,
        DropQueueItemUpdate {
            status: Some(DropQueueItemStatus::Compressing),
            progress: Some(0.0),
            ..Default::default()
        },
    );

    let settings = crate::core::settings::get(app_handle);
    if let Some(mut retry) = item.page_retry.clone() {
        let update = retry.save(app_handle).await;
        if let Some(path) = update.saved_path.as_ref() {
            history::set_history_output(app_handle.clone(), retry.history_id, path.clone(), item.output_size);
        }
        finish_page_save(app_handle, item, &settings, update).await;
        return item.cli_job.is_none();
    }
    let presets = crate::core::presets::get(app_handle);

    let source_stamp = SourceStamp::read(Path::new(&item.path));
    let prepared = match prepare_queue_item(app_handle, item, &settings, &presets).await {
        Ok(prep) => prep,
        Err(err) => {
            log::error!("[drop-queue] Could not prepare {}: {}", item.path, err);
            let is_denied = err.starts_with(PERMISSION_DENIED_ERROR);
            drop_queue::update_item(
                app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Failed),
                    message: Some(if is_denied {
                        String::from("CompressO isn't allowed to read this file.")
                    } else {
                        String::from("The media could not be compressed.")
                    }),
                    is_access_denied: Some(is_denied),
                    reason: Some(String::from(if is_denied {
                        "accessDenied"
                    } else {
                        "compressFailed"
                    })),
                    error: Some(err),
                    ..Default::default()
                },
            );
            return false;
        }
    };

    if !drop_queue::is_item_compressing(app_handle, &item.id) {
        return false;
    }

    drop_queue::update_item(
        app_handle,
        &item.id,
        DropQueueItemUpdate {
            original_size: Some(prepared.original_size),
            ..Default::default()
        },
    );

    let _progress_guard = {
        let app = app_handle.clone();
        let item_id = item.id.clone();
        let output_duration_ms = prepared.output_duration_ms;
        let last_progress = AtomicUsize::new(0);
        let event_id = app_handle.listen_any(
            CustomEvents::BatchMediaCompressionProgress.as_ref(),
            move |evt| {
                let Ok(payload) =
                    serde_json::from_str::<BatchMediaCompressionProgress>(evt.payload())
                else {
                    return;
                };
                if payload.batch_id != item_id {
                    return;
                }
                let raw_pct = match payload.media_progress {
                    MediaCompressionProgress::Video(v) => {
                        if output_duration_ms > 0.0 {
                            (parse_duration_ms(&v.current_duration) * 100.0) / output_duration_ms
                        } else {
                            0.0
                        }
                    }
                    MediaCompressionProgress::Image(img) => img.progress as f64,
                    MediaCompressionProgress::Document(doc) => doc.progress as f64,
                };
                let rounded = raw_pct.clamp(0.0, 99.0).floor() as usize;
                let prev = last_progress.load(Ordering::Relaxed);
                if rounded > prev
                    && last_progress
                        .compare_exchange(prev, rounded, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    drop_queue::update_item(
                        &app,
                        &item_id,
                        DropQueueItemUpdate {
                            progress: Some(rounded as f64),
                            ..Default::default()
                        },
                    );
                }
            },
        );
        EventListenerGuard::for_app(app_handle.clone(), event_id)
    };

    // Register before checking queue state so a cancel cannot fall into the
    // gap between claiming the item and starting the first encoder.
    let cancel = Arc::new(AtomicBool::new(false));
    let _cancel_guard = super::batch::watch_batch(app_handle, &item.id, cancel.clone());
    if !drop_queue::is_item_compressing(app_handle, &item.id) {
        return false;
    }
    let result = match compress_media_batch_headless(
        app_handle,
        item.id.clone(),
        vec![prepared.media_config.clone()],
        cancel,
        false,
    )
    .await
    {
        Ok(batch_res) => batch_res.results.get(&item.id).cloned(),
        Err(err) => {
            if err == "CANCELLED" {
                return false;
            }
            log::error!("[drop-queue] Compression failed for {}: {}", item.path, err);
            None
        }
    };

    drop(_progress_guard);

    let Some(result) = result else {
        let is_denied = false;
        drop_queue::update_item(
            app_handle,
            &item.id,
            DropQueueItemUpdate {
                status: Some(DropQueueItemStatus::Failed),
                message: Some(String::from("The media could not be compressed.")),
                is_access_denied: Some(is_denied),
                reason: Some(String::from("compressFailed")),
                error: Some(String::from("Compression produced no output.")),
                ..Default::default()
            },
        );
        return false;
    };

    // The queue never offers alternative encodes or page previews. Drop
    // these cache-only artifacts even if cancel won the final handoff.
    if let MediaCompressionResult::Video(video) = &result {
        for option in &video.other_outputs {
            let _ = std::fs::remove_file(&option.file_path);
        }
    }
    if let MediaCompressionResult::Document(document) = &result {
        for page in document.page_outputs.iter().flatten() {
            if let Some(path) = &page.thumbnail_path {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    let (output_meta, clips, page_outputs): (_, Vec<_>, Vec<_>) = match &result {
        MediaCompressionResult::Video(v) => (v.file_metadata.as_ref(), v.clips.clone(), Vec::new()),
        MediaCompressionResult::Image(i) => (i.file_metadata.as_ref(), Vec::new(), Vec::new()),
        MediaCompressionResult::Document(d) => (
            d.file_metadata.as_ref(),
            Vec::new(),
            d.page_outputs.clone().unwrap_or_default(),
        ),
    };

    let Some(output_meta) = output_meta else {
        drop_queue::update_item(
            app_handle,
            &item.id,
            DropQueueItemUpdate {
                status: Some(DropQueueItemStatus::Failed),
                message: Some(String::from("The media could not be compressed.")),
                reason: Some(String::from("compressFailed")),
                error: Some(String::from("No output metadata.")),
                ..Default::default()
            },
        );
        return false;
    };

    let original_stem = planning::split_file_name(&prepared.original_name).0;
    let page_files = document_page_entries(&page_outputs, &original_stem);
    let output_files: Vec<OutputFileEntry> = if !page_files.is_empty() {
        page_files
    } else if !clips.is_empty() {
        clips
            .iter()
            .map(|clip| {
                let meta = clip.file_metadata.as_ref();
                let ext = meta.map(|m| m.extension.as_str()).unwrap_or("");
                let name = if original_stem.is_empty() {
                    format!(
                        "Clip {}{}",
                        clip.index,
                        if ext.is_empty() {
                            String::new()
                        } else {
                            format!(".{ext}")
                        }
                    )
                } else {
                    format!(
                        "{original_stem} - Clip {}{}",
                        clip.index,
                        if ext.is_empty() {
                            String::new()
                        } else {
                            format!(".{ext}")
                        }
                    )
                };
                OutputFileEntry {
                    path: meta
                        .map(|m| m.path.clone())
                        .unwrap_or_else(|| clip.file_path.clone()),
                    size: meta.map(|m| m.size).unwrap_or(0),
                    file_name: name,
                }
            })
            .collect()
    } else {
        vec![OutputFileEntry {
            path: output_meta.path.clone(),
            size: output_meta.size,
            file_name: get_output_file_name(
                &prepared.original_name,
                &prepared.source_extension,
                Some(&output_meta.extension),
            ),
        }]
    };
    let output_size: u64 = output_files.iter().map(|f| f.size).sum();

    if !drop_queue::is_item_compressing(app_handle, &item.id) {
        for file in &output_files {
            let _ = std::fs::remove_file(&file.path);
        }
        return false;
    }

    let completed_at = now_epoch_ms();
    let history_id = format!("{}:{}", item.id, completed_at);
    let save_outcome = save_queue_outputs(
        app_handle,
        item,
        &prepared,
        &output_files,
        source_stamp,
        (!page_outputs.is_empty()).then_some(history_id.as_str()),
        output_size,
        &settings,
        &presets,
    )
    .await;

    let first_saved = match &save_outcome {
        SaveOutcome::Saved { saved_paths, .. } => saved_paths.first().cloned(),
        SaveOutcome::Pages(update) => update.saved_path.clone(),
        _ => None,
    };

    let history_source = if item.cli_job.is_some() {
        "commandLine"
    } else if item.watch_folder_name.is_some() {
        "watchedFolder"
    } else {
        "dropZone"
    };
    let folder_name = if item.relative_dir.is_empty() {
        None
    } else {
        item.relative_dir
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let history_preset_name = prepared.preset_name.clone().or_else(|| {
        if prepared.preset_id == "standard" {
            None
        } else {
            presets
                .presets
                .iter()
                .find(|p| p.id == prepared.preset_id)
                .map(|p| p.name.clone())
        }
    });

    history::add_entries(
        app_handle,
        vec![HistoryEntry {
            id: history_id,
            completed_at,
            media_type: String::from(prepared.media_type),
            source: String::from(history_source),
            watch_folder_name: item.watch_folder_name.clone(),
            group_id: Some(item.group_id.clone()),
            folder_name,
            relative_dir: if item.relative_dir.is_empty() {
                None
            } else {
                Some(item.relative_dir.clone())
            },
            original_path: item.path.clone(),
            original_size: Some(prepared.original_size),
            output_path: first_saved,
            output_size: Some(output_size),
            output_count: output_files.len() as u32,
            preset_name: history_preset_name,
            contract: Some(prepared.contract.clone()),
        }],
    );

    match save_outcome {
        SaveOutcome::Pages(mut update) => {
            update.output_size = Some(output_size);
            finish_page_save(app_handle, item, &settings, *update).await;
        }
        SaveOutcome::Saved {
            saved_paths,
            replaced_original,
            trash_failed,
        } => {
            drop_queue::update_item(
                app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Done),
                    progress: Some(100.0),
                    output_size: Some(output_size),
                    clip_count: Some(clips.len()),
                    saved_path: saved_paths.first().cloned(),
                    saved_paths: (saved_paths.len() > 1).then(|| saved_paths.clone()),
                    replaced_original: Some(replaced_original),
                    reason: trash_failed.then(|| "trashFailed".into()),
                    message: trash_failed.then(|| crate::i18n::t("settings.output.saving.replaceOriginal.failed").to_owned()),
                    output_paths: Some(Vec::new()),
                    ..Default::default()
                },
            );
            if should_copy_drop_output(item, &settings) && !saved_paths.is_empty()
            {
                let clipboard_files = saved_paths
                    .into_iter()
                    .map(|path| ClipboardFile {
                        path,
                        file_name: None,
                    })
                    .collect();
                if let Err(err) = copy_files_to_clipboard(app_handle.clone(), clipboard_files).await {
                    log::warn!("[clipboard] Could not copy output: {err}");
                }
            }
        }
        SaveOutcome::SkippedLarger => {
            if item.cli_job.is_some() {
                for file in &output_files {
                    let _ = std::fs::remove_file(&file.path);
                }
            }
            drop_queue::update_item(
                app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Done),
                    progress: Some(100.0),
                    output_size: Some(output_size),
                    clip_count: Some(clips.len()),
                    output_paths: Some(if item.cli_job.is_some() {
                        Vec::new()
                    } else {
                        output_files.into_iter().map(|f| f.path).collect()
                    }),
                    message: Some(String::from("Not saved, as it is larger than the original.")),
                    reason: Some(String::from("larger")),
                    ..Default::default()
                },
            );
        }
        SaveOutcome::NoSaveLocation => {
            drop_queue::update_item(
                app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Failed),
                    output_size: Some(output_size),
                    clip_count: Some(clips.len()),
                    output_paths: Some(output_files.into_iter().map(|f| f.path).collect()),
                    message: Some(String::from("Choose a save location for its preset, in Settings.")),
                    needs_save_location: Some(true),
                    reason: Some(String::from("noSaveLocation")),
                    ..Default::default()
                },
            );
        }
        SaveOutcome::Failed => {
            drop_queue::update_item(
                app_handle,
                &item.id,
                DropQueueItemUpdate {
                    status: Some(DropQueueItemStatus::Failed),
                    output_size: Some(output_size),
                    clip_count: Some(clips.len()),
                    output_paths: Some(output_files.into_iter().map(|f| f.path).collect()),
                    message: Some(String::from("The compressed media could not be saved.")),
                    needs_save_location: Some(false),
                    reason: Some(String::from("saveFailed")),
                    ..Default::default()
                },
            );
        }
    }

    item.cli_job.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_dates_follow_presets_and_one_shot_contracts_in_the_queue() {
        use crate::core::contract::validate::{validate_and_normalize_contract, ValidationMode};
        for (media, ext) in [("video", "mp4"), ("audio", "mp3"), ("image", "png"), ("document", "pdf")] {
            let default = effective_queue_contract(None, None, media, None);
            assert!(!preserve_file_dates(&default, false));
            for strip in [false, true] {
                let input = serde_json::json!({
                    "version": 1, "mediaType": media, "name": "Dates",
                    "settings": { "stripFileDates": strip }
                });
                let saved = validate_and_normalize_contract(&input, ValidationMode::Preset, true)
                    .contract.unwrap();
                let preset = translate::contract_to_preset("dates".into(), &saved);
                let queued = effective_queue_contract(None, Some(&preset), media, Some(ext));
                assert_eq!(preserve_file_dates(&queued, false), !strip);

                let mut explicit = input;
                explicit["settings"]["stripFileDates"] = (!strip).into();
                let one_shot = validate_and_normalize_contract(&explicit, ValidationMode::OneShot, false)
                    .contract.unwrap();
                let queued = effective_queue_contract(Some(&one_shot), Some(&preset), media, Some(ext));
                assert_eq!(preserve_file_dates(&queued, false), strip);
                assert!(!preserve_file_dates(&queued, true));
            }
        }
    }

    #[test]
    fn voice_denoise_contract_round_trips_to_queue() {
        use crate::core::contract::{spec, translate, validate::{validate_and_normalize_contract, ValidationMode}};
        for mut contract in [spec::default_audio_contract(), spec::default_video_contract()] {
            assert_eq!(contract["settings"]["audio"]["denoiseVoice"], false);
            contract["settings"]["audio"]["denoiseVoice"] = true.into();
            let result = validate_and_normalize_contract(&contract, ValidationMode::OneShot, false);
            assert!(result.ok, "{:?}", result.errors);
            let preset = translate::contract_to_preset("test".into(), &result.contract.unwrap());
            assert_eq!(translate::preset_to_contract(&preset)["settings"]["audio"]["denoiseVoice"], true);
            let parse = |s: &Value, has_audio| parse_audio_config_fields(Some(s), Some(has_audio), None, None).0.denoise_voice;
            assert_eq!(parse(&preset.settings, true), Some(true));
            assert_eq!(parse(&preset.settings, false), None);
            let mut muted = preset.settings;
            muted["audioConfig"]["volume"] = 0.0.into();
            assert_eq!(parse(&muted, true), None);
            if contract["mediaType"] == "video" {
                let mut gif = contract.clone();
                gif["settings"]["format"] = "gif".into();
                assert!(!validate_and_normalize_contract(&gif, ValidationMode::OneShot, false).ok);
            }
            contract["settings"]["audio"]["denoiseVoice"] = "yes".into();
            assert!(!validate_and_normalize_contract(&contract, ValidationMode::OneShot, false).ok);
        }
    }

    #[test]
    fn metadata_contract_edits_reach_queue_but_never_presets() {
        use crate::core::contract::{spec, validate::{validate_and_normalize_contract, ValidationMode}};
        for mut contract in [spec::default_audio_contract(), spec::default_video_contract()] {
            contract["settings"]["metadata"] = serde_json::json!({
                "mode": "keep", "set": {
                    "title": "  ", "artist": null, "comment": " New ",
                    "creationTime": "2024-04-01T02:30:00+02:30"
                }
            });
            let validate = |c: &Value| validate_and_normalize_contract(c, ValidationMode::OneShot, false);
            let result = validate(&contract);
            assert!(result.ok, "{:?}", result.errors);
            let parsed = file_edits(&result.contract.unwrap());
            assert!(parsed.keep_metadata);
            let edits = parsed.metadata.unwrap();
            assert_eq!(edits.title.as_deref(), Some(""));
            assert_eq!(edits.artist, None);
            assert_eq!(edits.comment.as_deref(), Some("New"));
            assert_eq!(edits.creation_time.as_deref(), Some("2024-04-01T00:00:00Z"));
            contract["settings"]["metadata"]["set"] = serde_json::json!({"creationTime": "bad"});
            assert!(!validate(&contract).ok);
            contract["settings"]["metadata"]["set"] = serde_json::json!({"creationTime": ""});
            assert!(validate(&contract).ok);
            assert!(!validate_and_normalize_contract(&contract, ValidationMode::Preset, false).ok);
            contract["settings"]["format"] = serde_json::json!("wav");
            assert!(!validate(&contract).ok);
        }
    }

    #[tokio::test]
    async fn page_save_retry_preserves_successful_pages_and_output_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let mut retry = PageRetry {
            history_id: "test".into(),
            file_dates: None,
            trash_source: None,
            pages: vec![
                PageSave::Pending { source: path("one"), destination: path("1.pdf") },
                PageSave::Pending { source: path("two"), destination: path("2.pdf") },
            ],
        };
        let app = AppHandle::new();
        std::fs::write(path("two"), b"second").unwrap();
        let failed = retry.save(&app).await;
        assert_eq!(failed.output_paths.unwrap(), vec![path("one")]);
        assert_eq!(failed.saved_paths.unwrap(), vec![path("2.pdf")]);
        assert_eq!(failed.reason.as_deref(), Some("saveFailed"));
        std::fs::write(path("one"), b"first").unwrap();
        let done = failed.page_retry.unwrap().save(&app).await;
        assert!(done.page_retry.is_none());
        assert_eq!(done.saved_paths.unwrap(), vec![path("1.pdf"), path("2.pdf")]);
        assert_eq!(std::fs::read(path("2.pdf")).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn document_preset_is_shared_by_drop_watch_and_command_jobs() {
        use crate::core::drop_queue::{CliJob, CliPresetIds};
        use crate::core::settings::{StoredWatchedFolder, WatchedFolderPresetIds};
        let mut preset = translate::standard_preset("document");
        preset.id = "pages".into();
        preset.settings["splitPages"] = Value::Bool(true);
        preset.settings["convertToExtension"] = Value::String("pdf".into());
        let presets = PresetsStoreData { presets: vec![preset], ..Default::default() };
        let settings = DomainSettings {
            copy_output_to_clipboard: true,
            drop_zone_document_preset_id: "pages".into(),
            watched_folders: vec![StoredWatchedFolder {
                id: "inbox".into(),
                path: "/inbox".into(),
                is_enabled: true,
                preset_ids: Some(WatchedFolderPresetIds {
                    document: Some("pages".into()),
                    ..Default::default()
                }),
            }],
            ..Default::default()
        };
        let cli = crate::core::contract::build_cli_settings_json(&presets, &settings);
        assert_eq!(cli["watchedFolders"][0]["presetIds"]["document"], "pages");
        let mut item = DropQueueItem {
            id: "sample".into(), path: String::new(), relative_dir: String::new(),
            group_id: String::new(), batch_id: String::new(), status: DropQueueItemStatus::Waiting,
            queue_order: 0, progress: 0.0, original_size: None, output_size: None, saved_path: None,
            page_retry: None, saved_paths: vec![], replaced_original: false, output_paths: vec![], clip_count: 0,
            message: None, is_access_denied: false, needs_save_location: false, watch_folder_id: None,
            watch_folder_name: None, cli_job: None, reason: None, error: None, sequence: None,
        };
        for source in ["drop", "watch", "command"] {
            item.watch_folder_id = (source == "watch").then(|| "inbox".into());
            item.cli_job = (source == "command").then(|| CliJob {
                preset_ids: CliPresetIds { document: Some("pages".into()), ..Default::default() },
                ..Default::default()
            });
            assert_eq!(should_copy_drop_output(&item, &settings), source == "drop");
            for ext in INPUT_DOCUMENT_EXTENSIONS {
                item.path = format!("/inbox/source.{ext}");
                let metadata = crate::core::domain::FileMetadata {
                    path: item.path.clone(), file_name: format!("source.{ext}"),
                    mime_type: String::new(), extension: ext.to_string(), size: 100,
                };
                let job = prepare_document_item(&item, &settings, &presets, &metadata, ext, None)
                    .await.unwrap();
                assert_eq!(job.contract["settings"]["modify"]["split"], true);
                let cfg = job.media_config.document_config.unwrap();
                assert_eq!(cfg.convert_to_extension, "pdf");
                assert_eq!(cfg.split_pages, Some(true));
                assert!(cfg.selected_pages.is_none() && cfg.page_rotations.is_none());
            }
        }
        let mut same = presets;
        same.presets[0].settings["convertToExtension"] = Value::String("-".into());
        for ext in INPUT_DOCUMENT_EXTENSIONS {
            item.path = format!("/inbox/source.{ext}");
            let metadata = crate::core::domain::FileMetadata {
                path: item.path.clone(), file_name: format!("source.{ext}"),
                mime_type: String::new(), extension: ext.to_string(), size: 100,
            };
            let job = prepare_document_item(&item, &settings, &same, &metadata, ext, None)
                .await.unwrap();
            let cfg = job.media_config.document_config.unwrap();
            assert_eq!(cfg.convert_to_extension, *ext);
            assert_eq!(cfg.split_pages, Some(*ext == "pdf"));
            assert_eq!(job.contract["settings"]["modify"]["split"] == true, *ext == "pdf");
        }
        let mut target = translate::standard_preset("document").settings;
        target["shouldUseTargetSize"] = Value::Bool(true);
        let cfg = translate::document_config(&target, "pptx", "pdf");
        assert!(cfg.target_size.is_some() && cfg.image_dpi.is_none());
    }

    #[test]
    fn lane_classification_matches_media_types() {
        assert_eq!(lane_for_path("/tmp/song.mp3"), Lane::Audio);
        assert_eq!(lane_for_path("/tmp/voice.AAC"), Lane::Audio);
        assert_eq!(lane_for_path("/tmp/photo.HEIC"), Lane::Image);
        assert_eq!(lane_for_path("/tmp/vector.svg"), Lane::Image);
        assert_eq!(lane_for_path("/tmp/clip.mp4"), Lane::Video);
        assert_eq!(lane_for_path("/tmp/recording.M4V"), Lane::Video);
        for ext in ["pdf", "DOCX", "pptx", "xlsx"] {
            assert_eq!(lane_for_path(&format!("/tmp/manual.{ext}")), Lane::Document);
        }
    }

    #[test]
    fn duration_parser_handles_ffmpeg_timestamps() {
        assert_eq!(parse_duration_ms("00:01:30.500"), 90_500.0);
        assert_eq!(parse_duration_ms("02:10"), 130_000.0);
        assert_eq!(parse_duration_ms("bad"), 0.0);
    }

    #[test]
    fn output_file_name_replaces_extension() {
        assert_eq!(
            get_output_file_name("holiday.mov", "mov", Some("mp4")),
            "holiday.mp4"
        );
        assert_eq!(get_output_file_name("readme", "", None), "readme");
    }
}

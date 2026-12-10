//! # Adapter trait stub — READ-ONLY mirror of the Tauri command surface
//!
//! Every method below mirrors a `#[tauri::command]` name in
//! `src-tauri/src/tauri_commands/` as wrapped in `src/tauri/commands/*.ts`.
//! Those files were read but **not modified**, and this crate never calls
//! into `src-tauri` code: [`DummyAdapter`] returns canned data so the GPUI
//! screens can be exercised with no backend at all.
//!
//! A future real adapter (separate crate/task, after the spike) would
//! implement this trait over the same socket/CLI bridge the Tauri app uses
//! (`src-tauri/cli`, see AGENTS.md "Platform notes").
//!
//! No serde: gpui-kit is the only permitted dependency tonight, so the
//! request/response structs are plain Rust shapes copied by field name from
//! the TypeScript wrappers in `src/tauri/commands/`.

#![allow(dead_code)]

// ---------------------------------------------------------------------------
// Shapes copied by field-name from src/tauri/commands/*.ts (read-only)
// ---------------------------------------------------------------------------

/// `VideoCompressionConfig` subset used by the spike screens (full shape in
/// `src/types/compression.ts`). Per-file settings (trim/crop/subtitles/
/// custom thumbnail/metadata/tracks) are intentionally NOT preset fields.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoCompressionConfig {
    pub extension: String,
    pub quality: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub speed: f64,
    pub video_codec: String,
    pub audio_codec: String,
    pub hardware_acceleration: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageCompressionConfig {
    pub extension: String,
    pub quality: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub lossless: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentCompressionConfig {
    pub extension: String,
    pub quality: u32,
    pub dpi: u32,
}

/// One item of `compress_media_batch` (`media.ts`): exactly one config set.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaItemConfig {
    pub video_config: Option<VideoCompressionConfig>,
    pub image_config: Option<ImageCompressionConfig>,
    pub document_config: Option<DocumentCompressionConfig>,
}

/// `get_video_basic_info` → `VideoInfo` (subset).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoInfo {
    pub path: String,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

/// `inspect_video_for_import` result (`ffprobe.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoImportResult {
    pub basic_info: VideoInfo,
    pub audio_stream_count: usize,
    pub has_thumbnail: bool,
}

/// `get_history` entry (`history.ts` — fields verbatim).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub completed_at_ms: u64,
    pub media_type: String, // 'video' | 'image' | 'audio' | 'document'
    pub source: String,     // 'main' | 'dropZone' | 'watchedFolder' | 'commandLine'
    pub original_path: String,
    pub original_size: Option<u64>,
    pub output_path: Option<String>,
    pub output_size: Option<u64>,
    pub preset_name: Option<String>,
}

/// One drop-queue row (`dropQueue.ts` / `get_drop_queue`).
#[derive(Debug, Clone, PartialEq)]
pub struct DropQueueItem {
    pub id: String,
    pub path: String,
    pub status: String, // waiting | compressing | done | failed | cancelled | larger
    pub preset_name: Option<String>,
}

/// `get_compression_status` (`compression.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct CompressionStatus {
    pub state: String, // idle | compressing | completed
    pub progress: f32,
}

// ---------------------------------------------------------------------------
// Trait: one method per Tauri command group (names in doc comments)
// ---------------------------------------------------------------------------

pub trait CompressoAdapter {
    /// `core.invoke('compress_media_batch', { batchId, media })` — media.ts
    fn compress_media_batch(&self, batch_id: &str, media: &[MediaItemConfig]) -> Result<(), String>;
    /// `set_batch_paused` — media.ts
    fn set_batch_paused(&self, batch_id: &str, paused: bool) -> Result<(), String>;
    /// `estimate_video_size` — media.ts (returns bytes)
    fn estimate_video_size(&self, estimate_id: &str, config: &VideoCompressionConfig, duration_secs: f64) -> Result<u64, String>;
    /// `get_compression_status` / `set_compression_status` — compression.ts
    fn get_compression_status(&self) -> Result<CompressionStatus, String>;
    fn set_compression_status(&self, status: &CompressionStatus) -> Result<(), String>;

    // ffprobe.ts
    /// `inspect_video_for_import`
    fn inspect_video_for_import(&self, video_path: &str) -> Result<VideoImportResult, String>;
    /// `get_video_basic_info`
    fn get_video_basic_info(&self, video_path: &str) -> Result<Option<VideoInfo>, String>;
    /// `get_video_streams` / `get_audio_streams` / `get_subtitle_streams` / `get_chapters`
    fn get_video_streams(&self, video_path: &str) -> Result<Vec<String>, String>;
    fn get_audio_streams(&self, video_path: &str) -> Result<Vec<String>, String>;
    fn get_subtitle_streams(&self, video_path: &str) -> Result<Vec<String>, String>;
    fn get_chapters(&self, video_path: &str) -> Result<Vec<String>, String>;
    /// `get_video_dynamic_range` / `get_image_dynamic_range`
    fn get_video_dynamic_range(&self, video_path: &str) -> Result<String, String>;
    fn get_image_dynamic_range(&self, image_path: &str) -> Result<String, String>;
    /// `generate_video_thumbnail` / `get_audio_waveform` / `prepare_image_preview`
    fn generate_video_thumbnail(&self, video_path: &str) -> Result<String, String>;
    fn get_audio_waveform(&self, path: &str) -> Result<Vec<f32>, String>;
    fn prepare_image_preview(&self, path: &str) -> Result<String, String>;

    // image.ts / document.ts
    /// `get_image_basic_info` / `get_image_dimensions` / `get_svg_dimension` / `is_animated_webp`
    fn get_image_basic_info(&self, path: &str) -> Result<String, String>;
    /// `get_document_basic_info` / `inspect_document_for_import` / `merge_documents`
    fn get_document_basic_info(&self, path: &str) -> Result<String, String>;
    fn inspect_document_for_import(&self, path: &str) -> Result<String, String>;
    fn merge_documents(&self, paths: &[String]) -> Result<(), String>;

    // fs.ts
    /// `get_available_path` / `move_file` / `delete_file` / `delete_cache` /
    /// `copy_file_to_clipboard` / `copy_files_to_clipboard` / `show_item_in_file_manager`
    fn get_available_path(&self, path: &str) -> Result<String, String>;
    fn move_file(&self, from: &str, to: &str) -> Result<(), String>;
    fn delete_file(&self, path: &str) -> Result<(), String>;
    fn delete_cache(&self) -> Result<(), String>;
    fn copy_file_to_clipboard(&self, path: &str) -> Result<(), String>;
    fn show_item_in_file_manager(&self, path: &str) -> Result<(), String>;
    /// `read_files_from_paths` / `read_files_from_clipboard` / `get_dropped_files`
    fn read_files_from_paths(&self, paths: &[String]) -> Result<Vec<String>, String>;
    fn read_files_from_clipboard(&self) -> Result<Vec<String>, String>;
    fn get_dropped_files(&self) -> Result<Vec<String>, String>;
    /// `paths_exist`
    fn paths_exist(&self, paths: &[String]) -> Result<Vec<bool>, String>;

    // history.ts
    /// `get_history` / `add_history_entries` / `set_history_output` / `clear_history`
    fn get_history(&self) -> Result<Vec<HistoryEntry>, String>;
    fn add_history_entries(&self, entries: &[HistoryEntry]) -> Result<(), String>;
    fn set_history_output(&self, id: &str, output_path: &str, output_size: u64) -> Result<(), String>;
    fn clear_history(&self) -> Result<(), String>;

    // dropQueue.ts
    /// `get_drop_queue` / `add_dropped_files` / `remove_drop_queue_item` /
    /// `retry_drop_queue_item` / `update_drop_queue_item` / `cancel_drop_queue` /
    /// `clear_finished_drop_queue` / `is_drop_queue_paused` / `set_drop_queue_paused`
    fn get_drop_queue(&self) -> Result<Vec<DropQueueItem>, String>;
    fn add_dropped_files(&self, paths: &[String]) -> Result<u64, String>;
    fn remove_drop_queue_item(&self, id: &str) -> Result<(), String>;
    fn retry_drop_queue_item(&self, id: &str) -> Result<(), String>;
    fn cancel_drop_queue(&self) -> Result<(), String>;
    fn clear_finished_drop_queue(&self) -> Result<(), String>;
    fn is_drop_queue_paused(&self) -> Result<bool, String>;
    fn set_drop_queue_paused(&self, paused: bool) -> Result<(), String>;
    /// `set_auto_compress_enabled` / `set_clipboard_watch_enabled` / `is_clipboard_watch_enabled` /
    /// `set_watched_folders` / `missing_watched_folders`
    fn set_auto_compress_enabled(&self, enabled: bool) -> Result<(), String>;
    fn set_clipboard_watch_enabled(&self, enabled: bool) -> Result<(), String>;
    fn is_clipboard_watch_enabled(&self) -> Result<bool, String>;
    fn set_watched_folders(&self, folders: &[String]) -> Result<(), String>;
    fn missing_watched_folders(&self, folders: &[String]) -> Result<Vec<String>, String>;
    /// `paste_dropped_files` / `clear_dropped_files` / `remove_dropped_file`
    fn paste_dropped_files(&self) -> Result<u64, String>;
    fn clear_dropped_files(&self) -> Result<(), String>;
    fn remove_dropped_file(&self, path: &str) -> Result<(), String>;

    // presets.ts / coreState.ts
    /// `get_core_presets` / `save_core_presets` / `complete_presets_command`
    fn get_core_presets(&self) -> Result<Vec<String>, String>;
    fn save_core_presets(&self) -> Result<(), String>;
    /// `get_core_settings` / `save_core_settings` / `sync_cli_settings` / `migrate_core_state`
    fn get_core_settings(&self) -> Result<String, String>;
    fn save_core_settings(&self, settings_json: &str) -> Result<(), String>;

    // session.ts / sound.ts / hardwareEncoder.ts / cpu.ts / waveform.ts
    /// `start_main_session` / `clear_active_session` / `get_active_session`
    fn get_active_session(&self) -> Result<Option<String>, String>;
    /// `play_completion_sound`
    fn play_completion_sound(&self) -> Result<(), String>;
    /// `get_hardware_encoders` / `set_hardware_encoding_enabled`
    fn get_hardware_encoders(&self) -> Result<Vec<String>, String>;
    /// `get_cpu_thread_count` / `set_cpu_thread_limit`
    fn get_cpu_thread_count(&self) -> Result<u64, String>;
    fn set_cpu_thread_limit(&self, limit: u64) -> Result<(), String>;
    /// `extract_subtitle`
    fn extract_subtitle(&self, path: &str) -> Result<String, String>;

    // app.ts / cli.ts / tray.ts / updater.ts / window.ts
    /// `quit_app` / `restart_app` / `log_error` / `log_info` / `get_log_file_path`
    fn quit_app(&self) -> Result<(), String>;
    fn log_error(&self, message: &str) -> Result<(), String>;
    fn get_log_file_path(&self) -> Result<String, String>;
    /// `get_cli_install_status` / `install_cli` / `uninstall_cli` / `complete_watched_folders_command`
    fn get_cli_install_status(&self) -> Result<String, String>;
    fn install_cli(&self) -> Result<(), String>;
    /// `check_update` / `download_and_install_update`
    fn check_update(&self) -> Result<Option<String>, String>;
    /// `focus_main_window` / `open_tray_popover` / `close_tray_popover`
    fn focus_main_window(&self) -> Result<(), String>;
    /// `get_system_dark_mode` / `get_open_at_login` / `set_open_at_login`
    fn get_system_dark_mode(&self) -> Result<bool, String>;
    fn get_open_at_login(&self) -> Result<bool, String>;
    fn set_open_at_login(&self, enabled: bool) -> Result<(), String>;
    /// `set_native_texts` / `set_window_tint` / `set_tray_icon_enabled`
    fn set_native_texts(&self) -> Result<(), String>;
    fn set_window_tint(&self, tinted: bool) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// DummyAdapter: canned data only, NO backend calls.
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct DummyAdapter;

impl DummyAdapter {
    pub fn new() -> Self {
        Self
    }
}

fn ok<T>(v: T) -> Result<T, String> {
    Ok(v)
}

impl CompressoAdapter for DummyAdapter {
    fn compress_media_batch(&self, _batch_id: &str, _media: &[MediaItemConfig]) -> Result<(), String> {
        // Simulated in the UI layer (Compress state machine); no process is spawned.
        ok(())
    }
    fn set_batch_paused(&self, _batch_id: &str, _paused: bool) -> Result<(), String> { ok(()) }
    fn estimate_video_size(&self, _id: &str, config: &VideoCompressionConfig, duration_secs: f64) -> Result<u64, String> {
        // Crude dummy estimate: ~1280*T bytes ≈ 10 Mbps, scaled by quality.
        let kbps = 800.0 + f64::from(config.quality.min(100)) * 40.0;
        ok(((kbps * 1000.0 / 8.0) * duration_secs) as u64)
    }
    fn get_compression_status(&self) -> Result<CompressionStatus, String> {
        ok(CompressionStatus { state: "idle".into(), progress: 0.0 })
    }
    fn set_compression_status(&self, _status: &CompressionStatus) -> Result<(), String> { ok(()) }

    fn inspect_video_for_import(&self, video_path: &str) -> Result<VideoImportResult, String> {
        ok(VideoImportResult {
            basic_info: VideoInfo {
                path: video_path.to_string(),
                duration_secs: 12.5,
                width: 1920,
                height: 1080,
                size_bytes: 42_000_000,
            },
            audio_stream_count: 1,
            has_thumbnail: true,
        })
    }
    fn get_video_basic_info(&self, video_path: &str) -> Result<Option<VideoInfo>, String> {
        ok(Some(VideoInfo {
            path: video_path.to_string(),
            duration_secs: 12.5,
            width: 1920,
            height: 1080,
            size_bytes: 42_000_000,
        }))
    }
    fn get_video_streams(&self, _p: &str) -> Result<Vec<String>, String> { ok(vec!["h264 1920x1080 30fps".into()]) }
    fn get_audio_streams(&self, _p: &str) -> Result<Vec<String>, String> { ok(vec!["aac stereo".into()]) }
    fn get_subtitle_streams(&self, _p: &str) -> Result<Vec<String>, String> { ok(vec![]) }
    fn get_chapters(&self, _p: &str) -> Result<Vec<String>, String> { ok(vec![]) }
    fn get_video_dynamic_range(&self, _p: &str) -> Result<String, String> { ok("sdr (dummy)".into()) }
    fn get_image_dynamic_range(&self, _p: &str) -> Result<String, String> { ok("sdr (dummy)".into()) }
    fn generate_video_thumbnail(&self, _p: &str) -> Result<String, String> { ok("dummy-thumbnail.png".into()) }
    fn get_audio_waveform(&self, _p: &str) -> Result<Vec<f32>, String> {
        ok((0..256).map(|i| ((i as f32) * 0.1).sin().abs() * 0.8 + 0.05).collect())
    }
    fn prepare_image_preview(&self, p: &str) -> Result<String, String> { ok(p.into()) }

    fn get_image_basic_info(&self, p: &str) -> Result<String, String> { ok(format!("{p}: image (dummy)")) }
    fn get_document_basic_info(&self, p: &str) -> Result<String, String> { ok(format!("{p}: document (dummy)")) }
    fn inspect_document_for_import(&self, p: &str) -> Result<String, String> { ok(format!("{p}: document (dummy)")) }
    fn merge_documents(&self, _paths: &[String]) -> Result<(), String> { ok(()) }

    fn get_available_path(&self, p: &str) -> Result<String, String> { ok(p.into()) }
    fn move_file(&self, _from: &str, _to: &str) -> Result<(), String> { ok(()) }
    fn delete_file(&self, _p: &str) -> Result<(), String> { ok(()) }
    fn delete_cache(&self) -> Result<(), String> { ok(()) }
    fn copy_file_to_clipboard(&self, _p: &str) -> Result<(), String> { ok(()) }
    fn show_item_in_file_manager(&self, _p: &str) -> Result<(), String> { ok(()) }
    fn read_files_from_paths(&self, paths: &[String]) -> Result<Vec<String>, String> { ok(paths.to_vec()) }
    fn read_files_from_clipboard(&self) -> Result<Vec<String>, String> { ok(vec![]) }
    fn get_dropped_files(&self) -> Result<Vec<String>, String> { ok(vec![]) }
    fn paths_exist(&self, paths: &[String]) -> Result<Vec<bool>, String> { ok(paths.iter().map(|_| false).collect()) }

    fn get_history(&self) -> Result<Vec<HistoryEntry>, String> {
        ok(vec![
            HistoryEntry {
                id: "dummy-1".into(),
                completed_at_ms: 1_700_000_000_000,
                media_type: "video".into(),
                source: "main".into(),
                original_path: "~/Videos/clip.mp4".into(),
                original_size: Some(42_000_000),
                output_path: Some("~/Videos/clip (compressed).mp4".into()),
                output_size: Some(8_400_000),
                preset_name: None,
            },
            HistoryEntry {
                id: "dummy-2".into(),
                completed_at_ms: 1_700_000_100_000,
                media_type: "image".into(),
                source: "dropZone".into(),
                original_path: "~/Pictures/photo.jpg".into(),
                original_size: Some(6_200_000),
                output_path: Some("~/Pictures/photo-compressed.jpg".into()),
                output_size: Some(1_100_000),
                preset_name: Some("Standard".into()),
            },
        ])
    }
    fn add_history_entries(&self, _e: &[HistoryEntry]) -> Result<(), String> { ok(()) }
    fn set_history_output(&self, _id: &str, _p: &str, _s: u64) -> Result<(), String> { ok(()) }
    fn clear_history(&self) -> Result<(), String> { ok(()) }

    fn get_drop_queue(&self) -> Result<Vec<DropQueueItem>, String> {
        ok(vec![
            DropQueueItem { id: "q1".into(), path: "~/Downloads/movie.mkv".into(), status: "waiting".into(), preset_name: None },
            DropQueueItem { id: "q2".into(), path: "~/Pictures/img.png".into(), status: "done".into(), preset_name: Some("Standard".into()) },
        ])
    }
    fn add_dropped_files(&self, paths: &[String]) -> Result<u64, String> { ok(paths.len() as u64) }
    fn remove_drop_queue_item(&self, _id: &str) -> Result<(), String> { ok(()) }
    fn retry_drop_queue_item(&self, _id: &str) -> Result<(), String> { ok(()) }
    fn cancel_drop_queue(&self) -> Result<(), String> { ok(()) }
    fn clear_finished_drop_queue(&self) -> Result<(), String> { ok(()) }
    fn is_drop_queue_paused(&self) -> Result<bool, String> { ok(false) }
    fn set_drop_queue_paused(&self, _p: bool) -> Result<(), String> { ok(()) }
    fn set_auto_compress_enabled(&self, _e: bool) -> Result<(), String> { ok(()) }
    fn set_clipboard_watch_enabled(&self, _e: bool) -> Result<(), String> { ok(()) }
    fn is_clipboard_watch_enabled(&self) -> Result<bool, String> { ok(false) }
    fn set_watched_folders(&self, _f: &[String]) -> Result<(), String> { ok(()) }
    fn missing_watched_folders(&self, _f: &[String]) -> Result<Vec<String>, String> { ok(vec![]) }
    fn paste_dropped_files(&self) -> Result<u64, String> { ok(0) }
    fn clear_dropped_files(&self) -> Result<(), String> { ok(()) }
    fn remove_dropped_file(&self, _p: &str) -> Result<(), String> { ok(()) }

    fn get_core_presets(&self) -> Result<Vec<String>, String> { ok(vec!["Standard".into()]) }
    fn save_core_presets(&self) -> Result<(), String> { ok(()) }
    fn get_core_settings(&self) -> Result<String, String> { ok("{}".into()) }
    fn save_core_settings(&self, _s: &str) -> Result<(), String> { ok(()) }

    fn get_active_session(&self) -> Result<Option<String>, String> { ok(None) }
    fn play_completion_sound(&self) -> Result<(), String> { ok(()) }
    fn get_hardware_encoders(&self) -> Result<Vec<String>, String> { ok(vec![]) }
    fn get_cpu_thread_count(&self) -> Result<u64, String> { ok(4) }
    fn set_cpu_thread_limit(&self, _l: u64) -> Result<(), String> { ok(()) }
    fn extract_subtitle(&self, p: &str) -> Result<String, String> { ok(p.into()) }

    fn quit_app(&self) -> Result<(), String> { ok(()) }
    fn log_error(&self, _m: &str) -> Result<(), String> { ok(()) }
    fn get_log_file_path(&self) -> Result<String, String> { ok("<app-data>/CompressO.log (dummy)".into()) }
    fn get_cli_install_status(&self) -> Result<String, String> { ok("notInstalled".into()) }
    fn install_cli(&self) -> Result<(), String> { ok(()) }
    fn check_update(&self) -> Result<Option<String>, String> { ok(None) }
    fn focus_main_window(&self) -> Result<(), String> { ok(()) }
    fn get_system_dark_mode(&self) -> Result<bool, String> { ok(true) }
    fn get_open_at_login(&self) -> Result<bool, String> { ok(false) }
    fn set_open_at_login(&self, _e: bool) -> Result<(), String> { ok(()) }
    fn set_native_texts(&self) -> Result<(), String> { ok(()) }
    fn set_window_tint(&self, _t: bool) -> Result<(), String> { ok(()) }
}

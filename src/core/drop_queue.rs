//! Queue of the media dropped on the menu bar (or copied, with the clipboard watching) while
//! "Compress automatically" is on. It is compressed one by one, in the order the media was added,
//! by the menu bar popover; the queue is kept here, so every window shows the same queue.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use nanoid::nanoid;
use serde::{Deserialize, Serialize};

use crate::core::host::AppHandle;

static QUEUE: OnceLock<Mutex<Vec<DropQueueItem>>> = OnceLock::new();

fn queue_cell() -> &'static Mutex<Vec<DropQueueItem>> {
    QUEUE.get_or_init(|| Mutex::new(Vec::new()))
}

// Acquire under the same lock that admits work from the tray, watchers and CLI.
static RESTARTING: AtomicBool = AtomicBool::new(false);

pub fn begin_update_restart() -> bool {
    let Ok(items) = queue_cell().lock() else {
        return false;
    };
    if items
        .iter()
        .any(|i| is_active(i) || i.page_retry.is_some() || !i.output_paths.is_empty())
    {
        return false;
    }
    !RESTARTING.swap(true, Ordering::SeqCst)
}

pub fn cancel_update_restart() {
    RESTARTING.store(false, Ordering::SeqCst);
}

static IS_AUTO_COMPRESS_ENABLED: AtomicBool = AtomicBool::new(false);
/// No new media is compressed (the media being compressed finishes)
static IS_PAUSED: AtomicBool = AtomicBool::new(false);

/// Sent to every window when the queue is paused or resumed
const DROP_QUEUE_PAUSED_EVENT: &str = "drop-queue-paused-changed";

fn set_paused(app_handle: &AppHandle, paused: bool) {
    if IS_PAUSED.swap(paused, Ordering::SeqCst) != paused {
        let _ = app_handle.emit(DROP_QUEUE_PAUSED_EVENT, paused);
    }
    if !paused {
        crate::core::queue_runner::ensure_started(app_handle);
    }
}

/// Pauses the queue after the media being compressed, or resumes it
pub fn set_drop_queue_paused(app_handle: AppHandle, paused: bool) {
    set_paused(&app_handle, paused);
}

pub fn is_drop_queue_paused() -> bool {
    IS_PAUSED.load(Ordering::SeqCst)
}
/// Increases each time media is queued for compression (added or tried again)
static QUEUE_ORDER: AtomicU64 = AtomicU64::new(0);

fn next_queue_order() -> u64 {
    QUEUE_ORDER.fetch_add(1, Ordering::SeqCst)
}

/// Sent to every window with the whole queue when it changes
const DROP_QUEUE_EVENT: &str = "drop-queue-changed";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum DropQueueItemStatus {
    Waiting,
    Compressing,
    Done,
    Failed,
    /// Stopped (while compressing) or never compressed, with `cancel_drop_queue`
    Cancelled,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DropQueueItem {
    pub id: String,
    pub path: String,
    /// Folder of the file relative to the dropped folder (e.g. `Vacation/Day1`), empty for a file
    /// that was dropped directly
    pub relative_dir: String,
    /// Media added together (e.g. the files of a dropped folder) share it
    pub group_id: String,
    /// The run of compressions it belongs to, which the menu bar's progress is measured over:
    /// media added (or tried again) while the queue is compressing joins its batch, media added
    /// once it is done starts a new one, from 0%
    #[serde(skip)]
    pub batch_id: String,
    pub status: DropQueueItemStatus,
    /// The media is compressed in this order (the lowest first), while the queue keeps the order
    /// it was added in: media tried again is compressed after the media already waiting, but stays
    /// in its place
    pub queue_order: u64,
    /// 0 to 100, while compressing
    pub progress: f64,
    pub original_size: Option<u64>,
    pub output_size: Option<u64>,
    /// Where the outputs were saved (the first clip's path for a split video)
    pub saved_path: Option<String>,
    /// All saved outputs for a multi-file result. Never treat saved paths as cache files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved_paths: Vec<String>,
    /// Whether the original was moved to the Trash when saved ("Replace original files")
    pub replaced_original: bool,
    /// The outputs in the app's cache, when they were not saved (a split video has several);
    /// deleted when the item is cleared
    pub output_paths: Vec<String>,
    /// Retry only the unfinished page moves. Never put saved paths in output_paths.
    #[serde(skip)]
    pub(crate) page_retry: Option<super::queue_runner::PageRetry>,
    /// Number of clips the video was split into; 0 or 1 when it was not split
    pub clip_count: usize,
    /// Why it failed, or was not saved (e.g. larger than the original)
    pub message: Option<String>,
    /// It failed as the system did not allow opening it (e.g. macOS privacy settings)
    pub is_access_denied: bool,
    /// It was compressed, but its preset asks where to save, which nothing in the queue can
    pub needs_save_location: bool,
    /// The watched folder it landed in (see `watch_folders`); `None` for media dropped, pasted or
    /// copied, which is compressed first
    pub watch_folder_id: Option<String>,
    /// That folder's name, shown with it
    pub watch_folder_name: Option<String>,
    /// The command line job it belongs to (see `cli_server`), with that job's preset & output
    /// settings; `None` for media added in the app
    pub cli_job: Option<CliJob>,
    /// Why it failed or was not saved, for the command line (`larger`, `noSaveLocation`,
    /// `saveFailed`, `accessDenied`, `compressFailed`); `message` is the same, translated
    pub reason: Option<String>,
    /// The error it failed with, as the command line shows it
    pub error: Option<String>,
    /// Image sequence folded into this single video item, when applicable
    #[serde(skip)]
    pub sequence: Option<crate::core::domain::VideoSequenceConfig>,
}

/// A command line job's choices (see `cli_server`): each setting left out follows the app
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CliJob {
    #[serde(default)]
    pub job_id: String,
    /// The preset of each media type, by id; a media type without one uses its default preset
    #[serde(default)]
    pub preset_ids: CliPresetIds,
    /// Saved here instead of the preset's save location
    #[serde(default)]
    pub output_folder: Option<String>,
    /// For a single file: the exact name it is saved under in `output_folder` (no prefix; a
    /// numbered name when it exists)
    #[serde(default)]
    pub output_file_name: Option<String>,
    /// The format it is converted to instead of the preset's (from `output_file_name`)
    #[serde(default)]
    pub convert_to_extension: Option<String>,
    #[serde(default)]
    pub skip_larger_outputs: Option<bool>,
    #[serde(default)]
    pub preserve_folder_structure: Option<bool>,
    #[serde(default)]
    pub replace_original_files: Option<bool>,
    #[serde(default)]
    pub file_name_prefix: Option<String>,
    #[serde(default)]
    pub file_name_template: Option<String>,
    #[serde(default)]
    pub use_hardware_acceleration: Option<bool>,
    #[serde(default)]
    pub reach_target_sizes_without_acceleration: Option<bool>,
    #[serde(default)]
    pub cpu_threads: Option<usize>,
    /// One-shot CompressO JSON contracts per media type (validated before queuing)
    #[serde(default)]
    pub contracts: CliContracts,
    /// Populated only by the server from expanded, validated document inputs.
    #[serde(skip)]
    pub merge_inputs: Vec<String>,
    /// Per-file trim segments (additive v42 for GPUI/CLI hosts; the
    /// main-window per-file path already carries trimSegments on
    /// MediaItemConfig). Absent = no trim (existing behavior).
    #[serde(default)]
    pub trim_segments: Option<Vec<crate::core::domain::VideoTrimSegment>>,
    /// Per-file audio-track selection (additive v43 for GPUI/CLI
    /// hosts, mirroring trimSegments; the main-window path carries
    /// it on MediaItemConfig.audioConfig). Absent = all tracks
    /// (existing behavior). Indexes probed audio streams.
    #[serde(default)]
    pub selected_audio_tracks: Option<Vec<usize>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CliContracts {
    #[serde(default)]
    pub video: Option<serde_json::Value>,
    #[serde(default)]
    pub image: Option<serde_json::Value>,
    #[serde(default)]
    pub audio: Option<serde_json::Value>,
    #[serde(default)]
    pub document: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CliPresetIds {
    #[serde(default)]
    pub video: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub audio: Option<String>,
    #[serde(default)]
    pub document: Option<String>,
}

/// Where queued media came from, when not dropped: a watched folder
pub struct QueueSource {
    pub folder_id: String,
    pub folder_name: String,
}

/// Changes to an item, from the runner or frontend
#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DropQueueItemUpdate {
    pub status: Option<DropQueueItemStatus>,
    pub progress: Option<f64>,
    pub original_size: Option<u64>,
    pub output_size: Option<u64>,
    pub saved_path: Option<String>,
    pub saved_paths: Option<Vec<String>>,
    pub replaced_original: Option<bool>,
    pub output_paths: Option<Vec<String>>,
    #[serde(skip)]
    pub(crate) page_retry: Option<super::queue_runner::PageRetry>,
    pub clip_count: Option<usize>,
    pub message: Option<String>,
    pub is_access_denied: Option<bool>,
    pub needs_save_location: Option<bool>,
    pub reason: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct DropQueueState(Mutex<Vec<DropQueueItem>>);

pub fn is_auto_compress_enabled() -> bool {
    IS_AUTO_COMPRESS_ENABLED.load(Ordering::SeqCst)
}

/// Keeps `IS_AUTO_COMPRESS_ENABLED` aligned with `core::settings` + `core::presets` headlessly.
pub fn sync_auto_compress_from_core(app_handle: &AppHandle) {
    let settings = crate::core::settings::get(app_handle);
    let presets = crate::core::presets::get(app_handle);
    let can_save_any = [
        ("video", Some(settings.drop_zone_video_preset_id.as_str())),
        ("image", Some(settings.drop_zone_image_preset_id.as_str())),
        ("audio", Some(settings.drop_zone_audio_preset_id.as_str())),
        ("document", Some(settings.drop_zone_document_preset_id.as_str())),
    ]
    .into_iter()
    .any(|(media_type, choice)| {
        let id = crate::core::planning::resolve_preset_choice_id(choice, media_type, &presets);
        crate::core::planning::resolve_preset_output(Some(&id), &presets, &settings)
            .saves_automatically()
    });
    IS_AUTO_COMPRESS_ENABLED.store(settings.auto_compress && can_save_any, Ordering::SeqCst);
}

pub fn is_item_compressing(_app_handle: &AppHandle, id: &str) -> bool {
    queue_cell()
        .lock()
        .ok()
        .map(|items| {
            items
                .iter()
                .any(|item| item.id == id && item.status == DropQueueItemStatus::Compressing)
        })
        .unwrap_or(false)
}

pub fn has_waiting_items(_app_handle: &AppHandle) -> bool {
    queue_cell()
        .lock()
        .ok()
        .map(|items| items.iter().any(|item| item.status == DropQueueItemStatus::Waiting))
        .unwrap_or(false)
}

/// Changes the queue & sends it to every window
fn update_queue(app_handle: &AppHandle, update: impl FnOnce(&mut Vec<DropQueueItem>)) {
    let items = {
        let Ok(mut items) = queue_cell().lock() else {
            return;
        };
        update(&mut items);
        items.clone()
    };
    show_queue_progress(app_handle, &items);
    // Nothing left to resume (e.g. cleared), so media added next is compressed
    if !items.iter().any(is_active) {
        set_paused(app_handle, false);
        crate::sys::cli_server::schedule_quit_check(app_handle, std::time::Duration::from_secs(2));
    }
    // To the command line jobs waiting on their media (see `cli_server`)
    let _ = queue_channel().send(items.clone());
    let _ = app_handle.emit(DROP_QUEUE_EVENT, items);
}

/// Sends the whole queue each time it changes, to whoever listens (see `subscribe`)
fn queue_channel() -> &'static tokio::sync::broadcast::Sender<Vec<DropQueueItem>> {
    static CHANNEL: std::sync::OnceLock<tokio::sync::broadcast::Sender<Vec<DropQueueItem>>> =
        std::sync::OnceLock::new();
    CHANNEL.get_or_init(|| tokio::sync::broadcast::channel(256).0)
}

/// The queue, each time it changes
pub fn subscribe() -> tokio::sync::broadcast::Receiver<Vec<DropQueueItem>> {
    queue_channel().subscribe()
}

fn is_active(item: &DropQueueItem) -> bool {
    matches!(
        item.status,
        DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
    )
}

/// The batch the queue is compressing, if it is (see `DropQueueItem::batch_id`)
fn active_batch_id(items: &[DropQueueItem]) -> Option<String> {
    items
        .iter()
        .find(|item| is_active(item))
        .map(|item| item.batch_id.clone())
}

/// Shows the progress of the queue on the menu bar icon (unless the main window is compressing,
/// which shows its own), cleared once nothing is waiting
fn show_queue_progress(app_handle: &AppHandle, items: &[DropQueueItem]) {
    if crate::core::compression_status::is_compressing(app_handle) {
        return;
    }
    let _progress = if let Some(batch_id) = active_batch_id(items) {
        let batch_items: Vec<&DropQueueItem> = items
            .iter()
            .filter(|item| item.batch_id == batch_id)
            .collect();
        let total: f64 = batch_items
            .iter()
            .map(|item| match item.status {
                DropQueueItemStatus::Done
                | DropQueueItemStatus::Failed
                | DropQueueItemStatus::Cancelled => 100.0,
                DropQueueItemStatus::Compressing => item.progress,
                DropQueueItemStatus::Waiting => 0.0,
            })
            .sum();
        (total / batch_items.len() as f64).max(1.0)
    } else {
        0.0
    };
}

/// Adds media to the end of the queue (folders are added as the media they contain), in order.
/// Media already waiting or being compressed is not added again.
pub fn add_to_queue(app_handle: &AppHandle, paths: Vec<String>, is_supported: impl Fn(&str) -> bool) {
    add_to_queue_from(app_handle, paths, is_supported, None);
}

/// `add_to_queue`, for media from a watched folder (`source`)
pub fn add_to_queue_from(
    app_handle: &AppHandle,
    paths: Vec<String>,
    is_supported: impl Fn(&str) -> bool,
    source: Option<QueueSource>,
) {
    let mut files = Vec::new();
    for path in &paths {
        match crate::sys::fs::collect_files(path) {
            Ok(collected) => files.extend(collected),
            Err(err) => {
                log::error!("[drop-queue] Could not read {}: {}", path, err);
            }
        }
    }
    let files = files
        .into_iter()
        .filter(|file| {
            let is_file_supported = is_supported(&file.path);
            if !is_file_supported {
                log::info!("[drop-queue] Skipped unsupported media: {}", file.path);
            }
            is_file_supported
        })
        .collect();
    // Media dropped by the user: an app started by the command line now stays open
    if source.is_none() {
        crate::sys::cli_server::keep_app_open();
    }
    add_files_to_queue(app_handle, files, source, None);
}

/// Adds media to the end of the queue, in order: from a watched folder (`source`), for a command
/// line job (`cli_job`), or dropped. Media already waiting or being compressed is not added again,
/// except for a command line job, which waits for its own media. Returns the items added.
pub fn add_files_to_queue(
    app_handle: &AppHandle,
    files: Vec<crate::core::domain::CollectedFile>,
    source: Option<QueueSource>,
    cli_job: Option<CliJob>,
) -> Vec<DropQueueItem> {
    let group_id = nanoid!();
    // Numbered images may form image sequences: fold each sequence into one video item
    let image_paths: Vec<&str> = files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| {
            std::path::Path::new(path)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    crate::core::contract::spec::IMAGE_INPUT_EXTENSIONS
                        .contains(&ext.to_ascii_lowercase().as_str())
                })
        })
        .collect();
    let sequence_groups = if image_paths.len() >= 2 {
        crate::core::sequence::detect_sequences(image_paths)
            .into_iter()
            .filter(|group| group.frames.len() >= 2)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let sequence_configs: std::collections::HashMap<
        String,
        crate::core::domain::VideoSequenceConfig,
    > = sequence_groups
        .iter()
        .map(|group| {
            (
                group.frames[0].path.to_string_lossy().to_string(),
                crate::core::sequence::sequence_config_from_group(
                    group,
                    crate::core::sequence::DEFAULT_INPUT_FPS,
                ),
            )
        })
        .collect();
    let sequence_frame_paths: std::collections::HashSet<String> = sequence_groups
        .iter()
        .flat_map(|group| {
            group
                .frames
                .iter()
                .map(|frame| frame.path.to_string_lossy().to_string())
        })
        .collect();
    let files: Vec<(crate::core::domain::CollectedFile, Option<crate::core::domain::VideoSequenceConfig>)> = files
        .into_iter()
        .filter_map(|file| {
            if sequence_frame_paths.contains(&file.path) {
                sequence_configs
                    .get(&file.path)
                    .map(|config| (file, Some(config.clone())))
            } else {
                Some((file, None))
            }
        })
        .collect();
    log::info!("[drop-queue] Adding {} media", files.len());
    let mut added = Vec::new();
    update_queue(app_handle, |items| {
        if RESTARTING.load(Ordering::SeqCst) {
            return;
        }
        let batch_id = active_batch_id(items).unwrap_or_else(|| nanoid!());
        for (file, sequence) in files {
            let is_queued = cli_job.is_none()
                && items.iter().any(|item| {
                    item.path == file.path
                        && matches!(
                            item.status,
                            DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
                        )
                });
            if is_queued {
                continue;
            }
            let item = DropQueueItem {
                id: nanoid!(),
                path: file.path,
                relative_dir: file.relative_dir,
                group_id: group_id.clone(),
                batch_id: batch_id.clone(),
                status: DropQueueItemStatus::Waiting,
                queue_order: next_queue_order(),
                progress: 0.0,
                original_size: None,
                output_size: None,
                saved_path: None,
                saved_paths: Vec::new(),
                replaced_original: false,
                output_paths: Vec::new(),
                page_retry: None,
                clip_count: 0,
                message: None,
                is_access_denied: false,
                needs_save_location: false,
                watch_folder_id: source.as_ref().map(|source| source.folder_id.clone()),
                watch_folder_name: source.as_ref().map(|source| source.folder_name.clone()),
                cli_job: cli_job.clone(),
                reason: None,
                error: None,
                sequence,
            };
            added.push(item.clone());
            items.push(item);
        }
    });
    if !added.is_empty() {
        crate::core::queue_runner::ensure_started(app_handle);
    }
    added
}

/// Turns compressing automatically on or off (the setting is kept by the frontend)
pub fn set_auto_compress_enabled(enabled: bool) {
    IS_AUTO_COMPRESS_ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn get_drop_queue(_app_handle: AppHandle) -> Vec<DropQueueItem> {
    queue_cell()
        .lock()
        .ok()
        .map(|items| items.clone())
        .unwrap_or_default()
}

pub fn update_item(app_handle: &AppHandle, id: &str, update: DropQueueItemUpdate) {
    update_queue(app_handle, |items| {
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        // A cancelled compression ends with an error, which must not replace the status
        if item.status == DropQueueItemStatus::Cancelled {
            return;
        }
        if let Some(status) = update.status {
            item.status = status;
        }
        if let Some(progress) = update.progress {
            item.progress = progress.clamp(0.0, 100.0);
        }
        if update.original_size.is_some() {
            item.original_size = update.original_size;
        }
        if update.output_size.is_some() {
            item.output_size = update.output_size;
        }
        if update.saved_path.is_some() {
            item.saved_path = update.saved_path;
        }
        if let Some(paths) = update.saved_paths {
            item.saved_paths = paths;
        }
        if let Some(replaced_original) = update.replaced_original {
            item.replaced_original = replaced_original;
        }
        if update.output_paths.is_some() {
            item.output_paths = update.output_paths.unwrap_or_default();
            item.page_retry = update.page_retry;
        }
        if update.clip_count.is_some() {
            item.clip_count = update.clip_count.unwrap_or(0);
        }
        if update.message.is_some() {
            item.message = update.message;
        }
        if let Some(is_access_denied) = update.is_access_denied {
            item.is_access_denied = is_access_denied;
        }
        if let Some(needs_save_location) = update.needs_save_location {
            item.needs_save_location = needs_save_location;
        }
        if update.reason.is_some() {
            item.reason = update.reason;
        }
        if update.error.is_some() {
            item.error = update.error;
        }
    });
}

pub fn update_drop_queue_item(app_handle: AppHandle, id: String, update: DropQueueItemUpdate) {
    update_item(&app_handle, &id, update);
}

/// Compresses an item again (e.g. one that failed or was cancelled), after the media already
/// waiting; it stays in its place in the queue
pub fn retry_drop_queue_item(app_handle: AppHandle, id: String) {
    update_queue(&app_handle, |items| {
        if RESTARTING.load(Ordering::SeqCst) {
            return;
        }
        let batch_id = active_batch_id(items).unwrap_or_else(|| nanoid!());
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        item.batch_id = batch_id;
        item.status = DropQueueItemStatus::Waiting;
        item.queue_order = next_queue_order();
        item.progress = 0.0;
        if item.page_retry.is_none() {
            item.output_size = None;
            item.saved_path = None;
            item.saved_paths.clear();
            delete_unsaved_output(item);
        }
        item.replaced_original = false;
        item.clip_count = 0;
        item.message = None;
        item.is_access_denied = false;
        item.needs_save_location = false;
        item.reason = None;
        item.error = None;
    });
    crate::core::queue_runner::ensure_started(&app_handle);
}

/// Deletes the outputs an item left in the app's cache (not saved), if any. Only the queue's own
/// outputs are deleted, never others (e.g. the main window's).
fn delete_unsaved_output(item: &mut DropQueueItem) {
    for output_path in item.output_paths.drain(..) {
        let _ = std::fs::remove_file(output_path);
    }
}

/// Removes an item that is not being compressed (& its unsaved output)
pub fn remove_drop_queue_item(app_handle: AppHandle, id: String) {
    update_queue(&app_handle, |items| {
        items.retain_mut(|item| {
            if item.id != id || item.status == DropQueueItemStatus::Compressing {
                return true;
            }
            delete_unsaved_output(item);
            false
        })
    });
}

/// Removes the items that are done, failed or cancelled (& their unsaved outputs)
pub fn clear_finished_drop_queue(app_handle: AppHandle) {
    update_queue(&app_handle, |items| {
        items.retain_mut(|item| {
            let is_pending = matches!(
                item.status,
                DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
            );
            if !is_pending {
                delete_unsaved_output(item);
            }
            is_pending
        })
    });
}

/// Failed page moves need their cached sources until retried or removed.
pub fn has_pending_page_saves() -> bool {
    queue_cell().lock().map(|items| items.iter().any(|item| item.page_retry.is_some()))
        .unwrap_or(true)
}

pub fn is_queue_active(_app_handle: &AppHandle) -> bool {
    queue_cell()
        .lock()
        .ok()
        .map(|items| {
            items.iter().any(|item| {
                matches!(
                    item.status,
                    DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
                )
            })
        })
        .unwrap_or(false)
}

/// Cancels the queue: stops the media being compressed, and marks it & the waiting media as
/// cancelled (kept in the queue, so it shows what was not compressed)
pub fn cancel_drop_queue(app_handle: AppHandle) {
    // Stopped, so nothing is left to resume
    set_paused(&app_handle, false);
    cancel_items(&app_handle, |_| true);
}

/// Cancels the media of a command line job that is waiting or being compressed
pub fn cancel_cli_job(app_handle: &AppHandle, job_id: &str) {
    cancel_items(app_handle, |item| {
        item.cli_job
            .as_ref()
            .is_some_and(|job| job.job_id == job_id)
    });
}

/// Stops the matching media being compressed, and marks it & the matching waiting media as
/// cancelled
fn cancel_items(app_handle: &AppHandle, matches: impl Fn(&DropQueueItem) -> bool) {
    let mut compressing_ids: Vec<String> = Vec::new();
    update_queue(app_handle, |items| {
        for item in items.iter_mut().filter(|item| matches(item)) {
            match item.status {
                DropQueueItemStatus::Waiting => {}
                DropQueueItemStatus::Compressing => compressing_ids.push(item.id.clone()),
                _ => continue,
            }
            item.status = DropQueueItemStatus::Cancelled;
            item.progress = 0.0;
        }
    });
    // The queue item's id is its compression's batch id (see `-queue.ts`)
    if !compressing_ids.is_empty() {
        let _ = app_handle.emit(
            crate::core::domain::CustomEvents::CancelInProgressCompression.as_ref(),
            // See `CancelInProgressCompressionPayload`
            serde_json::json!({ "ids": compressing_ids }),
        );
    }
}

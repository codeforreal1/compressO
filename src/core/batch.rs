use crate::core::domain::{
    BatchMediaCompressionProgress, BatchMediaIndividualCompressionResult, CustomEvents,
    DocumentCompressionProgress, ImageCompressionProgress, MediaBatchCompressionResult,
    MediaCompressionProgress, MediaCompressionResult, MediaItemConfig, VideoCompressionProgress,
};
use crate::core::ffmpeg::FFMPEG;
use crate::core::host::{AppHandle, EventListenerGuard};
use crate::core::image::ImageCompressor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Batches paused by their id: the media being compressed finishes, the next waits
static PAUSED_BATCHES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn is_batch_paused(batch_id: &str) -> bool {
    PAUSED_BATCHES
        .lock()
        .map(|batches| batches.iter().any(|id| id == batch_id))
        .unwrap_or(false)
}

fn set_batch_paused_state(batch_id: &str, paused: bool) {
    if let Ok(mut batches) = PAUSED_BATCHES.lock() {
        batches.retain(|id| id != batch_id);
        if paused {
            batches.push(batch_id.to_string());
        }
    }
}

/// Pauses a batch after the media being compressed, or resumes it
pub fn set_batch_paused(batch_id: String, paused: bool) {
    set_batch_paused_state(&batch_id, paused);
    crate::core::session::sync_pause_state(&batch_id, paused);
}

/// About the size a video comes out at with its settings, in bytes (see
/// `FFMPEG::estimate_video_size`); stopped like a compression, with `estimate_id`
pub async fn estimate_video_size(
    app: AppHandle,
    estimate_id: String,
    config: crate::core::domain::VideoCompressionConfig,
    duration: f64,
) -> Result<u64, String> {
    FFMPEG::new(&app)?
        .estimate_video_size(&estimate_id, &config, duration)
        .await
}

pub async fn compress_media_batch(
    app: AppHandle,
    batch_id: String,
    media: Vec<MediaItemConfig>,
    cancel: Arc<AtomicBool>,
    merge_inputs: bool,
) -> Result<MediaBatchCompressionResult, String> {
    let guard = watch_batch(&app, &batch_id, cancel.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let task_app = app.clone();
    let task_batch_id = batch_id.clone();
    crate::core::host::spawn(async move {
        let _guard = guard;
        let res = compress_media_batch_headless(
            &task_app, task_batch_id.clone(), media, cancel, merge_inputs,
        ).await;
        crate::core::session::on_batch_finished(&task_app, &task_batch_id, &res).await;
        let _ = tx.send(res);
    });
    rx.await
        .unwrap_or_else(|_| Err(String::from("Compression task ended unexpectedly")))
}

// Latch requests even between two items or while paused, when no child is running.
pub(super) fn watch_batch(
    app: &AppHandle, batch_id: &str, flag: Arc<AtomicBool>,
) -> Box<dyn std::any::Any + Send> {
    super::host::watch_cancel(Some(app), &[batch_id.to_owned()], move || {
        flag.store(true, Ordering::SeqCst);
    })
}

pub(super) async fn compress_media_batch_headless(
    app: &AppHandle,
    batch_id: String,
    media: Vec<MediaItemConfig>,
    is_cancelled: Arc<AtomicBool>,
    merge_inputs: bool,
) -> Result<MediaBatchCompressionResult, String> {
    let mut results: std::collections::HashMap<String, MediaCompressionResult> =
        std::collections::HashMap::new();

    // The computer stays awake until the batch is done (or fails, or is cancelled), see
    // `keep_awake` (Settings -> General)
    let _keep_awake = crate::sys::keep_awake::KeepAwake::acquire();

    log::info!("[media] Compressing {} media (batch {})", media.len(), batch_id);

    let result = compress_media_items(app, None, &batch_id, &media, &mut results, &is_cancelled).await;
    // A pause left on (e.g. cancelled while paused) is not kept
    set_batch_paused_state(&batch_id, false);
    if merge_inputs && result.is_err() {
        // These are private inputs to a single merge, never standalone results.
        for result in results.values() {
            if let MediaCompressionResult::Document(doc) = result {
                let _ = std::fs::remove_file(&doc.file_path);
            }
        }
    }
    result?;

    Ok(MediaBatchCompressionResult { results })
}

/// The other outputs of a video compressed to a target size (see `VideoCompressionResult`)
fn result_other_outputs(result: &crate::core::domain::VideoCompressionResult) -> Vec<&str> {
    result
        .other_outputs
        .iter()
        .map(|output| output.file_path.as_str())
        .collect()
}

/// Which lane a media is compressed in (see `compress_media_items`)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Video,
    Audio,
    Image,
    Document,
}

/// Outputs in an audio format (also from a video, e.g. its sound as mp3)
use crate::core::contract::spec::AUDIO_OUTPUT_FORMATS as AUDIO_OUTPUT_EXTENSIONS;

fn get_lane(media_item: &MediaItemConfig) -> Lane {
    if media_item.document_config.is_some() {
        return Lane::Document;
    }
    match &media_item.video_config {
        Some(config) if AUDIO_OUTPUT_EXTENSIONS.contains(&config.convert_to_extension.as_str()) => {
            Lane::Audio
        }
        Some(_) => Lane::Video,
        None => Lane::Image,
    }
}

/// Compresses a batch in four lanes: one video, audio and document at a time, and up to
/// `image_lane_concurrency()` images concurrently, each in the batch's order. Pausing stops each
/// lane before its next media; cancelling stops them all.
async fn compress_media_items(
    app: &AppHandle,
    owner_window: Option<&str>,
    batch_id: &String,
    media: &[MediaItemConfig],
    results: &mut std::collections::HashMap<String, MediaCompressionResult>,
    is_cancelled: &Arc<AtomicBool>,
) -> Result<(), String> {
    let total_count = media.len();
    let shared_results = Arc::new(Mutex::new(std::mem::take(results)));

    let run_sequential_lane = |lane: Lane| {
        let shared_results = shared_results.clone();
        async move {
            for (index, media_item) in media
                .iter()
                .enumerate()
                .filter(|(_, item)| get_lane(item) == lane)
            {
                while is_batch_paused(batch_id) && !is_cancelled.load(Ordering::SeqCst) {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                if is_cancelled.load(Ordering::SeqCst) {
                    return Err(String::from("CANCELLED"));
                }
                if let Err(error) = compress_media_item(
                    app,
                    owner_window,
                    batch_id,
                    index,
                    total_count,
                    media_item,
                    is_cancelled.clone(),
                    &shared_results,
                )
                .await
                {
                    is_cancelled.store(true, Ordering::SeqCst);
                    return Err(error);
                }
            }
            Ok::<(), String>(())
        }
    };

    let run_image_lane = || {
        let shared_results = shared_results.clone();
        async move {
            let max_concurrent = crate::core::cpu_limit::image_lane_concurrency();
            let image_indices: Vec<usize> = media
                .iter()
                .enumerate()
                .filter(|(_, item)| get_lane(item) == Lane::Image)
                .map(|(index, _)| index)
                .collect();
            let mut pending = image_indices.into_iter().peekable();
            let mut running = tokio::task::JoinSet::new();

            loop {
                while running.len() < max_concurrent && pending.peek().is_some() {
                    while is_batch_paused(batch_id) && !is_cancelled.load(Ordering::SeqCst) {
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    }
                    if is_cancelled.load(Ordering::SeqCst) {
                        while running.join_next().await.is_some() {}
                        return Err(String::from("CANCELLED"));
                    }
                    let Some(index) = pending.next() else {
                        break;
                    };
                    let app = app.clone();
                    let owner_window = owner_window.map(str::to_string);
                    let batch_id = batch_id.clone();
                    let media_item = media[index].clone();
                    let shared_results = shared_results.clone();
                    let cancel = is_cancelled.clone();
                    running.spawn(async move {
                        compress_media_item(
                            &app,
                            owner_window.as_deref(),
                            &batch_id,
                            index,
                            total_count,
                            &media_item,
                            cancel,
                            &shared_results,
                        )
                        .await
                    });
                }

                let Some(joined) = running.join_next().await else {
                    break;
                };
                match joined.map_err(|err| err.to_string()).and_then(|res| res) {
                    Ok(()) => {}
                    Err(error) => {
                        is_cancelled.store(true, Ordering::SeqCst);
                        while running.join_next().await.is_some() {}
                        return Err(error);
                    }
                }
            }
            Ok::<(), String>(())
        }
    };

    let (videos, audio, images, documents) = tokio::join!(
        run_sequential_lane(Lane::Video),
        run_sequential_lane(Lane::Audio),
        run_image_lane(),
        run_sequential_lane(Lane::Document)
    );
    *results = Arc::try_unwrap(shared_results)
        .map(|m| m.into_inner().unwrap_or_default())
        .unwrap_or_else(|arc| arc.lock().map(|g| g.clone()).unwrap_or_default());
    videos.and(audio).and(images).and(documents)
}

/// Compresses one media of a batch; an error only when the batch is cancelled (a failed media is
/// logged & left out of the results)
async fn compress_media_item(
    app: &AppHandle,
    owner_window: Option<&str>,
    batch_id: &str,
    index: usize,
    total_count: usize,
    media_item: &MediaItemConfig,
    cancel: Arc<AtomicBool>,
    results: &Mutex<std::collections::HashMap<String, MediaCompressionResult>>,
) -> Result<(), String> {
    let app = app.clone();
    let batch_id = batch_id.to_string();
    let app_clone = app.clone();
    let batch_id_clone = batch_id.clone();

    if let Some(video_config) = &media_item.video_config {
        let video_id = video_config.video_id.clone();
        let video_id_clone_for_listener = video_id.clone();

        // Removed again once this media is done (see `EventListenerGuard`)
        // Progress of the whole app (from any window)
        let _progress_listener = {
            let window = app_clone.clone();
            let event_id = app_clone.listen_any(
                CustomEvents::VideoCompressionProgress.as_ref(),
                move |evt| {
                    if let Ok(progress) =
                        serde_json::from_str::<VideoCompressionProgress>(evt.payload())
                    {
                        if progress.video_id == video_id_clone_for_listener {
                            let batch_progress = BatchMediaCompressionProgress {
                                batch_id: batch_id_clone.to_owned(),
                                current_index: index,
                                total_count,
                                media_progress: progress.into(),
                            };
                            let _ = window.emit(
                                CustomEvents::BatchMediaCompressionProgress.as_ref(),
                                batch_progress,
                            );
                        }
                    }
                },
            );
            EventListenerGuard::for_app(app_clone.clone(), event_id)
        };

        let video_id = &video_config.video_id;

        // In its own task, so a panic while compressing this video only fails this video,
        // instead of ending the batch (and losing the media already compressed)
        let config = video_config.clone();
        let task_app = app.clone();
        let owner_window = owner_window.map(str::to_string);
        let task_batch_id = batch_id.clone();
        let assets = crate::sys::fs::ensure_assets_dir(&task_app)?;
        let encode = async move {
            // Failing to prepare ffmpeg also only fails this video
            let mut ffmpeg_instance = FFMPEG::new(&task_app)
                .map_err(|e| format!("Failed to create ffmpeg instance: {}", e))?
                .with_owner_window_opt(owner_window.as_deref())
                .with_hardware_acceleration(config.use_hardware_acceleration)
                .with_cpu_thread_limit(config.cpu_threads)
                .with_sequence(config.sequence.as_ref());
            ffmpeg_instance
                .compress_video(
                    &config.video_path,
                    &config.convert_to_extension,
                    config.preset_name.as_deref(),
                    &config.video_id,
                    Some(task_batch_id.as_str()),
                    &config.audio_config,
                    config.quality,
                    config.dimensions,
                    config.fps.as_deref(),
                    config.video_codec.as_deref(),
                    config.transform_history.as_ref().map(|v| v.as_ref()),
                    config.watermark.as_ref(),
                    config.strip_metadata,
                    config.metadata_config.as_ref(),
                    config.custom_thumbnail_path.as_deref(),
                    config.trim_segments.as_ref(),
                    config.subtitles_config.as_ref(),
                    config.speed,
                    config.clips.as_ref(),
                    config.target_size.as_ref(),
                    config.dynamic_range.as_ref(),
                )
                .await
        };
        let compression = tokio::spawn(super::compression_job::run(
            assets, batch_id.clone(), cancel, encode,
        ))
        .await
        .unwrap_or_else(|e| Err(format!("Compression stopped unexpectedly: {}", e)));

        match compression {
            Ok(result) => {
                log::info!(
                    "[media] Compressed video '{}' ({} bytes)",
                    video_id,
                    result.file_metadata.as_ref().map(|m| m.size).unwrap_or(0)
                );
                // Remembered, so a watched folder never compresses it again
                crate::sys::output_registry::remember(
                    &app,
                    std::path::Path::new(&result.file_path),
                );
                for other in result_other_outputs(&result) {
                    crate::sys::output_registry::remember(&app, std::path::Path::new(other));
                }
                for clip in &result.clips {
                    crate::sys::output_registry::remember(&app, std::path::Path::new(&clip.file_path));
                }
                let media_id = result.video_id.clone();
                results.lock().unwrap().insert(
                    media_id.clone(),
                    MediaCompressionResult::Video(result.clone()),
                );

                let app_clone = app.clone();
                let batch_id_clone = batch_id.clone();

                tokio::spawn(async move {
                    {
                        // To the whole app (any window can be compressing)
                        let window = app_clone.clone();
                        let individual_result = BatchMediaIndividualCompressionResult {
                            batch_id: batch_id_clone,
                            result: MediaCompressionResult::Video(result),
                        };
                        let _ = window.emit(
                            CustomEvents::BatchMediaIndividualCompressionCompletion.as_ref(),
                            individual_result,
                        );
                    }
                });
            }
            Err(e) => {
                if e == "CANCELLED" {
                    return Err(String::from("CANCELLED"));
                }
                log::error!("Failed to compress video '{}': {}", video_id, e);
            }
        }
    } else if let Some(image_config) = &media_item.image_config {
        let image_id = image_config.image_id.clone();
        let image_id_clone = image_id.clone();

        // Image compression doesn't have any progress % tracking, so we immediately send the current index of the image to let the front-end know where the index cursor is.
        // NOTE: this event must be sync and not be within tokio::spawn(...) due to the fact that image compression can be so fast, this event might deliver later and mess up the batch compression index cursor.
        {
            // To the whole app (any window can be compressing)
            let window = app_clone.clone();
            let image_compression_progress =
                MediaCompressionProgress::Image(ImageCompressionProgress {
                    batch_id: batch_id_clone.to_owned(),
                    image_id: image_id_clone,
                    progress: 0.0,
                });
            let batch_progress = BatchMediaCompressionProgress {
                batch_id: batch_id_clone.to_owned(),
                current_index: index,
                total_count,
                media_progress: image_compression_progress,
            };
            let _ = window.emit(
                CustomEvents::BatchMediaCompressionProgress.as_ref(),
                batch_progress,
            );
        }

        let image_id = &image_config.image_id;

        // In its own task, like videos (see above)
        let config = image_config.clone();
        let task_app = app.clone();
        let owner_window = owner_window.map(str::to_string);
        let task_batch_id = batch_id.clone();
        let assets = crate::sys::fs::ensure_assets_dir(&task_app)?;
        let encode = async move {
            let mut image_compressor = ImageCompressor::new(&task_app)
                .map_err(|e| format!("Failed to create image compressor instance: {}", e))?
                .with_owner_window_opt(owner_window.as_deref());
            image_compressor
                .compress_image_config(&config, Some(task_batch_id.as_str()))
                .await
        };
        let compression = tokio::spawn(super::compression_job::run(
            assets, batch_id.clone(), cancel, encode,
        ))
        .await
        .unwrap_or_else(|e| Err(format!("Compression stopped unexpectedly: {}", e)));

        match compression {
            Ok(result) => {
                log::info!(
                    "[media] Compressed image '{}' ({} bytes)",
                    image_id,
                    result.file_metadata.as_ref().map(|m| m.size).unwrap_or(0)
                );
                // Remembered, so a watched folder never compresses it again
                crate::sys::output_registry::remember(
                    &app,
                    std::path::Path::new(&result.file_path),
                );
                let media_id = result.image_id.clone();
                results.lock().unwrap().insert(
                    media_id.clone(),
                    MediaCompressionResult::Image(result.clone()),
                );

                // NOTE: this event must be sync and not be within tokio::spawn(...) due to the fact that image compression can be so fast, this event might deliver later and mess up the batch compression index cursor.
                let batch_id_clone = batch_id.clone();
                {
                    // To the whole app (any window can be compressing)
                    let window = app.clone();
                    let individual_result = BatchMediaIndividualCompressionResult {
                        batch_id: batch_id_clone,
                        result: MediaCompressionResult::Image(result),
                    };
                    let _ = window.emit(
                        CustomEvents::BatchMediaIndividualCompressionCompletion.as_ref(),
                        individual_result,
                    );
                }
            }
            Err(e) => {
                if e == "CANCELLED" {
                    return Err(String::from("CANCELLED"));
                }
                log::error!("Failed to compress image '{}': {}", image_id, e);
            }
        }
    } else if let Some(document_config) = &media_item.document_config {
        let document_id = document_config.document_id.clone();
        let document_id_for_progress = document_id.clone();
        let emit_progress = {
            let window = app_clone.clone();
            let batch_id_for_progress = batch_id_clone.clone();
            move |pct: f32| {
                let batch_progress = BatchMediaCompressionProgress {
                    batch_id: batch_id_for_progress.clone(),
                    current_index: index,
                    total_count,
                    media_progress: MediaCompressionProgress::Document(DocumentCompressionProgress {
                        document_id: document_id_for_progress.clone(),
                        batch_id: batch_id_for_progress.clone(),
                        progress: pct,
                    }),
                };
                let _ = window.emit(
                    CustomEvents::BatchMediaCompressionProgress.as_ref(),
                    batch_progress,
                );
            }
        };
        emit_progress(0.0);

        let config = document_config.clone();
        let task_app = app.clone();
        let task_batch_id = batch_id.clone();
        let assets = crate::sys::fs::ensure_assets_dir(&task_app)?;
        let encode = async move {
            let doc_compressor = crate::core::document::DocumentCompressor::new(&task_app)
                .map_err(|e| format!("Failed to create document compressor instance: {e}"))?;
            doc_compressor
                .compress_document(&config, Some(task_batch_id.as_str()), emit_progress)
                .await
        };
        let compression = tokio::spawn(super::compression_job::run(
            assets, batch_id.clone(), cancel, encode,
        ))
        .await
        .unwrap_or_else(|e| Err(format!("Compression stopped unexpectedly: {e}")));

        match compression {
            Ok(result) => {
                log::info!(
                    "[media] Compressed document '{}' ({} bytes)",
                    document_id,
                    result.file_metadata.as_ref().map(|m| m.size).unwrap_or(0)
                );
                crate::sys::output_registry::remember(
                    &app,
                    std::path::Path::new(&result.file_path),
                );
                if let Some(pages) = &result.page_outputs {
                    for page in pages {
                        crate::sys::output_registry::remember(
                            &app,
                            std::path::Path::new(&page.file_path),
                        );
                    }
                }
                let media_id = result.document_id.clone();
                results.lock().unwrap().insert(
                    media_id,
                    MediaCompressionResult::Document(result.clone()),
                );

                let window = app.clone();
                let individual_result = BatchMediaIndividualCompressionResult {
                    batch_id: batch_id.clone(),
                    result: MediaCompressionResult::Document(result),
                };
                let _ = window.emit(
                    CustomEvents::BatchMediaIndividualCompressionCompletion.as_ref(),
                    individual_result,
                );
            }
            Err(e) => {
                if e == "CANCELLED" {
                    return Err(String::from("CANCELLED"));
                }
                log::error!("Failed to compress document '{}': {}", document_id, e);
            }
        }
    }

    Ok(())
}

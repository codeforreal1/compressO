//! Production native GPUI CompressO desktop application root (`CompressoApp`).
//!
//! Replaces the old skeleton spike as the default entry point (`./target/debug/compresso`).
//! Keeps `--gallery` permanently available for component parity inspection.

mod batch_screen;
mod result_overlay;
mod header;
mod media_info;
mod media_contract;
mod metadata_editor;
mod save_preset;
pub mod document_ui_config;
mod document_screen;
mod image_screen;
pub mod image_transform;
pub mod drop_zone_island;
mod preparation;
pub mod tray_window;
mod watermark_ui;
pub mod image_ui_config;
mod video_screen;
pub mod video_ui_config;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[cfg(not(target_os = "linux"))]
use gpui_kit::component::Root;
use gpui_kit::component::ThemeMode;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    actions, div, point, px, size, AnimationExt, AnyElement, AppContext, Bounds, Context, Entity,
    ExternalPaths, DragMoveEvent, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseButton,
    MouseExitEvent, Menu,
    MenuItem, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement,
    Styled, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBackgroundAppearance,
    WindowBounds, WindowOptions,
};

use serde_json::{json, Value};

use crate::core::history::{append_history, HistoryEntry};

/// Minimum main-window size (logical px). Tauri's was 1080x800,
/// which users found too large; 900x540 keeps the two-panel layout
/// (330px settings panel + preview/timeline) usable at small sizes.
pub(crate) const MIN_WINDOW_W: f32 = 900.0;
pub(crate) const MIN_WINDOW_H: f32 = 540.0;
use crate::core::paths::format_bytes;
use crate::core::probe::{collect_media_paths, format_duration, probe_media, MediaKind, ProbedMedia};
use crate::core::settings::{load_domain_settings, SaveLocation};
use crate::core::video_compress::{
    available_output_path, move_output_file, render_output_stem, CompressionOutput,
};
use video_ui_config::VideoUiConfig;
use crate::core::video_player::VideoPlayerEngine;
use crate::i18n::t_or;
use crate::ui::theme_switcher::ThemePreference;
use crate::ui::tokens::{rgb, rgba, ThemeTokens, UiAccent};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, Card, CardBody, CompressoAssets, CompressoIcon,
    CompressoIconName, DashedBorder, Divider, Image, ImageFit, ImageRadius, SettingsDialog,
    SettingsState, SettingsTriggerButton, TimelineModel, HeroSpinner, Toaster,
    VideoPlayer, VideoTimeline,
};

actions!(
    compresso_app,
    [
        OpenSettings,
        OpenAbout,
        CheckForUpdates,
        AddMedia,
        SaveOutput,
        ToggleFullscreen,
        HideApp,
        HideOthers,
        MinimizeWindow,
        ZoomWindow,
        CloseMainWindow,
        EditUndo,
        EditRedo,
        EditCut,
        EditCopy,
        EditPaste,
        EditSelectAll,
        HelpBugReport,
        HelpFeatureRequest,
        HelpChangelog,
        HelpGithub,
        HelpWebsite,
        CloseSettings,
        QuitApp
    ]
);

/// Pixel-count threshold above which CompressO warns before compressing an
/// image (200 MP, e.g. 50000×50000 = 2,500 MP) unless `allow_large_images` is on.
pub const LARGE_IMAGE_PIXEL_THRESHOLD: u64 = 200_000_000;

pub fn is_very_large_image(media: &ProbedMedia) -> bool {
    if media.kind != MediaKind::Image {
        return false;
    }
    let w = media.width.unwrap_or(0) as u64;
    let h = media.height.unwrap_or(0) as u64;
    w.saturating_mul(h) > LARGE_IMAGE_PIXEL_THRESHOLD
}

#[derive(Clone, Copy, Debug)]
pub struct LargeImageConfirmState {
    pub is_batch: bool,
    pub count: usize,
    pub max_dims: (u32, u32),
    pub allow_always: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CropDragMode {
    Move,
    Tl,
    T,
    Tr,
    R,
    Br,
    B,
    Bl,
    L,
}

#[derive(Clone)]
pub struct CropDragState {
    pub mode: CropDragMode,
    pub start_fx: f64,
    pub start_fy: f64,
    pub start_crop: video_ui_config::CropFractions,
    pub disp_w: f64,
    pub disp_h: f64,
}

/// Active drag state for reordering PDF page tiles (Tauri PageSelection parity).
#[derive(Debug, Clone)]
pub struct DocumentPageDrag {
    pub page: u32,
    pub start_x: f32,
    pub start_y: f32,
    pub active: bool,
    /// Target tile under the pointer plus whether to insert after it.
    pub over: Option<(u32, bool)>,
}

pub struct CompressoApp {
    #[cfg(target_os = "linux")]
    window_geometry: LinuxWindowGeometry,
    pub settings_state: Entity<SettingsState>,
    pub drop_zone_island: Entity<drop_zone_island::DropZoneIslandView>,
    pub timeline_state: Entity<TimelineModel>,
    playhead: Entity<crate::ui::timeline::TimelinePlayhead>,
    pub video_player: Option<VideoPlayerEngine>,
    pub media: Vec<ProbedMedia>,
    pub batch: batch_screen::BatchState,
    pub is_loading_media: bool,
    /// True when appending files onto an existing selection (keeps current screen visible).
    pub is_appending_media: bool,
    /// Total expected media count (existing + collected) for the bottom loading progress bar.
    pub total_loading_media_count: usize,
    pub is_dragging_files: bool,
    /// Forwarded launches from later instances (single-instance socket).
    pub single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    pub video_config: VideoUiConfig,
    pub video_settings_tab: SharedString,
    /// Single-image config/state (Tauri `ImageConfig` parity).
    pub image_config: image_ui_config::ImageUiConfig,
    pub image_settings_tab: SharedString,
    /// Single-document config/state (PDF and Office; Tauri DocumentConfig parity).
    pub document_config: document_ui_config::DocumentUiConfig,
    pub document_settings_tab: SharedString,
    pub document_preset_applied_id: String,
    pub document_preset_snapshot: Option<String>,
    pub document_info_tab: SharedString,
    pub document_metadata: Option<std::collections::BTreeMap<String, String>>,
    pub document_metadata_loading: bool,
    pub document_metadata_for: Option<PathBuf>,
    /// Live PDF viewer entity for the current document/preview source.
    pub document_viewer: Option<Entity<crate::ui::pdf_viewer::PdfView>>,
    pub document_viewer_path: Option<PathBuf>,
    pub document_preview_viewer: Option<Entity<crate::ui::pdf_viewer::PdfView>>,
    pub document_preview_viewer_path: Option<PathBuf>,
    pub pending_release_document_viewers: Vec<Entity<crate::ui::pdf_viewer::PdfView>>,
    pub document_page_input: Entity<gpui_kit::component::input::InputState>,
    pub document_page_input_reset: Option<String>,
    pub document_page_range_input: Entity<gpui_kit::component::input::InputState>,
    pub document_page_range_reset: Option<String>,
    pub document_dark_cell: Rc<Cell<bool>>,
    /// Viewer box width (logical px), resizable by drag handles like Tauri PdfViewer.
    pub document_view_width: f32,
    pub document_view_width_auto: bool,
    /// Active resize drag: `(is_left_handle, start_pointer_x, start_width)`.
    pub document_resize_drag: Option<(bool, f32, f32)>,
    pub document_current_page: u32,
    /// Shift-click range anchor page for page selection tiles.
    pub document_page_anchor: Option<u32>,
    /// In-progress drag-reorder of a page tile.
    pub document_page_drag: Option<DocumentPageDrag>,
    /// Swallow the click synthesized right after a drag-reorder gesture.
    pub document_page_suppress_click: bool,
    /// Window-space bounds of page tiles captured during paint: (x, y, w, h).
    pub document_page_tile_bounds:
        Rc<std::cell::RefCell<std::collections::HashMap<u32, (f32, f32, f32, f32)>>>,
    /// Scroll handle for the 4-column page tile grid.
    pub document_pages_scroll: gpui_kit::ScrollHandle,
    /// Index into compressed page outputs when previewing one page.
    pub document_preview_page: Option<usize>,
    pub document_target_in_mb: bool,
    pub image_dr_info: Option<crate::core::image_dynamic_range::ImageDynamicRangeInfo>,
    /// Rasterized preview for SVG sources (GPUI cannot render SVG).
    pub image_preview_path: Option<PathBuf>,
    pub image_output_preview_path: Option<PathBuf>,
    pub image_preview_loading: bool,
    pub image_output_preview_loading: bool,
    /// Pre-decoded in-memory BGRA preview buffers + synchronous RenderImage
    /// (eliminates black flash on image open & real-time transforms).
    pub img_decoded: Option<image_transform::DecodedPreview>,
    /// Live Transform Editor image (rotated + flipped + straightened, synchronous).
    pub img_tf_render: Option<Arc<gpui_kit::RenderImage>>,
    /// Cropped + transformed Edited preview image (shown by default when editor closes).
    pub img_edited_render: Option<Arc<gpui_kit::RenderImage>>,
    /// Smoothly spring-animated Transform Editor parameters.
    pub img_tf_anim_rotate: f32,
    pub img_tf_anim_flip_x: f32,
    pub img_tf_anim_flip_y: f32,
    pub img_tf_anim_gen: u64,
    pub img_tf_settle_gen: u64,
    /// Transform Editor zoom level (1.0..=4.0) and pan offset.
    pub img_tf_zoom: f32,
    pub img_tf_pan: (f32, f32),
    pub image_compare: bool,
    pub image_compare_frac: f32,
    pub image_compare_drag: bool,
    pub previewing_clip_index: Option<usize>,
    pub image_show_original: bool,
    pub video_show_original: bool,
    pub image_target_in_mb: bool,
    pub image_preset_applied_id: String,
    pub image_preset_snapshot: Option<String>,
    pub image_info_tab: SharedString,
    pub image_info_basic: Option<crate::core::domain::ImageBasicInfo>,
    pub image_info_dimensions: Option<crate::core::domain::ImageDimensions>,
    pub image_info_color: Option<crate::core::domain::ImageColorInfo>,
    pub image_info_exif: Option<crate::core::domain::ExifInfo>,
    pub image_info_loading: bool,
    /// Watermark preview edit state (video/image single screens).
    pub watermark_edit_mode: bool,
    pub watermark_drag: Option<watermark_ui::WatermarkDrag>,
    pub watermark_box_cell: Rc<Cell<(f32, f32, f32, f32)>>,
    pub watermark_dims: Option<(u32, u32)>,
    pub watermark_dims_for: String,
    /// Cached rasterized PNG for SVG watermarks `(source_svg_path, cached_png_path)`.
    pub watermark_svg_preview: Option<(String, PathBuf)>,
    /// Decoded RGBA watermark pixels (max 512px) for live saturation preview.
    pub watermark_decoded: Option<(String, Vec<u8>, u32, u32)>,
    /// Cached saturated `RenderImage` `(source_path, sat_pct, render_image)`.
    pub watermark_sat_render: Option<(String, i32, Arc<gpui_kit::RenderImage>)>,
    pub is_compressing: bool,
    pub compression_progress: f32,
    /// Coarse progress for the video backdrop and system status. The dial
    /// interpolates `compression_progress` independently on animation frames.
    pub display_progress: f32,
    /// Live target-size retry state `(pass, on_cpu)` from `target-size-retry` events.
    pub target_size_retry: Option<(u32, bool)>,
    estimated_output: Option<video_ui_config::SizeEstimate>,
    pub compression_output: Option<CompressionOutput>,
    completion_overlay: Option<result_overlay::CompletionOverlay>,
    /// Source player kept while the output player is previewed, so
    /// "Compress Again" can restore it.
    pub source_player: Option<VideoPlayerEngine>,
    /// Probed dimensions of the compressed output (preview box aspect).
    pub output_dims: Option<(u32, u32)>,
    /// Probed duration (secs) and FPS of the compressed output (header metadata).
    pub output_duration_secs: Option<f64>,
    pub output_fps: Option<f64>,
    /// Lazily extracted slideshow frames shown during compression
    /// (`comp_frames[i]` is the extracted JPG for `comp_frame_times[i]`,
    /// `None` until extracted). Generation invalidates stale work.
    pub comp_frames: Vec<Option<PathBuf>>,
    comp_frame_dir: Option<Arc<tempfile::TempDir>>,
    pub comp_frame_times: Vec<f64>,
    pub comp_generation: u64,
    /// Two-step cancel (Tauri CancelCompression parity): first click
    /// arms "Confirm Cancel" for 5s, second click actually cancels.
    pub cancel_confirm_pending: bool,
    pub is_cancelling: bool,
    cancel_confirm_gen: u64,
    cancel_btn_opacity: f32,
    /// Currently applied preset (id; "standard" initially) and a Debug
    /// snapshot of `video_config` taken at apply time, for revert/save
    /// divergence detection (Tauri PresetSelector parity).
    pub preset_applied_id: String,
    pub preset_snapshot: Option<String>,
    pub preset_save_open: bool,
    save_preset: Option<save_preset::SavePreset>,
    pub is_saving_output: bool,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// Batch id of the in-flight main-window compression (the media
    /// id), sent with the shared cancel event on confirm-cancel.
    pub compression_batch_id: Option<String>,
    pub target_size_unit_gb: bool,
    pub clips_in_minutes: bool,
    /// Transform editor (left preview surface) state.
    pub transform_edit_mode: bool,
    /// Trim editor (expanded timeline with trim track) state.
    pub trim_edit_mode: bool,
    /// When editing trim on a video that also has a transform, lets the user
    /// toggle between previewing the transformed video (default ON) and the
    /// original untransformed video without discarding the transform config.
    pub trim_show_transform: bool,
    pub exit_confirm_open: bool,
    pub large_image_confirm: Option<LargeImageConfirmState>,
    pub last_history_id: Option<String>,
    /// Set to `true` after the user explicitly confirms closing/quitting.
    pub allow_force_close: bool,
    retain_on_close: bool,
    /// Scoped GPUI image cache for all loaded media thumbnails/previews; replaced
    /// on `clear_selection` / `exit_batch_media` so GPUI immediately calls
    /// `cx.drop_image` on every Metal texture and frees all decoded pixels.
    pub media_image_cache: Entity<gpui_kit::RetainAllImageCache>,
    pub transform_still_path: Option<PathBuf>,
    pub transform_render_path: Option<PathBuf>,
    pub transform_render_gen: u64,
    pub transform_render_in_flight: bool,
    pub transform_render_dirty: bool,
    /// Measured (x, y, w, h) of the editor image box in window
    /// coordinates, for crop-drag hit math.
    pub transform_box_cell: Rc<Cell<(f32, f32, f32, f32)>>,
    pub crop_drag: Option<CropDragState>,
    metadata_editor: Option<metadata_editor::Editor>,
    metadata_open: bool,
    pub show_full_info: bool,
    /// File the Media Info modal describes: the input before
    /// compression, the OUTPUT afterwards (saved path once saved,
    /// else the temp output) — the header fully switches to the
    /// output file on completion, so the info must too.
    info_original: bool,
    info_generation: u64,
    header_output: Option<ProbedMedia>,
    header_generation: u64,
    /// Measured (w, h) of the video preview flex area, updated by a
    /// canvas measurer during paint; drives the player box size so the
    /// video fills the available space (like the Tauri preview).
    pub preview_area_cell: Rc<Cell<(f32, f32)>>,
    playback_task: Option<gpui_kit::Task<()>>,
    playback_visible: bool,
    picture_view: Cell<Option<gpui_kit::EntityId>>,
    transport_view: Cell<Option<gpui_kit::EntityId>>,
    // Last measured pane, sampled at engine creation and play boundaries.
    pub preview_cap_cell: Rc<Cell<u32>>,
    /// ⌘/Ctrl currently held (drives the ⌘⇧↵ hint on Process/Cancel).
    pub command_held: bool,
    /// Media Info modal (ⓘ button) state: selected tab, lazily fetched
    /// per-tab ffprobe data (mirrors Tauri VideoInfo's tabbed modal).
    pub info_tab: SharedString,
    pub info_container: Option<crate::core::domain::ContainerInfo>,
    pub info_video_streams: Vec<crate::core::domain::VideoStream>,
    pub info_audio_streams: Vec<crate::core::domain::AudioStream>,
    pub info_subtitle_streams: Vec<crate::core::domain::SubtitleStream>,
    pub info_chapters: Vec<crate::core::domain::Chapter>,
    pub info_fetched: Vec<String>,
    pub info_inflight: Vec<String>,
    pub info_loading: bool,
    pub info_error: Option<String>,
    /// Lazy waveform loading state: chunks are fetched only for the
    /// visible range + one ahead (see `sync_waveform_chunks`). The
    /// generation invalidates in-flight requests when media changes.
    pub waveform_generation: u64,
    pub waveform_inflight: Vec<u32>,
    pub waveform_failed: Vec<u32>,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub focus_handle: FocusHandle,
}

/// One tab's worth of ffprobe data for the Media Info modal.
enum InfoFetch {
    Container(crate::core::domain::ContainerInfo),
    Video(Vec<crate::core::domain::VideoStream>),
    Audio(Vec<crate::core::domain::AudioStream>),
    Subtitles(Vec<crate::core::domain::SubtitleStream>),
    Chapters(Vec<crate::core::domain::Chapter>),
}

/// The file the preview currently describes (source being edited, or the
/// compressed output being previewed) with its derived duration/size/
/// audio presence. Single source of truth for preview setup, waveform
/// requests, and player engines — derive, don't hand-copy per site.
pub(crate) struct PreviewSource {
    pub path: PathBuf,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub has_audio: bool,
    pub is_output: bool,
}

impl CompressoApp {
    pub fn new(
        initial_paths: Vec<PathBuf>,
        #[cfg(target_os = "linux")] window_geometry: LinuxWindowGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
        single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        let toast_store = crate::ui::toast::init(cx);
        cx.observe(&toast_store, |_, _, cx| cx.notify()).detach();

        let loaded = SettingsState::load_from_disk(false);
        let dark = match loaded.theme_pref {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let accent = loaded.accent_rgb;

        UiAccent::set(cx, accent);
        crate::theme::set_window_tint(cx, dark, loaded.tinted_window);
        crate::theme::apply_mode(
            cx,
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
        );
        loaded.sync_backend_runtime();

        let settings_state = cx.new(|_cx| loaded);
        cx.observe(&settings_state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&settings_state, |this, state, _: &crate::ui::settings_dialog::RestartRequested, cx| {
            if !matches!(state.read(cx).update_phase, crate::ui::settings_dialog::UpdatePhase::Ready(_)) {
                return;
            }
            if this.is_saving_output || this.batch.is_saving_all || this.quit_reason().is_some()
                || !crate::core::drop_queue::begin_update_restart()
            {
                crate::ui::toast::warning(cx, t_or("update.busy", "Finish pending work and save outputs before restarting."));
                return;
            }
            crate::ui::settings_dialog::restart_update(state, cx);
        }).detach();

        // CLI and MCP edits arrive on the host thread. Coalesce refreshes and
        // read the latest stores so a queued notification cannot undo a UI edit.
        let host = crate::core::host::AppHandle::new();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let guards = [
            crate::core::domain::CustomEvents::CorePresetsChanged,
            crate::core::domain::CustomEvents::CoreSettingsChanged,
        ].map(|event| {
            let sender = tx.clone();
            let id = host.listen_any(event.as_ref(), move |_| {
                let _ = sender.try_send(());
            });
            crate::core::host::EventListenerGuard::for_app(host.clone(), id)
        });
        cx.on_release(move |_, _| drop(guards)).detach();
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_some() {
                if this.update(cx, |app, cx| {
                    app.settings_state.update(cx, |state, cx| {
                        state.presets_store = crate::core::presets::get(&host);
                        let domain = crate::core::settings::get(&host);
                        state.watched_folders = domain.watched_folders;
                        state.drop_document_preset_id = domain.drop_zone_document_preset_id;
                        state.drop_video_preset_id = domain.drop_zone_video_preset_id;
                        state.drop_image_preset_id = domain.drop_zone_image_preset_id;
                        state.drop_audio_preset_id = domain.drop_zone_audio_preset_id;
                        cx.notify();
                    });
                }).is_err() {
                    break;
                }
            }
        }).detach();

        // Silent startup update check (matching Tauri's post-boot check).
        let upd_settings = settings_state.clone();
        cx.spawn(async move |_this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            let _ = cx.update(|cx| {
                if upd_settings.read(cx).auto_check_updates {
                    crate::ui::settings_dialog::trigger_update_check(
                        upd_settings.clone(),
                        true,
                        cx,
                    );
                }
            });
        })
        .detach();

        let timeline_state = cx.new(|_cx| TimelineModel::new(10.0));
        // Explicit timeline changes (seek, page, edits, first
        // viewport measure) re-evaluates which waveform chunks are
        // needed; `sync_waveform_chunks` no-ops when nothing is missing.
        cx.observe(&timeline_state, |this, tl_ent, cx| {
            // Keep VideoUiConfig::trim_segments synced live with every
            // timeline edit (drag handles, split, delete, undo, redo, reset).
            let (show_trim, segs, show_overlay, overlay_segs) = {
                let tl = tl_ent.read(cx);
                (
                    tl.show_trim_track,
                    tl.trim_segments
                        .iter()
                        .map(|s| crate::core::domain::VideoTrimSegment {
                            start: s.start,
                            end: s.end,
                        })
                        .collect::<Vec<_>>(),
                    tl.show_overlay_track,
                    tl.overlays
                        .iter()
                        .map(|s| crate::core::domain::VideoTrimSegment {
                            start: s.start,
                            end: s.end,
                        })
                        .collect::<Vec<_>>(),
                )
            };
            if show_trim && !segs.is_empty() {
                this.video_config.trim_start_secs = segs.first().map(|s| s.start).unwrap_or(0.0);
                this.video_config.trim_end_secs = segs.last().map(|s| s.end).unwrap_or(0.0);
                this.video_config.trim_segments = segs;
            }
            // Watermark time ranges live on the timeline overlay track
            // (Tauri's `watermark-trim` row); empty means full video.
            if show_overlay {
                if let Some(wm) = this.video_config.watermark.as_mut() {
                    wm.time_ranges = if overlay_segs.is_empty() {
                        None
                    } else {
                        Some(overlay_segs)
                    };
                }
            }
            this.sync_waveform_chunks(cx);
            cx.notify();
        })
        .detach();

        let island_settings = settings_state.clone();
        let drop_zone_island =
            cx.new(|cx| drop_zone_island::DropZoneIslandView::new(island_settings, cx));
        let document_page_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .default_value("1")
        });
        let document_page_range_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).default_value("")
        });

        let mut app = Self {
            #[cfg(target_os = "linux")]
            window_geometry,
            settings_state,
            drop_zone_island,
            playhead: cx.new(|_| crate::ui::timeline::TimelinePlayhead(timeline_state.clone())),
            timeline_state,
            video_player: None,
            media: Vec::new(),
            is_loading_media: false,
            is_appending_media: false,
            total_loading_media_count: 0,
            is_dragging_files: false,
            single_rx,
            video_config: VideoUiConfig::default(),
            video_settings_tab: "video".into(),
            image_config: image_ui_config::ImageUiConfig::default(),
            image_settings_tab: "image".into(),
            document_config: document_ui_config::DocumentUiConfig::default(),
            document_settings_tab: "document".into(),
            document_preset_applied_id: "standard".to_string(),
            document_preset_snapshot: None,
            document_info_tab: "container".into(),
            document_metadata: None,
            document_metadata_loading: false,
            document_metadata_for: None,
            document_viewer: None,
            document_viewer_path: None,
            document_preview_viewer: None,
            document_preview_viewer_path: None,
            pending_release_document_viewers: Vec::new(),
            document_page_input,
            document_page_input_reset: None,
            document_page_range_input,
            document_page_range_reset: None,
            document_dark_cell: Rc::new(Cell::new(dark)),
            document_view_width: 560.0,
            document_view_width_auto: true,
            document_resize_drag: None,
            document_current_page: 1,
            document_page_anchor: None,
            document_page_drag: None,
            document_page_suppress_click: false,
            document_page_tile_bounds: Rc::new(std::cell::RefCell::new(
                std::collections::HashMap::new(),
            )),
            document_pages_scroll: gpui_kit::ScrollHandle::new(),
            document_preview_page: None,
            document_target_in_mb: false,
            image_dr_info: None,
            image_preview_path: None,
            image_output_preview_path: None,
            image_preview_loading: false,
            image_output_preview_loading: false,
            img_decoded: None,
            img_tf_render: None,
            img_edited_render: None,
            img_tf_anim_rotate: 0.0,
            img_tf_anim_flip_x: 1.0,
            img_tf_anim_flip_y: 1.0,
            img_tf_anim_gen: 0,
            img_tf_settle_gen: 0,
            img_tf_zoom: 1.0,
            img_tf_pan: (0.0, 0.0),
            image_compare: crate::core::settings::load_ui_preferences().compare_output,
            image_compare_frac: 0.5,
            image_compare_drag: false,
            previewing_clip_index: None,
            image_show_original: !crate::core::settings::load_ui_preferences().show_edits,
            video_show_original: !crate::core::settings::load_ui_preferences().show_edits,
            image_target_in_mb: false,
            image_preset_applied_id: "standard".to_string(),
            image_preset_snapshot: None,
            image_info_tab: "container".into(),
            image_info_basic: None,
            image_info_dimensions: None,
            image_info_color: None,
            image_info_exif: None,
            image_info_loading: false,
            watermark_edit_mode: false,
            watermark_drag: None,
            watermark_box_cell: Rc::new(Cell::new((0.0, 0.0, 0.0, 0.0))),
            watermark_dims: None,
            watermark_dims_for: String::new(),
            watermark_svg_preview: None,
            watermark_decoded: None,
            watermark_sat_render: None,
            is_compressing: false,
            compression_progress: 0.0,
            display_progress: 0.0,
            target_size_retry: None,
            estimated_output: None,
            compression_output: None,
            completion_overlay: None,
            source_player: None,
            output_dims: None,
            output_duration_secs: None,
            output_fps: None,
            comp_frames: Vec::new(),
            comp_frame_dir: None,
            comp_frame_times: Vec::new(),
            comp_generation: 0,
            cancel_confirm_pending: false,
            is_cancelling: false,
            cancel_confirm_gen: 0,
            cancel_btn_opacity: 1.0,
            preset_applied_id: "standard".to_string(),
            preset_snapshot: None,
            preset_save_open: false,
            save_preset: None,
            is_saving_output: false,
            cancel_flag: None,
            compression_batch_id: None,
            target_size_unit_gb: false,
            clips_in_minutes: true,
            transform_edit_mode: false,
            trim_edit_mode: false,
            trim_show_transform: true,
            exit_confirm_open: false,
            large_image_confirm: None,
            last_history_id: None,
            allow_force_close: false,
            retain_on_close: false,
            media_image_cache: gpui_kit::RetainAllImageCache::new(cx),
            transform_still_path: None,
            transform_render_path: None,
            transform_render_gen: 0,
            transform_render_in_flight: false,
            transform_render_dirty: false,
            transform_box_cell: Rc::new(Cell::new((0.0, 0.0, 0.0, 0.0))),
            crop_drag: None,
            metadata_editor: None,
            metadata_open: false,
            show_full_info: false,
            info_original: false,
            info_generation: 0,
            header_output: None,
            header_generation: 0,
            preview_area_cell: Rc::new(Cell::new((0.0, 0.0))),
            playback_task: None,
            playback_visible: window.is_visible(),
            picture_view: Cell::new(None),
            transport_view: Cell::new(None),
            preview_cap_cell: Rc::new(Cell::new(1920)),
            command_held: false,
            info_tab: "container".into(),
            info_container: None,
            info_video_streams: Vec::new(),
            info_audio_streams: Vec::new(),
            info_subtitle_streams: Vec::new(),
            info_chapters: Vec::new(),
            info_fetched: Vec::new(),
            info_inflight: Vec::new(),
            info_loading: false,
            info_error: None,
            waveform_generation: 0,
            waveform_inflight: Vec::new(),
            waveform_failed: Vec::new(),
            dark,
            accent,
            focus_handle,
            batch: batch_screen::BatchState::default(),
        };
        cx.subscribe(
            &app.document_page_input,
            |this: &mut Self,
                input: Entity<gpui_kit::component::input::InputState>,
                ev: &gpui_kit::component::input::InputEvent,
                cx: &mut Context<Self>| {
                use gpui_kit::component::input::InputEvent;
                match ev {
                    InputEvent::PressEnter { .. } => {
                        let raw = input.read(cx).value().to_string();
                        let parsed = raw.trim().parse::<u32>().ok();
                        match parsed {
                            Some(n) if n >= 1 => {
                                this.document_jump_to_page(n, cx);
                                this.document_page_input_reset =
                                    Some(this.document_current_page.to_string());
                            }
                            _ => {
                                this.document_page_input_reset =
                                    Some(this.document_current_page.to_string());
                            }
                        }
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        this.document_page_input_reset =
                            Some(this.document_current_page.to_string());
                        cx.notify();
                    }
                    _ => {}
                }
            },
        )
        .detach();
        cx.subscribe(
            &app.document_page_range_input,
            |this: &mut Self,
                input: Entity<gpui_kit::component::input::InputState>,
                ev: &gpui_kit::component::input::InputEvent,
                cx: &mut Context<Self>| {
                use gpui_kit::component::input::InputEvent;
                if !matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let page_count = this
                    .active_single_media()
                    .and_then(|m| m.document_info.as_ref())
                    .map(|i| i.page_count)
                    .unwrap_or(0);
                if page_count == 0 || !this.document_config.should_select_pages {
                    return;
                }
                let raw = input.read(cx).value().to_string();
                if this.document_config.apply_page_ranges(&raw, page_count) {
                    this.document_page_anchor = None;
                    this.after_document_config_change(cx);
                }
                let formatted = document_ui_config::format_page_ranges(
                    &this.document_config.ordered_selection(page_count),
                );
                this.document_page_range_reset = Some(formatted);
                cx.notify();
            },
        )
        .detach();
        app.bind_main_window(window, cx);
        // Job callbacks notify the entity even with no window to render it.
        cx.observe_self(|app, _| app.publish_main_status()).detach();
        crate::core::session::init(&crate::core::host::AppHandle::new());
        if !initial_paths.is_empty() {
            app.import_paths(initial_paths, cx);
        } else {
            app.reattach_active_session(cx);
        }
        app
    }

    fn bind_main_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.playback_visible = window.is_visible();
        cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.playback_visible = visibility.is_visible();
            if let Some(engine) = &this.video_player {
                engine.set_visible(this.playback_visible);
                if this.playback_visible {
                    cx.notify();
                }
            }
        }).detach();
        window.focus(&self.focus_handle, cx);
        window.set_background_appearance(if cfg!(target_os = "linux")
            && matches!(window.window_decorations(), gpui_kit::Decorations::Client { .. })
        {
            // Only the shadow outside GPUI's window border is transparent.
            WindowBackgroundAppearance::Transparent
        } else if self.settings_state.read(cx).tinted_window {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        });
        crate::bridge::store_last_bounds(self.bounds_for_restore(window));
        cx.observe_window_bounds(window, |this, window, _cx| {
            let b = this.bounds_for_restore(window);
            crate::bridge::store_last_bounds(b.clone());
            let _ = crate::bridge::save_window_state(&b);
        })
        .detach();
        let close_ent = cx.entity().clone();
        window.on_window_should_close(cx, move |window, cx| {
            close_ent.update(cx, |app, cx| app.should_close_main_window(window, cx))
        });
    }

    /// Import inputs from a legacy on-disk session on a fresh launch.
    pub fn reattach_active_session(&mut self, cx: &mut Context<Self>) {
        let app_handle = crate::core::host::AppHandle::new();
        let Some(session) = crate::core::session::get_active_session(app_handle.clone()) else {
            return;
        };
        let existing_paths: Vec<PathBuf> = session
            .items
            .iter()
            .map(|it| PathBuf::from(&it.path_raw))
            .filter(|p| p.exists())
            .collect();
        if existing_paths.is_empty() {
            crate::core::session::clear_active_session(app_handle);
            return;
        }
        log::info!(
            "[session] Reattaching {} media item(s) from active session {} (status={:?})",
            existing_paths.len(),
            session.batch_id,
            session.status
        );
        self.import_paths(existing_paths, cx);
    }

    pub(crate) fn active_single_media(&self) -> Option<&ProbedMedia> {
        self.batch
            .selected_media_index
            .and_then(|i| self.media.get(i))
            .or_else(|| self.media.first())
    }

    /// Mutable access to the active `VideoUiConfig`: in mixed batch mode,
    /// `Audio Settings` edits `batch.common_audio_config` independently of
    /// `Video Settings` (`self.video_config`).
    pub(crate) fn video_cfg_mut(&mut self, is_batch_audio: bool) -> &mut VideoUiConfig {
        if is_batch_audio {
            &mut self.batch.common_audio_config
        } else {
            &mut self.video_config
        }
    }

    /// Unified Escape key handler matching Tauri's exact priority chain:
    /// 1. Settings modal -> close
    /// 2. Media Info modal -> close
    /// 3. Save Preset modal -> close
    /// 4. Transform / Watermark edit mode -> save & exit editor
    /// 5. Customize-One in Batch Mode -> Apply & return to Batch Grid
    /// 6. Single Media or Batch Grid (when idle) -> exit back to Home
    pub fn handle_escape(&mut self, cx: &mut Context<Self>) {
        if self.exit_confirm_open {
            self.exit_confirm_open = false;
            cx.notify();
            return;
        }
        if self.large_image_confirm.is_some() {
            self.large_image_confirm = None;
            cx.notify();
            return;
        }
        if self.settings_state.read(cx).is_open {
            if self.settings_state.read(cx).import_contract_open {
                self.settings_state.update(cx, |s, cx| {
                    s.import_contract_open = false;
                    cx.notify();
                });
                cx.notify();
                return;
            }
            self.settings_state.update(cx, |s, cx| {
                s.is_open = false;
                cx.notify();
            });
            cx.notify();
            return;
        }
        if self.drop_zone_island.read(cx).is_expanded() {
            self.drop_zone_island.update(cx, |island, cx| {
                island.collapse(cx);
            });
            return;
        }
        if self.metadata_open {
            self.metadata_open = false;
            cx.notify();
            return;
        }
        if self.show_full_info {
            self.show_full_info = false;
            cx.notify();
            return;
        }
        if self.preset_save_open || self.document_preview_page.is_some() {
            self.preset_save_open = false;
            if self.document_preview_page.is_some() {
                self.document_preview_page = None;
                if let Some(v) = self.document_preview_viewer.take() {
                    self.pending_release_document_viewers.push(v);
                }
                self.document_preview_viewer_path = None;
            }
            cx.notify();
            return;
        }
        if self.completion_overlay.take().is_some() {
            cx.notify();
            return;
        }
        if self.transform_edit_mode {
            self.exit_transform_edit(cx);
            return;
        }
        if self.trim_edit_mode {
            self.exit_trim_edit(cx);
            return;
        }
        if self.watermark_edit_mode {
            self.watermark_edit_mode = false;
            self.watermark_drag = None;
            cx.notify();
            return;
        }
        if self.previewing_clip_index.is_some() {
            self.close_clip_preview(cx);
            return;
        }
        if self.batch.selected_media_index.is_some() {
            self.apply_customize_media(cx);
            return;
        }
        if !self.media.is_empty() {
            self.request_exit_media(cx);
        }
    }

    // Round up to a small set of playback sizes. Avoid decoding 1280px
    // for a tiny pane or adding another 1.5x on top of Retina scaling.
    fn cap_from_physical(physical_long_side: f32) -> u32 {
        [854, 1080, 1280, 1600].into_iter()
            .find(|&width| physical_long_side <= width as f32)
            .unwrap_or(1600)
    }

    /// Current display-tied preview decode cap (see `preview_cap_cell`).
    fn preview_cap_long_side(&self) -> u32 {
        match self.preview_cap_cell.get() {
            0 => 1920,
            c => c,
        }
    }

    /// Open a specific finished clip in the read-only video player.
    pub fn preview_clip(&mut self, clip_idx: usize, cx: &mut Context<Self>) {
        let Some(clip) = self
            .compression_output
            .as_ref()
            .and_then(|o| o.clips.get(clip_idx))
            .cloned()
        else {
            return;
        };
        let path = clip.saved_path.clone().unwrap_or(clip.temp_path);
        let dur = clip.duration_secs.max(0.1);
        let (w, h, fps, has_audio) = self
            .active_single_media()
            .map(|m| {
                (
                    m.width.unwrap_or(1280),
                    m.height.unwrap_or(720),
                    m.fps.unwrap_or(30.0),
                    m.audio_codec.is_some(),
                )
            })
            .unwrap_or((1280, 720, 30.0, true));
        if let Some(ref prev) = self.video_player {
            prev.stop();
        }
        let engine = VideoPlayerEngine::new(
            path,
            w,
            h,
            dur,
            fps,
            has_audio,
            self.preview_cap_long_side(),
        );
        self.video_player = Some(engine);
        self.previewing_clip_index = Some(clip_idx);
        // Header folder/info targets describe this clip while previewing.
        self.reset_info_state();
        self.reset_timeline_to_preview_source(cx);
        self.seek_video(0.0, cx);
        cx.notify();
    }

    /// Reset the timeline model to whatever the preview currently
    /// describes (clip file inside a clip preview, whole output in the
    /// clips grid, source while editing) — one derivation for all three.
    fn reset_timeline_to_preview_source(&mut self, cx: &mut Context<Self>) {
        self.reset_waveform_state();
        if let Some(src) = self.preview_source() {
            let wf_stride = crate::ui::timeline::model::waveform_chunk_secs(
                src.duration_secs,
                src.size_bytes,
            );
            self.timeline_state.update(cx, |tl, cx| {
                *tl = TimelineModel::new(src.duration_secs);
                tl.has_audio = src.has_audio;
                tl.waveform_chunk_secs = wf_stride;
                cx.notify();
            });
        }
    }

    /// Leave the read-only clip preview and return to the clips grid
    /// (Tauri PreviewClips Close button / Escape).
    pub fn close_clip_preview(&mut self, cx: &mut Context<Self>) {
        if self.previewing_clip_index.take().is_some() {
            if let Some(ref prev) = self.video_player {
                prev.stop();
            }
            // Header targets return to the whole output (first clip).
            self.reset_info_state();
            self.reset_timeline_to_preview_source(cx);
            cx.notify();
        }
    }

    fn publish_main_status(&self) {
        use crate::core::compression_status::{
            update_compression_status, CompressionState, CompressionStatus,
        };
        let mut status = CompressionStatus {
            media_count: self.media.len(),
            importing: self.is_loading_media,
            file_name: match self.media.as_slice() {
                [media] => Some(media.file_name.clone()),
                _ => None,
            },
            ..Default::default()
        };
        if self.is_compressing {
            status.state = CompressionState::Compressing;
            status.is_paused = self.batch.is_paused;
            let pct = if self.media.len() > 1 && self.batch.selected_media_index.is_none() {
                let sum: f32 = self.media.iter()
                    .filter_map(|m| self.batch.items.get(&m.id))
                    .map(|item| if item.is_completed { 100.0 } else { item.progress })
                    .sum();
                sum / self.media.len() as f32
            } else {
                self.display_progress * 100.0
            };
            status.progress = f64::from((pct.clamp(0.0, 100.0) * 10.0).round()) / 10.0;
        } else {
            status.has_unsaved_output = self.has_unsaved_outputs();
            if self.compression_output.is_some()
                || (self.batch.is_process_completed
                    && self.batch.items.values().any(|item| item.output.is_some()))
            {
                status.state = CompressionState::Completed;
                status.progress = 100.0;
            }
        }
        update_compression_status(&crate::core::host::AppHandle::new(), status);
    }

    fn bounds_for_restore(&mut self, window: &Window) -> crate::bridge::SavedWindowBounds {
        let bounds = saved_bounds_from_window(window.window_bounds());
        #[cfg(target_os = "linux")]
        let bounds = self.window_geometry.for_restore(bounds);
        bounds
    }

    fn should_close_main_window(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let b = self.bounds_for_restore(window);
        crate::bridge::store_last_bounds(b.clone());
        let _ = crate::bridge::save_window_state(&b);
        if self.allow_force_close {
            return true;
        }
        let session_compressing = self.is_compressing
            || crate::core::session::is_session_compressing();
        let keep_running = crate::sys::quit::should_keep_running_without_main_window();
        let reason = crate::sys::quit::main_window_close_reason(
            session_compressing,
            keep_running,
            self.quit_reason(),
        );
        if let Some(reason) = reason {
            self.confirm_quit_native(reason, true, cx);
            return false;
        }
        // A hidden decoder waiting for visibility must not outlive its window.
        self.playback_task = None;
        if let Some(player) = &self.video_player {
            player.stop();
        }
        // Decide here because the job can finish before on_window_closed.
        self.retain_on_close = keep_running
            && (self.is_compressing || self.is_saving_output || self.batch.is_saving_all);
        // Hide before closing the last window so macOS window managers
        // can leave the background app running. Dock reopen activates it.
        #[cfg(target_os = "macos")]
        if self.retain_on_close {
            cx.hide();
        }
        true
    }

    fn quit_reason(&self) -> Option<crate::sys::quit::QuitReason> {
        crate::sys::quit::quit_reason_with(self.is_compressing, self.has_unsaved_outputs())
    }

    /// Shows the native quit-confirmation dialog (blocking, on the foreground
    /// executor) and quits the app if the user confirms. Mirrors Tauri
    /// `sys::quit::confirm_quit`: confirming always quits the app, even when
    /// triggered from a window close. Both call sites run from the main
    /// window itself, so the main window is visible and cancelling needs no
    /// reopen step (the tray paths handle their own reopen-on-cancel).
    fn confirm_quit_native(
        &mut self,
        reason: crate::sys::quit::QuitReason,
        is_main_visible: bool,
        cx: &mut Context<Self>,
    ) {
        let texts = crate::sys::quit::quit_dialog_texts(reason, is_main_visible);
        cx.spawn(async move |this, cx| {
            if crate::sys::quit::show_quit_dialog_async(&texts).await {
                let _ = this.update(cx, |app, cx| app.confirm_force_quit(cx));
            }
        })
        .detach();
    }

    pub fn confirm_force_quit(&mut self, cx: &mut Context<Self>) {
        crate::sys::quit::mark_quit_confirmed();
        self.allow_force_close = true;
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(ref p) = self.video_player {
            p.stop();
        }
        if let Some(ref p) = self.source_player {
            p.stop();
        }
        let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
        cx.quit();
    }

    /// Drop an `Arc<RenderImage>` from GPUI's Metal texture atlas if no other
    /// owner still references it.
    pub(crate) fn drop_render_img(
        img: Option<Arc<gpui_kit::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = img {
            if Arc::strong_count(&r) == 1 {
                cx.drop_image(r, None);
            }
        }
    }

    pub(crate) fn set_img_decoded(
        &mut self,
        next: Option<image_transform::DecodedPreview>,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.img_decoded, next);
        Self::drop_render_img(old.map(|d| d.full_render), cx);
    }

    pub(crate) fn set_img_tf_render(
        &mut self,
        next: Option<Arc<gpui_kit::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.img_tf_render, next);
        Self::drop_render_img(old, cx);
    }

    pub(crate) fn set_img_edited_render(
        &mut self,
        next: Option<Arc<gpui_kit::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.img_edited_render, next);
        Self::drop_render_img(old, cx);
    }

    pub(crate) fn clear_all_img_renders(&mut self, cx: &mut Context<Self>) {
        self.set_img_tf_render(None, cx);
        self.set_img_edited_render(None, cx);
        self.set_img_decoded(None, cx);
    }

    pub(crate) fn drop_video_players(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.video_player.take() {
            p.stop();
            Self::drop_render_img(p.take_latest_frame(), cx);
        }
        if let Some(p) = self.source_player.take() {
            p.stop();
            Self::drop_render_img(p.take_latest_frame(), cx);
        }
    }

    /// Replace the scoped `RetainAllImageCache`, dropping all cached file-backed
    /// thumbnails/previews from CPU RAM and the Metal texture atlas immediately.
    pub(crate) fn flush_media_image_cache(&mut self, cx: &mut Context<Self>) {
        self.media_image_cache = gpui_kit::RetainAllImageCache::new(cx);
    }

    /// Whether there are compressed outputs not yet saved to their final destination
    /// (single media, clips, or batch), matching Tauri's `ExitMedia.tsx`.
    pub fn has_unsaved_outputs(&self) -> bool {
        self.compression_output
            .as_ref()
            .is_some_and(Self::compression_output_unsaved)
            || (self.media.len() > 1 && self.batch.has_unsaved_outputs())
    }

    pub(crate) fn compression_output_unsaved(out: &CompressionOutput) -> bool {
        if !out.page_outputs.is_empty() {
            return out.page_outputs.iter().any(|p| p.saved_path.is_none());
        }
        if out.clips.is_empty() {
            out.saved_path.is_none()
        } else {
            out.clips.iter().any(|c| c.saved_path.is_none())
        }
    }

    /// Exit back to the home screen, prompting for confirmation first when
    /// compressed outputs have not been saved yet (Tauri `ExitMedia.tsx` parity).
    pub fn request_exit_media(&mut self, cx: &mut Context<Self>) {
        if self.is_loading_media
            || self.image_preview_loading
            || self.is_compressing
            || self.is_saving_output
            || self.batch.is_saving_all
        {
            return;
        }
        if self.has_unsaved_outputs() {
            self.exit_confirm_open = true;
            cx.notify();
        } else {
            self.clear_selection(cx);
        }
    }

    /// Delete any unsaved temp outputs and return to the home screen.
    pub fn discard_and_exit_media(&mut self, cx: &mut Context<Self>) {
        self.exit_confirm_open = false;
        if let Some(out) = &self.compression_output {
            out.discard_unsaved_files();
        }
        for item in self.batch.items.values() {
            if let Some(out) = &item.output {
                out.discard_unsaved_files();
            }
        }
        self.clear_selection(cx);
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.is_loading_media || self.image_preview_loading {
            return;
        }
        self.drop_video_players(cx);
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        self.media.clear();
        self.batch.reset();
        self.preset_save_open = false;
        self.save_preset = None;
        self.is_compressing = false;
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.target_size_retry = None;
        self.estimated_output = None;
        self.completion_overlay = None;
        self.compression_output = None;
        self.last_history_id = None;
        self.image_output_preview_path = None;
        self.image_output_preview_loading = false;
        crate::core::session::clear_active_session(crate::core::host::AppHandle::new());
        let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
        self.output_dims = None;
        self.output_duration_secs = None;
        self.output_fps = None;
        self.cleanup_comp_frames(cx);
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        self.cancel_flag = None;
        self.compression_batch_id = None;
        self.transform_edit_mode = false;
        self.trim_edit_mode = false;
        self.trim_show_transform = true;
        self.transform_still_path = None;
        self.transform_render_path = None;
        self.transform_render_gen = self.transform_render_gen.wrapping_add(1);
        self.crop_drag = None;
        self.metadata_editor = None;
        self.metadata_open = false;
        self.show_full_info = false;
        self.reset_info_state();
        self.reset_waveform_state();
        self.timeline_state.update(cx, |tl, cx| {
            *tl = TimelineModel::new(0.1);
            cx.notify();
        });
        self.video_config = VideoUiConfig::default();
        self.video_settings_tab = "video".into();
        self.image_config = image_ui_config::ImageUiConfig::default();
        self.image_settings_tab = "image".into();
        self.reset_document_state(cx);
        self.image_dr_info = None;
        self.image_preview_path = None;
        self.image_output_preview_path = None;
        self.image_preview_loading = false;
        self.image_output_preview_loading = false;
        self.clear_all_img_renders(cx);
        self.flush_media_image_cache(cx);
        self.img_tf_anim_rotate = 0.0;
        self.img_tf_anim_flip_x = 1.0;
        self.img_tf_anim_flip_y = 1.0;
        self.img_tf_anim_gen = self.img_tf_anim_gen.wrapping_add(1);
        self.img_tf_settle_gen = self.img_tf_settle_gen.wrapping_add(1);
        self.img_tf_zoom = 1.0;
        self.img_tf_pan = (0.0, 0.0);
        self.image_compare = false;
        self.image_compare_frac = 0.5;
        self.image_compare_drag = false;
        self.previewing_clip_index = None;
        self.image_show_original = false;
        self.video_show_original = false;
        self.image_target_in_mb = false;
        self.image_preset_applied_id = "standard".to_string();
        self.image_preset_snapshot = None;
        self.reset_image_info_state();
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.watermark_dims = None;
        self.watermark_dims_for = String::new();
        cx.notify();
    }

    /// Delete the slideshow frames extracted during compression and
    /// forget them (called on completion, cancellation, and clear so
    /// no redundant JPGs linger in the cache).
    fn cleanup_comp_frames(&mut self, cx: &mut Context<Self>) {
        self.comp_generation = self.comp_generation.wrapping_add(1);
        self.comp_frames.clear();
        self.comp_frame_times.clear();
        if let Some(dir) = self.comp_frame_dir.take() {
            // The worker holds its own reference until FFmpeg exits.
            cx.background_executor().spawn(async move { drop(dir); }).detach();
        }
    }

    /// Arm/disarm the two-step cancel confirmation with a quick
    /// fade-out/swap/fade-in of the button label (Tauri AnimatedLabel
    /// parity). Arming schedules a 5s auto-revert.
    fn set_cancel_confirm(&mut self, pending: bool, cx: &mut Context<Self>) {
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        let gen = self.cancel_confirm_gen;
        cx.spawn(async move |this, cx| {
            // Fade out, swap mid-point, fade back in.
            for step in 1..=6u32 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let o = 1.0 - step as f32 / 6.0;
                let alive = this
                    .update(cx, |app, cx| {
                        if app.cancel_confirm_gen != gen {
                            return false;
                        }
                        app.cancel_btn_opacity = o;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
            let swapped = this
                .update(cx, |app, cx| {
                    if app.cancel_confirm_gen != gen {
                        return false;
                    }
                    app.cancel_confirm_pending = pending;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !swapped {
                return;
            }
            for step in 1..=6u32 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let o = step as f32 / 6.0;
                let alive = this
                    .update(cx, |app, cx| {
                        if app.cancel_confirm_gen != gen {
                            return false;
                        }
                        app.cancel_btn_opacity = o;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
            // Auto-revert after 5s if still armed and still compressing.
            if pending {
                cx.background_executor()
                    .timer(Duration::from_secs(5))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.cancel_confirm_gen == gen
                        && app.cancel_confirm_pending
                        && app.is_compressing
                        && !app.is_cancelling
                    {
                        app.set_cancel_confirm(false, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Second click on the armed Cancel button: actually cancel.
    fn confirm_cancel_compression(&mut self, cx: &mut Context<Self>) {
        if !self.is_compressing || self.is_cancelling {
            return;
        }
        self.is_cancelling = true;
        self.cancel_confirm_pending = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(ref batch_id) = self.compression_batch_id.clone() {
            crate::core::host::emit_event(
                crate::core::domain::CustomEvents::CancelInProgressCompression.as_ref(),
                json!({ "ids": [batch_id] }),
            );
        }
        cx.notify();
    }

    fn cfg_snapshot(&self) -> String {
        format!("{:?}", self.video_config)
    }

    /// Whether the current config diverged from the applied preset
    /// (drives the preset revert/update/save actions).
    pub fn preset_diverged(&self) -> bool {
        match &self.preset_snapshot {
            Some(s) => *s != self.cfg_snapshot(),
            None => false,
        }
    }

    /// Map internal preset settings (contract-derived JSON, as stored
    /// in `presets.json`) onto the simplified video config. Fields the
    /// simplified config cannot represent (clips, dynamic range,
    /// subtitles, crop, audio tracks) are ignored for now — they land
    /// with the settings-parity phases that add those sections.
    fn apply_preset_settings(&mut self, settings: &Value, name: &str) {
        let source_dims = self
            .media
            .first()
            .and_then(|m| Some((m.width?, m.height?)));
        Self::apply_preset_settings_to(&mut self.video_config, settings, source_dims);
        self.video_config.preset_name = name.to_string();
    }

    fn apply_preset_settings_to(
        cfg: &mut VideoUiConfig,
        settings: &Value,
        source_dims: Option<(u32, u32)>,
    ) {
        cfg.apply_preset_settings(settings, source_dims);
    }

    /// Resolve a preset by id (or case-insensitive name), apply its
    /// settings to the video config, and snapshot for revert/save.
    pub fn apply_video_preset(&mut self, id_or_name: &str, cx: &mut Context<Self>) {
        let preset_type = if self.active_media_is_audio_file() {
            "audio"
        } else {
            "video"
        };
        let resolved = {
            let store = &self.settings_state.read(cx).presets_store;
            if id_or_name.eq_ignore_ascii_case("standard") {
                let p = crate::core::contract::translate::standard_preset(preset_type);
                Some(("standard".to_string(), p.name, p.settings))
            } else {
                store
                    .presets
                    .iter()
                    .find(|p| {
                        p.media_type == preset_type
                            && (p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
                    })
                    .map(|p| (p.id.clone(), p.name.clone(), p.settings.clone()))
            }
        };
        let Some((id, name, settings)) = resolved else {
            return;
        };
        self.apply_preset_settings(&settings, &name);
        self.preset_applied_id = id;
        self.preset_snapshot = Some(self.cfg_snapshot());
        cx.notify();
    }

    /// Inverse of `apply_preset_settings`: the internal preset-settings
    /// JSON for the current config (the same shape `presets.json`
    /// stores and the contract translator consumes).
    fn cfg_to_preset_settings(cfg: &VideoUiConfig) -> Value {
        cfg.to_preset_settings()
    }

    /// Audio-file preset settings only (`audioFilePresetFields` in
    /// Tauri's preset.ts): the subset an audio preset carries.
    fn cfg_to_audio_preset_settings(cfg: &VideoUiConfig) -> Value {
        const AUDIO_KEYS: [&str; 12] = [
            "shouldUseTargetSize",
            "targetSizeInMB",
            "convertToExtension",
            "quality",
            "shouldEnableCustomSpeed",
            "customSpeed",
            "stripFileDates",
            "shouldStripMetadata",
            "shouldEnableCustomAudioCodec",
            "shouldEnableCustomChannel",
            "shouldEnableCustomBitrate",
            "audioConfig",
        ];
        let full = cfg.to_preset_settings();
        let mut map = serde_json::Map::new();
        if let Some(obj) = full.as_object() {
            for k in AUDIO_KEYS {
                if let Some(v) = obj.get(k) {
                    map.insert(k.to_string(), v.clone());
                }
            }
        }
        Value::Object(map)
    }

    fn active_media_is_audio_file(&self) -> bool {
        matches!(
            self.active_single_media().map(|m| m.kind),
            Some(crate::core::probe::MediaKind::Audio)
        )
    }

    /// Overwrite the applied preset with the current settings (tick).
    pub fn update_current_preset(&mut self, cx: &mut Context<Self>) {
        if self.preset_applied_id == "standard" {
            return;
        }
        let settings = if self.active_media_is_audio_file() {
            Self::cfg_to_audio_preset_settings(&self.video_config)
        } else {
            Self::cfg_to_preset_settings(&self.video_config)
        };
        let id = self.preset_applied_id.clone();
        self.settings_state.update(cx, |s, cx| {
            if let Some(p) = s.presets_store.presets.iter_mut().find(|p| p.id == id) {
                p.settings = settings;
            }
            s.persist_presets();
            cx.notify();
        });
        self.preset_snapshot = Some(self.cfg_snapshot());
        cx.notify();
    }

    /// Re-apply the applied preset, discarding all config changes since —
    /// including per-file edits outside presets (trim, watermark, transform,
    /// subtitles, custom thumbnail, audio tracks), matching Tauri's `revertToPreset`.
    pub fn revert_preset(&mut self, cx: &mut Context<Self>) {
        self.transform_edit_mode = false;
        self.trim_edit_mode = false;
        self.trim_show_transform = true;
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.crop_drag = None;
        self.video_show_original = false;

        // Reset per-file video/audio edits outside presets
        self.metadata_editor = None;
        self.metadata_open = false;
        self.video_config.clear_file_edits();
        self.video_config.enable_trim = false;
        self.video_config.trim_start_secs = 0.0;
        self.video_config.trim_end_secs = 0.0;
        self.video_config.trim_segments.clear();
        self.video_config.enable_transform = false;
        self.video_config.rotate_deg = 0;
        self.video_config.flip_h = false;
        self.video_config.flip_v = false;
        self.video_config.straighten = 0.0;
        self.video_config.crop = None;
        self.video_config.crop_aspect = None;
        self.video_config.selected_audio_tracks.clear();
        self.video_config.external_audio_tracks.clear();

        self.watermark_decoded = None;
        if let Some((_, _, old_img)) = self.watermark_sat_render.take() {
            cx.drop_image(old_img, None);
        }
        self.timeline_state.update(cx, |tl, cx| {
            tl.show_trim_track = false;
            tl.reset_trim();
            tl.show_overlay_track = false;
            tl.overlays.clear();
            cx.notify();
        });

        let id = self.preset_applied_id.clone();
        self.apply_video_preset(&id, cx);
        self.sync_video_player_transform();
    }

    pub fn build_export_contract_json(&self, cx: &mut Context<Self>) -> String {
        let contract = self.current_media_contract(&self.settings_state.read(cx).presets_store);
        serde_json::to_string_pretty(&contract).unwrap_or_default()
    }

    /// Tauri ExportContractButton "Copy" action: current contract
    /// JSON to the clipboard.
    pub fn copy_export_contract_json(&mut self, cx: &mut Context<Self>) {
        let json = self.build_export_contract_json(cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(json));
        crate::ui::toast::success(
            cx,
            t_or("contract.copied", "JSON contract copied to clipboard."),
        );
    }

    /// Tauri "Save" action: save-file dialog defaulting to
    /// `{stem}.contract.json` next to the source media.
    pub fn save_export_contract_json(&mut self, cx: &mut Context<Self>) {
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let default_dir = media
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = media
            .file_name
            .rsplit_once('.')
            .map(|(s, _)| s.to_string())
            .unwrap_or_else(|| media.file_name.clone());
        let suggested = format!("{stem}.contract.json");
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let dest = match rx.await {
                Ok(Ok(Some(d))) => Some(d),
                _ => None,
            };
            if let Some(dest) = dest {
                let _ = this.update(cx, |app, cx| {
                    let json = app.build_export_contract_json(cx);
                    match std::fs::write(&dest, json) {
                        Ok(()) => crate::ui::toast::success(
                            cx,
                            crate::i18n::t("contract.exported"),
                        ),
                        Err(_) => crate::ui::toast::error(
                            cx,
                            t_or(
                                "contract.exportFailed",
                                "Could not export JSON contract.",
                            ),
                        ),
                    }
                });
            }
        })
        .detach();
    }

    /// Whether the compressed output replaced the original file
    /// (reconfiguring would recompress the output — Tauri disables it).
    pub fn output_replaced_original(&self) -> bool {
        match (&self.compression_output, self.active_single_media()) {
            (Some(out), Some(media)) => out.original_trashed || out
                .saved_path
                .as_ref()
                .map(|p| p == &media.path)
                .unwrap_or(false),
            _ => false,
        }
    }

    /// Restore the original media view after compression (the redo
    /// action): source player back, output forgotten.
    pub fn reconfigure_to_source(&mut self, cx: &mut Context<Self>) {
        if self.compression_output.is_none() || self.is_compressing || self.output_replaced_original() {
            return;
        }
        if self.batch.merge_sources.is_some() {
            self.redo_batch_compression(cx);
            return;
        }
        // Stop any playing output player (and pause source_player) before swapping
        // so its FFmpeg video/audio threads and poll loop terminate immediately.
        if let Some(ref p) = self.video_player {
            p.stop();
        }
        if let Some(ref src) = self.source_player {
            src.stop();
        }
        self.completion_overlay = None;
        self.compression_output = None;
        self.last_history_id = None;
        self.image_output_preview_path = None;
        self.image_output_preview_loading = false;
        crate::core::session::clear_active_session(crate::core::host::AppHandle::new());
        let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.output_dims = None;
        self.output_duration_secs = None;
        self.output_fps = None;
        self.reset_info_state();
        self.reset_image_info_state();
        if matches!(
            self.active_single_media().map(|m| m.kind),
            Some(MediaKind::Document)
        ) {
            self.document_preview_page = None;
            self.document_current_page = 1;
            self.document_page_anchor = None;
            self.document_page_drag = None;
            self.sync_document_viewer(cx);
        }
        self.transform_edit_mode = false;
        self.trim_edit_mode = false;
        self.trim_show_transform = true;
        self.crop_drag = None;
        self.image_compare = false;
        self.previewing_clip_index = None;
        let src_info = self.active_single_media().map(|m| {
            (
                m.duration_secs.unwrap_or(10.0).max(0.1),
                m.size_bytes,
                m.audio_codec.is_some(),
            )
        });
        let saved_segs = self.video_config.trim_segments.clone();
        self.reset_waveform_state();
        self.timeline_state.update(cx, |tl, cx| {
            if let Some((dur, sz, has_audio)) = src_info {
                *tl = TimelineModel::new(dur);
                tl.has_audio = has_audio;
                tl.waveform_chunk_secs =
                    crate::ui::timeline::model::waveform_chunk_secs(dur, sz);
                if !saved_segs.is_empty() {
                    tl.trim_segments = saved_segs
                        .iter()
                        .enumerate()
                        .map(|(i, s)| crate::ui::timeline::model::TrimSegment {
                            id: format!("trim-{}", i + 1),
                            start: s.start.clamp(0.0, dur),
                            end: s.end.clamp(0.0, dur),
                        })
                        .filter(|s| s.end > s.start + 0.05)
                        .collect();
                    if tl.trim_segments.is_empty() {
                        tl.reset_trim();
                    }
                }
            } else {
                tl.is_playing = false;
                tl.current_time = 0.0;
            }
            cx.notify();
        });
        if let Some(ref src) = self.source_player {
            self.video_player = Some(src.clone());
            self.sync_video_player_transform();
            src.seek_to(0.0);
        }
        cx.notify();
    }

    pub fn set_video_playing(&mut self, playing: bool, cx: &mut Context<Self>) {
        let Some(player) = self.video_player.clone() else {
            return;
        };
        self.playback_task = None;
        if !playing {
            player.pause();
            self.timeline_state.update(cx, |tl, cx| {
                tl.is_playing = false;
                tl.current_time = player.current_time_secs();
                cx.notify();
            });
            cx.notify();
            return;
        }
        let trim_skip_enabled = self.compression_output.is_none()
            && !self.video_show_original
            && self.video_config.enable_trim;
        let start_t = {
            let tl = self.timeline_state.read(cx);
            let mut t = tl.current_time;
            if (tl.show_trim_track || trim_skip_enabled)
                && tl.is_trimmed()
                && !tl.trim_segments.is_empty()
            {
                let first_start = tl.trim_segments[0].start;
                let last_end = tl.trim_segments.last().unwrap().end;
                if t >= last_end - 0.05 {
                    // At or past the end of the final kept segment: restart from the
                    // beginning of the first kept segment (matching normal EOF replay).
                    t = first_start;
                } else if !tl
                    .trim_segments
                    .iter()
                    .any(|s| t >= s.start - 0.02 && t < s.end - 0.02)
                {
                    // Inside a trimmed-out gap: jump to the next kept segment (or wrap).
                    t = tl
                        .trim_segments
                        .iter()
                        .find(|s| s.start > t)
                        .map(|s| s.start)
                        .unwrap_or(first_start);
                }
            }
            t
        };
        player.set_preview_cap(self.preview_cap_long_side());
        player.set_visible(self.playback_visible);
        player.play_from(start_t);
        self.timeline_state.update(cx, |tl, cx| {
            tl.current_time = start_t;
            tl.is_playing = true;
            cx.notify();
        });
        cx.notify();

        let tl_ent = self.timeline_state.clone();
        let player_poll = player;
        let mut last_frame = player_poll.frame_seq();
        let mut last_tenth = (start_t * 10.0) as u64;
        self.playback_task = Some(cx.spawn(async move |this, cx| loop {
            // Present video and the playhead together. A watchdog keeps
            // trim/EOF handling alive on low-FPS clips and audio tails.
            let executor = cx.background_executor();
            if player_poll.is_audio_only() || !player_poll.is_visible() {
                executor.timer(Duration::from_millis(33)).await;
            } else {
                tokio::select! {
                    biased;
                    _ = player_poll.wait_for_frame() => {},
                    _ = executor.timer(Duration::from_millis(55)) => {},
                }
            }
            let keep_going = this
                .update(cx, |app, cx| {
                    if !app.video_player.as_ref().is_some_and(|p| p.same_engine(&player_poll)) {
                        return false;
                    }
                    if !player_poll.is_playing() {
                        tl_ent.update(cx, |tl, cx| {
                            tl.is_playing = false;
                            tl.current_time = player_poll.current_time_secs();
                            cx.notify();
                        });
                        cx.notify();
                        return false;
                    }
                    let t = player_poll.current_time_secs();
                    let mut jump_to: Option<f64> = None;
                    let mut stop_eof = false;
                    let mut end_reached = false;
                    let trim_active = app.compression_output.is_none()
                        && !app.video_show_original
                        && app.video_config.enable_trim;
                    let page_changed = tl_ent.update(cx, |tl, _| {
                        let old_page = tl.scroll_start;
                        // Skip trimmed-out regions during playback when trim is enabled
                        // and Show edits is ON (never on the already-trimmed output video).
                        if (tl.show_trim_track || trim_active)
                            && tl.is_trimmed()
                            && !tl.trim_segments.is_empty()
                        {
                            let in_seg = tl
                                .trim_segments
                                .iter()
                                .any(|s| t >= s.start - 0.05 && t <= s.end + 0.02);
                            if !in_seg {
                                if let Some(next_seg) =
                                    tl.trim_segments.iter().find(|s| s.start > t)
                                {
                                    jump_to = Some(next_seg.start);
                                    tl.current_time = next_seg.start;
                                } else {
                                    stop_eof = true;
                                    tl.is_playing = false;
                                }
                            } else {
                                tl.current_time = t;
                            }
                        } else {
                            tl.current_time = t;
                        }
                        // Reached the end on the wall clock (the video
                        // stream may have EOF'd earlier, e.g. an audio
                        // tail beyond the last video frame): wait until
                        // the audio stream finishes draining its channel
                        // and CoreAudio buffer before pausing, otherwise
                        // `pause()` kills CoreAudio and cuts off the
                        // final 0.5–1.5s of sound.
                        if tl.current_time >= tl.duration - 0.01 && player_poll.is_audio_done() {
                            end_reached = true;
                            tl.is_playing = false;
                        }
                        tl.ensure_playhead_visible();
                        tl.scroll_start != old_page
                    });
                    // Playback only changes time and paging. A model notification
                    // would also run the trim/overlay edit observer on every tick.
                    if page_changed {
                        app.sync_waveform_chunks(cx);
                    }
                    if stop_eof || end_reached {
                        player_poll.pause();
                        cx.notify();
                        return false;
                    }
                    if let Some(target) = jump_to {
                        player_poll.play_from(target);
                    }
                    if app.playback_visible {
                        // Waveform-only previews and timed watermarks still draw
                        // outside the video surface and need the parent clock.
                        if player_poll.is_audio_only() || app.watermark_edit_mode
                            || (app.video_config.enable_watermark && !app.video_show_original
                                && app.compression_output.is_none())
                        {
                            cx.notify();
                            return true;
                        }
                        gpui_kit::App::notify(cx, app.playhead.entity_id());
                        let tenth = (t * 10.0) as u64;
                        if page_changed || tenth != last_tenth {
                            last_tenth = tenth;
                            if let Some(id) = app.transport_view.get() {
                                gpui_kit::App::notify(cx, id);
                            }
                        }
                        let seq = player_poll.frame_seq();
                        if seq != last_frame {
                            last_frame = seq;
                            if let Some(id) = app.picture_view.get() {
                                gpui_kit::App::notify(cx, id);
                            }
                        }
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        }));
    }

    /// Transport keyboard shortcuts, parity with the Tauri player
    /// (`usePlayPauseOnSpace` + VideoPlayer arrows): Space play/pause,
    /// M mute/unmute, Left/Right seek -/+3s. Fires only while the root
    /// focus handle holds focus — switches/buttons/sliders here never
    /// take keyboard focus, so Space still plays/pauses right after
    /// toggling a setting (Tauri behavior), while text entries,
    /// steppers and other focusable controls keep their keys. Never
    /// fires while a dialog/modal is open or without a loaded video.
    fn any_modal_open(&self, cx: &Context<Self>) -> bool {
        self.settings_state.read(cx).is_open
            || self.metadata_open
            || self.show_full_info
            || self.preset_save_open
            || self.exit_confirm_open
            || self.large_image_confirm.is_some()
    }

    fn is_other_input_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        window
            .focused(cx)
            .is_some_and(|fh| fh != self.focus_handle)
    }

    pub fn handle_transport_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.video_player.is_none() || self.any_modal_open(cx) || self.is_compressing {
            return;
        }
        if self.is_other_input_focused(window, cx) {
            return;
        }
        let ks = &ev.keystroke;
        // Trim editor Undo / Redo (⌘Z / ⌘⇧Z or Ctrl+Z / Ctrl+Shift+Z).
        if self.trim_edit_mode
            && ks.key == "z"
            && (ks.modifiers.platform || ks.modifiers.control)
            && !ks.modifiers.alt
        {
            let is_redo = ks.modifiers.shift;
            self.timeline_state.update(cx, |tl, cx| {
                if is_redo {
                    tl.redo();
                } else {
                    tl.undo();
                }
                cx.notify();
            });
            return;
        }
        if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
            return;
        }
        if self.completion_overlay.is_some() {
            if ks.key == "space" && !ev.is_held {
                self.completion_overlay = None;
                cx.notify();
            }
            return;
        }
        if (self.trim_edit_mode || self.watermark_edit_mode) && !ev.is_held {
            match ks.key.as_str() {
                "c" | "s" => {
                    self.timeline_state.update(cx, |tl, cx| {
                        let t = tl.current_time;
                        if tl.split_at(t) {
                            cx.notify();
                        }
                    });
                    return;
                }
                "i" if self.trim_edit_mode => {
                    self.timeline_state.update(cx, |tl, cx| {
                        if tl.set_in_point_at_playhead() {
                            cx.notify();
                        }
                    });
                    return;
                }
                "o" if self.trim_edit_mode => {
                    self.timeline_state.update(cx, |tl, cx| {
                        if tl.set_out_point_at_playhead() {
                            cx.notify();
                        }
                    });
                    return;
                }
                "backspace" | "delete" => {
                    self.timeline_state.update(cx, |tl, cx| {
                        if tl.delete_selected() {
                            cx.notify();
                        }
                    });
                    return;
                }
                _ => {}
            }
        }
        match ks.key.as_str() {
            "space" => {
                if ev.is_held {
                    return;
                }
                let (playing, cur, dur) = {
                    let tl = self.timeline_state.read(cx);
                    (tl.is_playing, tl.current_time, tl.duration)
                };
                let next = !playing;
                if next && cur >= dur - 0.02 {
                    self.timeline_state.update(cx, |tl, cx| {
                        tl.current_time = 0.0;
                        cx.notify();
                    });
                }
                self.set_video_playing(next, cx);
            }
            "m" => {
                if ev.is_held || self.transform_edit_mode {
                    return;
                }
                let muted = self.timeline_state.read(cx).is_muted;
                let next_muted = !muted;
                if let Some(ref player) = self.video_player {
                    player.set_muted(next_muted);
                }
                self.timeline_state.update(cx, |tl, cx| {
                    tl.is_muted = next_muted;
                    cx.notify();
                });
                cx.notify();
            }
            "arrowright" | "right" => self.step_seek(3.0, cx),
            "arrowleft" | "left" => self.step_seek(-3.0, cx),
            _ => {}
        }
    }

    fn step_seek(&mut self, delta: f64, cx: &mut Context<Self>) {
        let (cur, dur) = {
            let tl = self.timeline_state.read(cx);
            (tl.current_time, tl.duration)
        };
        let target = (cur + delta).clamp(0.0, dur);
        self.timeline_state.update(cx, |tl, cx| {
            tl.seek(target);
            cx.notify();
        });
        self.seek_video(target, cx);
    }

    /// Open the Media Info modal on the current tab, fetching its
    /// ffprobe data if not already loaded (Tauri VideoInfo parity).
    /// Warm the tab data independently of the modal layout.
    pub fn open_full_info(&mut self, cx: &mut Context<Self>) {
        self.show_full_info = true;
        if matches!(
            self.info_media().map(|m| m.kind),
            Some(crate::core::probe::MediaKind::Document)
        ) {
            if self.document_info_tab.is_empty() {
                self.document_info_tab = "container".into();
            }
            if self.document_info_tab.as_ref() == "metadata"
                || self.info_media().is_some_and(|m| crate::core::ooxml::is_ooxml_extension(&m.extension))
            {
                self.fetch_document_metadata(cx);
            }
            cx.notify();
            return;
        }
        if matches!(
            self.info_media().map(|m| m.kind),
            Some(crate::core::probe::MediaKind::Image)
        ) {
            let tab = self.image_info_tab.to_string();
            self.fetch_image_info_tab(&tab, cx);
            cx.notify();
            return;
        }
        if self.info_tab.is_empty() {
            self.info_tab = "container".into();
        }
        for t in ["container", "video", "audio", "subtitles", "chapters", "metadata"] {
            self.fetch_info_tab_id(t, cx);
        }
    }

    fn fetch_info_tab(&mut self, cx: &mut Context<Self>) {
        let tab = self.info_tab.to_string();
        self.info_loading = false;
        self.info_error = None;
        self.fetch_info_tab_id(&tab, cx);
        cx.notify();
    }

    fn fetch_info_tab_id(&mut self, tab: &str, cx: &mut Context<Self>) {
        let tab = tab.to_string();
        if self.info_fetched.iter().any(|t| t == &tab) {
            return;
        }
        if self.info_inflight.iter().any(|t| t == &tab) {
            if tab == self.info_tab.as_ref() {
                self.info_loading = true;
                cx.notify();
            }
            return;
        }
        if tab == "metadata" && self.info_container.is_some() {
            self.info_fetched.push(tab);
            return;
        }
        let Some(media) = self.info_media().cloned() else {
            return;
        };
        let path = media.path
            .to_string_lossy()
            .to_string();
        self.info_inflight.push(tab.clone());
        let show_loading = tab == self.info_tab.as_ref();
        if show_loading {
            self.info_loading = true;
            self.info_error = None;
        }
        cx.notify();
        let generation = self.info_generation;
        let tab_for_store = tab.clone();
        cx.spawn(async move |this, cx| {
            let res = crate::core::host::spawn(async move {
                let mut ff = crate::core::ffprobe::FFPROBE::new_plain()?;
                match tab.as_str() {
                    "video" => Ok(InfoFetch::Video(ff.get_video_streams(&path).await?)),
                    "audio" => Ok(InfoFetch::Audio(ff.get_audio_streams(&path).await?)),
                    "subtitles" => Ok(InfoFetch::Subtitles(
                        ff.get_subtitle_streams(&path).await?,
                    )),
                    "chapters" => Ok(InfoFetch::Chapters(ff.get_chapters(&path).await?)),
                    _ => Ok(InfoFetch::Container(ff.get_container_info(&path).await?)),
                }
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                if app.info_generation != generation { return; }
                app.info_inflight.retain(|t| t != &tab_for_store);
                if tab_for_store == app.info_tab.as_ref() {
                    app.info_loading = false;
                }
                match res {
                    Ok(Ok(data)) => {
                        match data {
                            InfoFetch::Container(c) => {
                                app.info_container = Some(c);
                                app.info_fetched.push("container".to_string());
                            }
                            InfoFetch::Video(v) => app.info_video_streams = v,
                            InfoFetch::Audio(v) => app.info_audio_streams = v,
                            InfoFetch::Subtitles(v) => app.info_subtitle_streams = v,
                            InfoFetch::Chapters(v) => app.info_chapters = v,
                        }
                        if !app.info_fetched.iter().any(|t| t == &tab_for_store) {
                            app.info_fetched.push(tab_for_store);
                        }
                    }
                    Ok(Err(e)) => {
                        if tab_for_store == app.info_tab.as_ref() {
                            app.info_error = Some(e);
                        }
                    }
                    Err(_) => {
                        if tab_for_store == app.info_tab.as_ref() {
                            app.info_error = Some(crate::i18n::t("nativeUi.infoFailed").to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Drop cached Media Info data (called when the loaded media changes).
    fn reset_info_state(&mut self) {
        self.info_generation = self.info_generation.wrapping_add(1);
        self.info_original = false;
        self.info_tab = "container".into();
        self.info_container = None;
        self.info_video_streams.clear();
        self.info_audio_streams.clear();
        self.info_subtitle_streams.clear();
        self.info_chapters.clear();
        self.info_fetched.clear();
        self.info_inflight.clear();
        self.info_loading = false;
        self.info_error = None;
        self.document_info_tab = "container".into();
        self.document_metadata = None;
        self.document_metadata_loading = false;
        self.document_metadata_for = None;
    }

    fn waveform_request_id(generation: u64, chunk_idx: u32) -> String {
        format!("main-timeline-wf-g{generation}-c{chunk_idx}")
    }

    /// Cancel all in-flight waveform requests at the current generation
    /// (core kills the running decode and dequeues the rest). The
    /// in-flight list is kept: completions remove entries as they land,
    /// and cancelled chunks are not marked failed, so a later sync
    /// simply re-requests them.
    fn cancel_waveform_inflight(&self) {
        if self.waveform_inflight.is_empty() {
            return;
        }
        let ids: Vec<String> = self
            .waveform_inflight
            .iter()
            .map(|idx| Self::waveform_request_id(self.waveform_generation, *idx))
            .collect();
        crate::core::host::trigger_cancel(&ids);
    }

    /// Drop all waveform state for the previous media: cancel its
    /// in-flight requests and bump the generation so late completions
    /// are discarded.
    fn reset_waveform_state(&mut self) {
        self.cancel_waveform_inflight();
        self.waveform_generation = self.waveform_generation.wrapping_add(1);
        self.waveform_inflight.clear();
        self.waveform_failed.clear();
    }

    /// Derive what the preview currently shows: the compressed output
    /// (probed duration when available, else the pure config derivation
    /// trim-kept ÷ speed) or the source media. Clip preview keeps the
    /// full-output timeline, so it resolves to the output here.
    pub(crate) fn preview_source(&self) -> Option<PreviewSource> {
        let media = self.active_single_media()?;
        let src_dur = media.duration_secs.unwrap_or(10.0).max(0.1);
        // Inside a clip preview the preview describes that clip file.
        if let Some(idx) = self.previewing_clip_index {
            if let Some(out) = &self.compression_output {
                if let Some(clip) = out.clips.get(idx) {
                    return Some(PreviewSource {
                        path: clip
                            .saved_path
                            .clone()
                            .unwrap_or_else(|| clip.temp_path.clone()),
                        duration_secs: clip.duration_secs.max(0.1),
                        size_bytes: clip.output_size_bytes,
                        has_audio: media.audio_codec.is_some()
                            && !out.extension.eq_ignore_ascii_case("gif"),
                        is_output: true,
                    });
                }
            }
        }
        if self.previewing_clip_index.is_none() {
            if let Some(out) = &self.compression_output {
                let dur = self
                    .output_duration_secs
                    .filter(|d| *d > 0.0)
                    .unwrap_or_else(|| {
                        self.video_config
                            .effective_output_duration_secs(src_dur)
                    });
                let (path, size_bytes) = header::target(out, None, None);
                return Some(PreviewSource {
                    path: path.to_owned(),
                    duration_secs: dur.max(0.1),
                    size_bytes,
                    has_audio: media.audio_codec.is_some()
                        && !out.extension.eq_ignore_ascii_case("gif"),
                    is_output: true,
                });
            }
        }
        Some(PreviewSource {
            path: media.path.clone(),
            duration_secs: src_dur,
            size_bytes: media.size_bytes,
            has_audio: media.audio_codec.is_some(),
            is_output: false,
        })
    }

    /// Whether the transform preview (edited frame) is currently shown:
    /// always in the watermark editor (watermark coordinates are
    /// output-relative), toggle-governed in trim edit, and governed by
    /// "Show edits" elsewhere. One gate for frame-fitting and the
    /// player filter so the two can't drift.
    pub(crate) fn transform_preview_shown(&self) -> bool {
        if self.watermark_edit_mode {
            true
        } else if self.trim_edit_mode {
            self.trim_show_transform
        } else {
            !self.video_show_original
        }
    }

    /// Ensure the waveform chunks covering the visible timeline range
    /// (plus prefetch) are loading or loaded. Called on every timeline
    /// change via the observe hook; cheap when nothing is missing.
    /// Yields entirely while compressing — waveform decode should not
    /// compete with the encode; chunks resume afterwards.
    fn sync_waveform_chunks(&mut self, cx: &mut Context<Self>) {
        if self.is_compressing {
            return;
        }
        if matches!(
            self.active_single_media().map(|m| m.kind),
            Some(MediaKind::Image)
        ) {
            return;
        }
        let (needed, present, chunk_secs, duration, tl_has_audio) = {
            let tl = self.timeline_state.read(cx);
            (
                tl.needed_waveform_chunks(),
                tl.waveform_chunks.keys().copied().collect::<Vec<u32>>(),
                tl.waveform_chunk_secs,
                tl.duration,
                tl.has_audio,
            )
        };
        // Cancel requests that fell out of the needed set (rapid paging).
        let obsolete: Vec<u32> = self
            .waveform_inflight
            .iter()
            .copied()
            .filter(|idx| !needed.contains(idx))
            .collect();
        if !obsolete.is_empty() {
            let ids: Vec<String> = obsolete
                .iter()
                .map(|idx| Self::waveform_request_id(self.waveform_generation, *idx))
                .collect();
            crate::core::host::trigger_cancel(&ids);
            self.waveform_inflight.retain(|idx| needed.contains(idx));
        }
        let missing: Vec<u32> = needed
            .iter()
            .copied()
            .filter(|idx| {
                !present.contains(idx)
                    && !self.waveform_inflight.contains(idx)
                    && !self.waveform_failed.contains(idx)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        // Peaks come from whatever file the preview describes (source or
        // output) — see `preview_source`. Requesting the source while the
        // timeline shows the output stretches the source's opening
        // seconds across it (flat where sped-up audio has sound).
        let Some(src) = self.preview_source() else {
            return;
        };
        // The timeline's probed has_audio is authoritative for outputs
        // (e.g. attached-audio outputs whose source video has none).
        if !(src.has_audio || tl_has_audio)
            || !self.settings_state.read(cx).audio_waveforms
        {
            return;
        }
        let generation = self.waveform_generation;
        let path = src.path.to_string_lossy().to_string();
        for idx in missing {
            self.spawn_waveform_chunk(idx, chunk_secs, duration, generation, path.clone(), cx);
        }
    }

    fn spawn_waveform_chunk(
        &mut self,
        chunk_idx: u32,
        chunk_secs: f64,
        duration: f64,
        generation: u64,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let start = f64::from(chunk_idx) * chunk_secs;
        // FFmpeg stops at EOF. Shortening the stride would also move the seek point.
        if start >= duration {
            return;
        }
        if self.waveform_inflight.contains(&chunk_idx) {
            return;
        }
        self.waveform_inflight.push(chunk_idx);
        let request_id = Self::waveform_request_id(generation, chunk_idx);
        cx.spawn(async move |this, cx| {
            let host_app = crate::core::host::AppHandle::new();
            let raw = crate::core::host::spawn(async move {
                crate::core::waveform::get_audio_waveform(
                    host_app,
                    path,
                    0,
                    chunk_idx,
                    chunk_secs,
                    request_id,
                )
                .await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                if generation != app.waveform_generation {
                    return;
                }
                app.waveform_inflight.retain(|idx| *idx != chunk_idx);
                match raw {
                    Ok(Ok(bytes)) => {
                        let (hz, peaks) =
                            crate::ui::timeline::model::decode_waveform_peaks(&bytes);
                        if peaks.is_empty() {
                            if !app.waveform_failed.contains(&chunk_idx) {
                                app.waveform_failed.push(chunk_idx);
                            }
                        } else {
                            app.timeline_state.update(cx, |tl, cx| {
                                tl.set_waveform_chunk(chunk_idx, hz, peaks);
                                cx.notify();
                            });
                        }
                    }
                    Ok(Err(err)) => {
                        // Cancellation (media change, paging, compression
                        // yield) is not a failure: leave the chunk
                        // requestable by a later sync.
                        if err != "CANCELLED"
                            && !app.waveform_failed.contains(&chunk_idx)
                        {
                            app.waveform_failed.push(chunk_idx);
                        }
                    }
                    Err(_) => {
                        if !app.waveform_failed.contains(&chunk_idx) {
                            app.waveform_failed.push(chunk_idx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn seek_video(&mut self, time_secs: f64, cx: &mut Context<Self>) {
        let Some(player) = self.video_player.clone() else {
            return;
        };
        // Remember transport state: seeking (click/drag/arrows) while
        // playing must resume at the new position once the frame lands;
        // seeking while paused stays paused (engine.seek_to pauses).
        let was_playing = player.is_playing();
        let before_seq = player.frame_seq();
        player.seek_to(time_secs);
        // Poll briefly until the coalesced seek worker delivers the new frame (handles 4K MKV!)
        cx.spawn(async move |this, cx| {
            for _ in 0..25 {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                if player.frame_seq() != before_seq {
                    let _ = this.update(cx, |_app, cx| cx.notify());
                    break;
                }
            }
            if was_playing {
                let _ = this.update(cx, |app, cx| app.set_video_playing(true, cx));
            }
        })
        .detach();
    }

    /// Enter the transform editor: pause playback, extract a still
    /// frame at the current position, and render the transformed
    /// Enter Video Transform edit mode: pauses playback, extracts a crisp still
    /// at the current playhead once, decodes it into our in-memory BGRA preview
    /// buffers, and warps all subsequent Straighten / Rotate / Flip / Zoom edits
    /// in real time with zero FFmpeg spawns and zero black flash.
    pub fn enter_transform_edit(&mut self, cx: &mut Context<Self>) {
        self.set_video_playing(false, cx);
        if self.trim_edit_mode {
            self.exit_trim_edit(cx);
        }
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.transform_edit_mode = true;
        self.img_tf_zoom = 1.0;
        self.img_tf_pan = (0.0, 0.0);
        self.img_tf_anim_rotate = self.video_config.rotate_deg as f32;
        self.img_tf_anim_flip_x = if self.video_config.flip_h { -1.0 } else { 1.0 };
        self.img_tf_anim_flip_y = if self.video_config.flip_v { -1.0 } else { 1.0 };
        if self.video_config.crop.is_none() {
            self.video_config.crop = Some(video_ui_config::CropFractions::full());
        }
        let Some(media) = self.active_single_media().cloned() else {
            cx.notify();
            return;
        };
        // Clear any stale decoded/rendered transform buffers from a prior media
        // so the Transform editor never flashes the previous video's frame.
        let still_matches_media = self
            .transform_still_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(&media.id));
        if !still_matches_media {
            self.clear_all_img_renders(cx);
            self.transform_still_path = None;
        }
        let dur = media.duration_secs.unwrap_or(0.0);
        let t = self
            .timeline_state
            .read(cx)
            .current_time
            .clamp(0.0, (dur - 0.05).max(0.0));
        let Ok(ffmpeg_path) = crate::core::tool_bundle::resolve_tool_path("ffmpeg") else {
            if let Some(thumb) = media.thumbnail_path.clone() {
                self.transform_still_path = Some(thumb.clone());
                self.spawn_decode_video_transform_still(thumb, media.path.clone(), cx);
            }
            cx.notify();
            return;
        };
        let cache = crate::core::paths::app_cache_dir()
            .map(|d| d.join("transform-preview"))
            .unwrap_or_else(|| PathBuf::from("."));
        self.transform_render_gen = self.transform_render_gen.wrapping_add(1);
        let still_gen = self.transform_render_gen;
        let out_path = cache.join(format!("still-{}-{still_gen}.jpg", media.id));
        let src_path = media.path.clone();
        let expected_path = media.path.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let out_bg = out_path.clone();
            let decoded = bg
                .spawn(async move {
                    let _ = std::fs::create_dir_all(out_bg.parent().unwrap_or(&out_bg));
                    let mut cmd = std::process::Command::new(&ffmpeg_path);
                    cmd.args(["-hide_banner", "-loglevel", "error", "-ss"])
                        .arg(format!("{t:.3}"))
                        .arg("-i")
                        .arg(&src_path)
                        .args(["-map", "0:V:0", "-frames:v", "1", "-q:v", "3", "-y"])
                        .arg(&out_bg);
                    cmd.stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    if matches!(cmd.status(), Ok(s) if s.success()) && out_bg.exists() {
                        image_transform::load_decoded_preview(&out_bg)
                    } else {
                        None
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let same = app
                    .active_single_media()
                    .map(|m| m.path == expected_path)
                    .unwrap_or(false);
                if same {
                    if let Some(d) = decoded {
                        app.transform_still_path = Some(out_path);
                        app.set_img_decoded(Some(d), cx);
                        app.render_transform_preview(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn spawn_decode_video_transform_still(
        &mut self,
        still_path: PathBuf,
        expected_path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let decoded = bg
                .spawn(async move { image_transform::load_decoded_preview(&still_path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let same = app
                    .active_single_media()
                    .map(|m| m.path == expected_path)
                    .unwrap_or(false);
                if same {
                    if let Some(d) = decoded {
                        app.set_img_decoded(Some(d), cx);
                        app.render_transform_preview(cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn exit_transform_edit(&mut self, cx: &mut Context<Self>) {
        self.transform_edit_mode = false;
        self.trim_edit_mode = false;
        self.trim_show_transform = true;
        self.crop_drag = None;
        self.img_tf_zoom = 1.0;
        self.img_tf_pan = (0.0, 0.0);
        match self.active_single_media().map(|m| m.kind) {
            Some(MediaKind::Image) => {
                self.image_show_original = false;
                self.commit_image_transform_to_file_and_release(cx);
            }
            Some(MediaKind::Video) => {
                self.video_show_original = false;
                self.refresh_video_edited_preview(cx);
                self.sync_video_player_transform();
            }
            _ => {}
        }
        cx.notify();
    }

    /// Sync the live `VideoPlayerEngine` transform filter with `video_config`
    /// and `video_show_original` so `Show edits` plays the cropped/rotated/
    /// flipped/straightened video live inside the exact transformed area.
    pub(crate) fn sync_video_player_transform(&self) {
        let Some(ref player) = self.video_player else {
            return;
        };
        let show_tf = self.transform_preview_shown();
        let active = self.compression_output.is_none()
            && self.video_config.enable_transform
            && self.video_config.has_transform()
            && show_tf;
        if !active {
            let orig_seed = self.img_decoded.as_ref().map(|d| d.full_render.clone());
            player.set_transform(None, orig_seed);
            return;
        }
        let Some(src) = self.source_dims() else {
            player.set_transform(None, None);
            return;
        };
        let mut filters = self.video_config.preview_filters();
        let (target_w, target_h) = if let Some(cp) = self.video_config.crop_pixels(src) {
            let cw = (cp.width.round() as u32).max(2);
            let ch = (cp.height.round() as u32).max(2);
            let cx = cp.left.round().max(0.0) as u32;
            let cy = cp.top.round().max(0.0) as u32;
            filters.push(format!("crop={cw}:{ch}:{cx}:{cy}"));
            (cw, ch)
        } else {
            let (dw, dh) = self.video_config.displayed_frame_dimensions(src);
            ((dw.round() as u32).max(2), (dh.round() as u32).max(2))
        };
        let (out_w, out_h) =
            crate::core::video_player::compute_preview_dimensions(target_w, target_h, 1280);
        player.set_transform(
            Some(crate::core::video_player::PreviewTransform {
                vf_prefix: filters.join(","),
                out_w,
                out_h,
            }),
            self.img_edited_render.clone(),
        );
    }

    pub(crate) fn refresh_video_edited_preview(&mut self, cx: &mut Context<Self>) {
        let Some(ref decoded) = self.img_decoded else {
            return;
        };
        let params = image_transform::TransformWarpParams {
            rotate_deg: self.video_config.rotate_deg as f32,
            flip_x: if self.video_config.flip_h { -1.0 } else { 1.0 },
            flip_y: if self.video_config.flip_v { -1.0 } else { 1.0 },
            straighten_deg: self.video_config.straighten as f32,
            crop: self.video_config.crop,
            bilinear: false,
        };
        let rendered = image_transform::warp_bgra_to_render(&decoded.work_bgra, params);
        self.set_img_edited_render(Some(rendered), cx);
        self.schedule_video_transform_settle(cx);
    }

    /// Real-time in-memory BGRA warp for Video Transform (Straighten / Rotate / Flip):
    /// synchronous RenderImage on every tick (zero FFmpeg, zero black flash),
    /// followed by a crisp 1200px bilinear settle render 80ms later.
    pub fn render_transform_preview(&mut self, cx: &mut Context<Self>) {
        let Some(ref decoded) = self.img_decoded else {
            return;
        };
        let params = image_transform::TransformWarpParams {
            rotate_deg: self.img_tf_anim_rotate,
            flip_x: self.img_tf_anim_flip_x,
            flip_y: self.img_tf_anim_flip_y,
            straighten_deg: self.video_config.straighten as f32,
            crop: None,
            bilinear: false,
        };
        let rendered = image_transform::warp_bgra_to_render(&decoded.work_bgra, params);
        self.set_img_tf_render(Some(rendered), cx);
        self.schedule_video_transform_settle(cx);
    }

    fn schedule_video_transform_settle(&mut self, cx: &mut Context<Self>) {
        self.img_tf_settle_gen = self.img_tf_settle_gen.wrapping_add(1);
        let gen = self.img_tf_settle_gen;
        let Some(full_bgra) = self.img_decoded.as_ref().map(|d| d.full_bgra.clone()) else {
            return;
        };
        let target_rot = self.video_config.rotate_deg as f32;
        let target_fx = if self.video_config.flip_h { -1.0 } else { 1.0 };
        let target_fy = if self.video_config.flip_v { -1.0 } else { 1.0 };
        let straighten = self.video_config.straighten as f32;
        let crop = self.video_config.crop;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let still_current = this
                .update(cx, |app, _cx| app.img_tf_settle_gen == gen)
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let (tf_img, edited_img) = bg
                .spawn(async move {
                    let tf = image_transform::warp_bgra_to_render(
                        &full_bgra,
                        image_transform::TransformWarpParams {
                            rotate_deg: target_rot,
                            flip_x: target_fx,
                            flip_y: target_fy,
                            straighten_deg: straighten,
                            crop: None,
                            bilinear: true,
                        },
                    );
                    let edited = image_transform::warp_bgra_to_render(
                        &full_bgra,
                        image_transform::TransformWarpParams {
                            rotate_deg: target_rot,
                            flip_x: target_fx,
                            flip_y: target_fy,
                            straighten_deg: straighten,
                            crop,
                            bilinear: true,
                        },
                    );
                    (tf, edited)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.img_tf_settle_gen == gen {
                    app.set_img_tf_render(Some(tf_img), cx);
                    app.set_img_edited_render(Some(edited_img), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Smoothly critically-damped spring animation for Video Rotate 90° and Flip H/V.
    pub(crate) fn animate_video_transform_spring(
        &mut self,
        target_rot_delta: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(work_bgra) = self.img_decoded.as_ref().map(|d| d.work_bgra.clone()) else {
            return;
        };
        self.img_tf_anim_gen = self.img_tf_anim_gen.wrapping_add(1);
        let gen = self.img_tf_anim_gen;
        let target_rot = self.img_tf_anim_rotate + target_rot_delta;
        let target_fx = if self.video_config.flip_h { -1.0 } else { 1.0 };
        let target_fy = if self.video_config.flip_v { -1.0 } else { 1.0 };
        let start_rot = self.img_tf_anim_rotate;
        let start_fx = self.img_tf_anim_flip_x;
        let start_fy = self.img_tf_anim_flip_y;

        cx.spawn(async move |this, cx| {
            let spring_cfg = crate::ui::motion::SPRING_SNAPPY;
            let mut s_rot = gpui_kit::SpringState {
                position: start_rot,
                velocity: 0.0,
            };
            let mut s_fx = gpui_kit::SpringState {
                position: start_fx,
                velocity: 0.0,
            };
            let mut s_fy = gpui_kit::SpringState {
                position: start_fy,
                velocity: 0.0,
            };
            let mut last = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let now = std::time::Instant::now();
                let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.05);
                last = now;
                s_rot = spring_cfg.step(s_rot, target_rot, dt);
                s_fx = spring_cfg.step(s_fx, target_fx, dt);
                s_fy = spring_cfg.step(s_fy, target_fy, dt);
                let done = spring_cfg.is_settled(s_rot, target_rot, 0.15)
                    && spring_cfg.is_settled(s_fx, target_fx, 0.004)
                    && spring_cfg.is_settled(s_fy, target_fy, 0.004);
                let cur_rot = if done { target_rot } else { s_rot.position };
                let cur_fx = if done { target_fx } else { s_fx.position };
                let cur_fy = if done { target_fy } else { s_fy.position };

                let alive = this
                    .update(cx, |app, cx| {
                        if app.img_tf_anim_gen != gen {
                            return false;
                        }
                        app.img_tf_anim_rotate = if done {
                            app.video_config.rotate_deg as f32
                        } else {
                            cur_rot
                        };
                        app.img_tf_anim_flip_x = cur_fx;
                        app.img_tf_anim_flip_y = cur_fy;
                        let rendered = image_transform::warp_bgra_to_render(
                            &work_bgra,
                            image_transform::TransformWarpParams {
                                rotate_deg: cur_rot,
                                flip_x: cur_fx,
                                flip_y: cur_fy,
                                straighten_deg: app.video_config.straighten as f32,
                                crop: None,
                                bilinear: false,
                            },
                        );
                        app.set_img_tf_render(Some(rendered), cx);
                        if done {
                            app.schedule_video_transform_settle(cx);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if done || !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn source_dims(&self) -> Option<(u32, u32)> {
        let m = self.active_single_media()?;
        Some((m.width?, m.height?))
    }

    fn active_is_image(&self) -> bool {
        matches!(self.active_single_media().map(|m| m.kind), Some(MediaKind::Image))
    }

    fn active_crop(&self) -> Option<video_ui_config::CropFractions> {
        if self.active_is_image() {
            self.image_config.crop
        } else {
            self.video_config.crop
        }
    }

    fn active_crop_aspect(&self) -> Option<String> {
        if self.active_is_image() {
            self.image_config.crop_aspect.clone()
        } else {
            self.video_config.crop_aspect.clone()
        }
    }

    fn active_displayed_dims(&self, src: (u32, u32)) -> (f64, f64) {
        if self.active_is_image() {
            self.image_config.displayed_frame_dimensions(src)
        } else {
            self.video_config.displayed_frame_dimensions(src)
        }
    }

    fn set_active_crop(&mut self, c: video_ui_config::CropFractions, src: (u32, u32)) {
        if self.active_is_image() {
            self.image_config.crop = Some(c);
            self.image_config.sync_dimensions_from_crop(src);
        } else {
            self.video_config.crop = Some(c);
            self.video_config.sync_dimensions_from_crop(src);
        }
    }

    fn sync_active_crop_dimensions(&mut self, src: (u32, u32)) {
        if self.active_is_image() {
            self.image_config.sync_dimensions_from_crop(src);
        } else {
            self.video_config.sync_dimensions_from_crop(src);
        }
    }

    /// Begin a crop drag if the press lands on the crop rect, its
    /// 8 handles, or inside it (move).
    pub fn crop_drag_start(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        let (Some(src), Some(crop)) = (self.source_dims(), self.active_crop()) else {
            return;
        };
        let (bx, by, bw, bh) = self.transform_box_cell.get();
        if bw < 10.0 || bh < 10.0 {
            return;
        }
        let fx = ((pos.0 - bx) / bw) as f64;
        let fy = ((pos.1 - by) / bh) as f64;
        let tol_x = 10.0 / bw as f64;
        let tol_y = 10.0 / bh as f64;
        let (l, t, r, b) = (
            crop.left,
            crop.top,
            crop.left + crop.width,
            crop.top + crop.height,
        );
        let near = |v: f64, e: f64, tol: f64| (v - e).abs() <= tol;
        let between = |v: f64, a: f64, b: f64| v >= a && v <= b;
        let mode = if near(fx, l, tol_x) && near(fy, t, tol_y) {
            Some(CropDragMode::Tl)
        } else if near(fx, r, tol_x) && near(fy, t, tol_y) {
            Some(CropDragMode::Tr)
        } else if near(fx, r, tol_x) && near(fy, b, tol_y) {
            Some(CropDragMode::Br)
        } else if near(fx, l, tol_x) && near(fy, b, tol_y) {
            Some(CropDragMode::Bl)
        } else if near(fx, l, tol_x) && between(fy, t, b) {
            Some(CropDragMode::L)
        } else if near(fx, r, tol_x) && between(fy, t, b) {
            Some(CropDragMode::R)
        } else if near(fy, t, tol_y) && between(fx, l, r) {
            Some(CropDragMode::T)
        } else if near(fy, b, tol_y) && between(fx, l, r) {
            Some(CropDragMode::B)
        } else if between(fx, l, r) && between(fy, t, b) {
            Some(CropDragMode::Move)
        } else {
            None
        };
        let Some(mode) = mode else { return };
        let (dw, dh) = self.active_displayed_dims(src);
        self.crop_drag = Some(CropDragState {
            mode,
            start_fx: fx,
            start_fy: fy,
            start_crop: crop,
            disp_w: dw,
            disp_h: dh,
        });
        cx.notify();
    }

    pub fn crop_drag_move(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        let Some(drag) = self.crop_drag.clone() else {
            return;
        };
        let Some(src) = self.source_dims() else { return };
        let (bx, by, bw, bh) = self.transform_box_cell.get();
        if bw < 10.0 || bh < 10.0 {
            return;
        }
        let fx = ((pos.0 - bx) / bw) as f64;
        let fy = ((pos.1 - by) / bh) as f64;
        let dx = fx - drag.start_fx;
        let dy = fy - drag.start_fy;
        let s = drag.start_crop;
        let (r0, b0) = (s.left + s.width, s.top + s.height);
        let min_w = 0.02f64.min(s.width);
        let min_h = 0.02f64.min(s.height);
        let mut c = match drag.mode {
            CropDragMode::Move => video_ui_config::CropFractions {
                left: (s.left + dx).clamp(0.0, (1.0 - s.width).max(0.0)),
                top: (s.top + dy).clamp(0.0, (1.0 - s.height).max(0.0)),
                width: s.width,
                height: s.height,
            },
            CropDragMode::Tl => {
                let l = (s.left + dx).clamp(0.0, r0 - min_w);
                let t = (s.top + dy).clamp(0.0, b0 - min_h);
                video_ui_config::CropFractions {
                    left: l,
                    top: t,
                    width: r0 - l,
                    height: b0 - t,
                }
            }
            CropDragMode::Tr => {
                let r = (r0 + dx).clamp(s.left + min_w, 1.0);
                let t = (s.top + dy).clamp(0.0, b0 - min_h);
                video_ui_config::CropFractions {
                    left: s.left,
                    top: t,
                    width: r - s.left,
                    height: b0 - t,
                }
            }
            CropDragMode::Br => {
                let r = (r0 + dx).clamp(s.left + min_w, 1.0);
                let b = (b0 + dy).clamp(s.top + min_h, 1.0);
                video_ui_config::CropFractions {
                    left: s.left,
                    top: s.top,
                    width: r - s.left,
                    height: b - s.top,
                }
            }
            CropDragMode::Bl => {
                let l = (s.left + dx).clamp(0.0, r0 - min_w);
                let b = (b0 + dy).clamp(s.top + min_h, 1.0);
                video_ui_config::CropFractions {
                    left: l,
                    top: s.top,
                    width: r0 - l,
                    height: b - s.top,
                }
            }
            CropDragMode::L => {
                let l = (s.left + dx).clamp(0.0, r0 - min_w);
                video_ui_config::CropFractions {
                    left: l,
                    top: s.top,
                    width: r0 - l,
                    height: s.height,
                }
            }
            CropDragMode::R => {
                let r = (r0 + dx).clamp(s.left + min_w, 1.0);
                video_ui_config::CropFractions {
                    left: s.left,
                    top: s.top,
                    width: r - s.left,
                    height: s.height,
                }
            }
            CropDragMode::T => {
                let t = (s.top + dy).clamp(0.0, b0 - min_h);
                video_ui_config::CropFractions {
                    left: s.left,
                    top: t,
                    width: s.width,
                    height: b0 - t,
                }
            }
            CropDragMode::B => {
                let b = (b0 + dy).clamp(s.top + min_h, 1.0);
                video_ui_config::CropFractions {
                    left: s.left,
                    top: s.top,
                    width: s.width,
                    height: b - s.top,
                }
            }
        };
        // Aspect lock (crop_aspect): keep the locked pixel ratio,
        // anchored at the opposite corner / centered on edge drags.
        if drag.mode != CropDragMode::Move {
            if let Some(ratio) = self
                .active_crop_aspect()
                .as_deref()
                .and_then(crate::core::planning::crop_ratio_pair_pub)
            {
                let disp_aspect = drag.disp_w.max(1.0) / drag.disp_h.max(1.0);
                let locked_h = |w_frac: f64| w_frac * disp_aspect / ratio;
                let locked_w = |h_frac: f64| h_frac * ratio / disp_aspect;
                match drag.mode {
                    CropDragMode::Br => {
                        c.height = locked_h(c.width).min(1.0 - c.top);
                        c.width = locked_w(c.height).min(1.0 - c.left);
                    }
                    CropDragMode::Tl => {
                        c.width = locked_w(c.height).min(r0);
                        c.height = locked_h(c.width).min(b0);
                        c.left = r0 - c.width;
                        c.top = b0 - c.height;
                    }
                    CropDragMode::Tr => {
                        c.width = locked_w(c.height).min(1.0 - c.left);
                        c.left = c.left.min(1.0 - c.width);
                        c.height = locked_h(c.width);
                        c.top = b0 - c.height;
                    }
                    CropDragMode::Bl => {
                        c.height = locked_h(c.width).min(1.0 - c.top);
                        c.top = c.top.min(1.0 - c.height);
                        c.width = locked_w(c.height);
                        c.left = r0 - c.width;
                    }
                    CropDragMode::R | CropDragMode::L => {
                        c.height = locked_h(c.width);
                        let center = s.top + s.height / 2.0;
                        c.top = (center - c.height / 2.0).clamp(0.0, (1.0 - c.height).max(0.0));
                    }
                    CropDragMode::T | CropDragMode::B => {
                        c.width = locked_w(c.height);
                        let center = s.left + s.width / 2.0;
                        c.left = (center - c.width / 2.0).clamp(0.0, (1.0 - c.width).max(0.0));
                    }
                    CropDragMode::Move => {}
                }
                c.width = c.width.max(0.005);
                c.height = c.height.max(0.005);
            }
        }
        self.set_active_crop(c, src);
        cx.notify();
    }

    pub fn crop_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.crop_drag.take().is_some() {
            if let Some(src) = self.source_dims() {
                self.sync_active_crop_dimensions(src);
            }
            match self.active_single_media().map(|m| m.kind) {
                Some(MediaKind::Image) => self.refresh_image_edited_preview(cx),
                Some(MediaKind::Video) => self.refresh_video_edited_preview(cx),
                _ => {}
            }
            cx.notify();
        }
    }

    /// Native file picker with extension filtering on macOS (`NSOpenPanel`
    /// `allowedContentTypes`, still allowing folder selection when
    /// `directories == true`) and `rfd::AsyncFileDialog` on Windows/Linux.
    /// Post-pick extension validation remains as a safety net.
    pub(crate) fn prompt_filtered_paths(
        prompt: &str,
        files: bool,
        directories: bool,
        multiple: bool,
        extensions: &[&str],
        _cx: &mut Context<Self>,
    ) -> tokio::sync::oneshot::Receiver<Option<Vec<PathBuf>>> {
        crate::sys::fs_ops::open_filtered_paths(prompt, files, directories, multiple, extensions)
    }

    /// Pick an external audio file and attach it to the video
    /// (Tauri AudioTracks "Add audio file"): probed for its first
    /// audio stream/duration, then merged at encode time.
    pub fn add_external_audio_track(&mut self, cx: &mut Context<Self>) {
        use crate::core::contract::spec::AUDIO_INPUT_EXTENSIONS;
        let rx = Self::prompt_filtered_paths(
            t_or("audio.selectFile", "Select an audio file"),
            true,
            false,
            false,
            AUDIO_INPUT_EXTENSIONS,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| AUDIO_INPUT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            if !ext_ok {
                let _ = this.update(cx, |_app, cx| {
                    crate::ui::toast::error(
                        cx,
                        t_or("audio.addFailed", "Could not add the audio file"),
                    );
                });
                return;
            }
            let bg = cx.background_executor().clone();
            let path_bg = path.clone();
            let probed = bg
                .spawn(async move { probe_media(path_bg, None) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match probed {
                    Ok(m) if !m.audio_tracks.is_empty() => {
                        let path_str = path.to_string_lossy().to_string();
                        if !app
                            .video_config
                            .external_audio_tracks
                            .iter()
                            .any(|t| t.path == path_str)
                        {
                            app.video_config
                                .external_audio_tracks
                                .push(video_ui_config::ExternalAudioTrackUi {
                                    path: path_str,
                                    file_name: Some(m.file_name.clone()),
                                    duration: m.duration_secs,
                                });
                        }
                        cx.notify();
                    }
                    _ => {
                        crate::ui::toast::error(
                            cx,
                            t_or("audio.addFailed", "Could not add the audio file"),
                        );
                    }
                }
            });
        })
        .detach();
    }

    /// Pick an external subtitle file (.srt) and attach it with the
    /// default English language (Tauri Subtitles parity).
    pub fn add_subtitle_file(&mut self, cx: &mut Context<Self>) {
        use crate::core::contract::spec::SUBTITLE_EXTENSIONS;
        let rx = Self::prompt_filtered_paths(
            t_or("subtitles.selectFile", "Select subtitle file (SRT)"),
            true,
            false,
            false,
            SUBTITLE_EXTENSIONS,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let is_srt = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| SUBTITLE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            let _ = this.update(cx, |app, cx| {
                if !is_srt {
                    crate::ui::toast::error(
                        cx,
                        t_or("subtitles.selectFailed", "Could not select subtitle file."),
                    );
                    return;
                }
                app.video_config.enable_subtitles = true;
                app.video_config
                    .external_subtitles
                    .push(video_ui_config::ExternalSubtitleUi {
                        path: path.to_string_lossy().to_string(),
                        language: "eng".to_string(),
                        title: Some("English".to_string()),
                        file_name: path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string()),
                    });
                cx.notify();
            });
        })
        .detach();
    }

    /// Pick a custom thumbnail image (png/jpg/jpeg/webp).
    pub fn pick_custom_thumbnail(&mut self, cx: &mut Context<Self>) {
        use crate::core::contract::spec::THUMBNAIL_EXTENSIONS;
        let rx = Self::prompt_filtered_paths(
            t_or("thumbnail.select", "Select thumbnail image."),
            true,
            false,
            false,
            THUMBNAIL_EXTENSIONS,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let ok = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| THUMBNAIL_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            let _ = this.update(cx, |app, cx| {
                if !ok {
                    crate::ui::toast::error(
                        cx,
                        t_or("thumbnail.selectFailed", "Could not select thumbnail image."),
                    );
                    return;
                }
                app.video_config.custom_thumbnail_path =
                    Some(path.to_string_lossy().to_string());
                cx.notify();
            });
        })
        .detach();
    }

    pub fn enter_trim_edit(&mut self, cx: &mut Context<Self>) {
        if self.transform_edit_mode {
            self.exit_transform_edit(cx);
        }
        self.watermark_edit_mode = false;
        self.watermark_drag = None;
        self.trim_edit_mode = true;
        self.trim_show_transform = true;
        self.video_config.enable_trim = true;
        let max_dur = self
            .active_single_media()
            .and_then(|m| m.duration_secs)
            .unwrap_or(60.0)
            .max(1.0);
        if self.video_config.trim_end_secs <= 0.0 {
            self.video_config.trim_end_secs = max_dur;
        }
        self.timeline_state.update(cx, |tl, cx| {
            tl.show_trim_track = true;
            cx.notify();
        });
        self.sync_video_player_transform();
        cx.notify();
    }

    pub fn exit_trim_edit(&mut self, cx: &mut Context<Self>) {
        self.trim_edit_mode = false;
        self.trim_show_transform = true;
        self.timeline_state.update(cx, |tl, cx| {
            tl.show_trim_track = false;
            cx.notify();
        });
        self.sync_video_player_transform();
        cx.notify();
    }

    pub fn start_video_compression(&mut self, cx: &mut Context<Self>) {
        if matches!(self.settings_state.read(cx).update_phase, crate::ui::settings_dialog::UpdatePhase::Restarting) {
            return;
        }
        // Exit any open editor overlays (Transform, Trim, Watermark) without toggling
        // off the underlying enabled settings.
        if self.transform_edit_mode {
            self.exit_transform_edit(cx);
        }
        if self.trim_edit_mode {
            self.exit_trim_edit(cx);
        }
        self.watermark_edit_mode = false;
        self.watermark_drag = None;

        if let Some(ref player) = self.video_player {
            player.stop();
        }
        self.timeline_state.update(cx, |tl, cx| {
            tl.is_playing = false;
            cx.notify();
        });
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let cfg = self.video_config.clone();
        let history_contract = self.current_media_contract(&self.settings_state.read(cx).presets_store);
        let domain = load_domain_settings();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        self.is_compressing = true;
        // Yield waveform decode to the encode: cancel in-flight chunk
        // requests (not marked failed; they re-request when compression
        // finishes and the sync hook resumes).
        self.cancel_waveform_inflight();
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.target_size_retry = None;
        self.estimated_output = None;
        self.completion_overlay = None;
        self.compression_output = None;
        self.last_history_id = None;
        self.image_output_preview_path = None;
        self.image_output_preview_loading = false;
        self.output_dims = None;
        self.output_duration_secs = None;
        self.output_fps = None;
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        self.cancel_flag = Some(cancel.clone());
        self.compression_batch_id = Some(media.id.clone());
        // Plan the compression slideshow: one frame every ~10s of video
        // (capped at 12), extracted lazily during the encode so the
        // preview shows the frame at the timestamp being encoded.
        let comp_duration = media.duration_secs.unwrap_or(10.0).max(1.0);
        let frame_count = ((comp_duration / 10.0).ceil() as usize).clamp(2, 12);
        // Cell midpoints: the first frame sits half a step into the film
        // (t=0 is often black/fade-in) and the last half a step before
        // the end.
        let frame_times: Vec<f64> = (0..frame_count)
            .map(|i| comp_duration * (i as f64 + 0.5) / frame_count as f64)
            .collect();
        self.comp_generation = self.comp_generation.wrapping_add(1);
        let comp_gen = self.comp_generation;
        self.comp_frames = vec![None; frame_count];
        self.comp_frame_times = frame_times.clone();
        cx.notify();
        if media.kind == MediaKind::Video {
            let frame_cancel = cancel.clone();
            let frame_batch = media.id.clone();
            let src_path = media.path.clone();
            let seq_cfg = media.sequence.clone();
            let bg_frames = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                let Some(dir) = bg_frames.spawn(async move {
                    let parent = crate::core::paths::app_cache_dir()?.join("compression-frames");
                    std::fs::create_dir_all(&parent).ok()?;
                    tempfile::tempdir_in(parent).ok().map(Arc::new)
                }).await else { return };
                let frames = Arc::downgrade(&dir);
                let _ = this.update(cx, |app, _| {
                    if app.comp_generation == comp_gen && app.is_compressing {
                        app.comp_frame_dir = Some(dir);
                    }
                });
                for (idx, t) in frame_times.iter().copied().enumerate() {
                    if idx > 0 {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                    }
                    let Some(dir) = frames.upgrade() else { break };
                    if frame_cancel.load(Ordering::SeqCst) { break; }
                    let out_path = dir.path().join(format!("f{idx}.jpg"));
                    let src = src_path.clone();
                    let seq = seq_cfg.clone();
                    let out_bg = out_path.clone();
                    let flag = frame_cancel.clone();
                    let batch_id = frame_batch.clone();
                    let ok = crate::core::host::spawn(async move {
                        let _keep_dir = dir;
                        let Ok(mut cmd) = crate::core::tool_bundle::command_plain("ffmpeg") else {
                            return false;
                        };
                        // Image sequences must be decoded via image2/concat rather than
                        // the first frame alone: a single PNG fed into the JPEG slideshow
                        // extractor fails with mjpeg's non-full-range YUV error, and the
                        // slideshow would stay frozen on frame 1.
                        let seq_input = seq.as_ref().and_then(
                            crate::core::video_player::SequencePreviewInput::from_config,
                        );
                        cmd.args(["-hide_banner", "-loglevel", "error"]);
                        if let Some(ref input) = seq_input {
                            cmd.args(input.args.iter().map(|arg| arg.as_str()));
                            cmd.arg("-i");
                            cmd.arg(&input.input);
                            cmd.args(["-ss", &format!("{t:.3}")]);
                        } else {
                            cmd.args(["-ss", &format!("{t:.3}"), "-i"])
                                .arg(&src);
                        }
                        cmd.args(["-map", "0:V:0", "-frames:v", "1"]);
                        // Exact seek on an image2/concat sequence can negotiate
                        // limited-range YUV, which the mjpeg encoder rejects.
                        if seq_input.is_some() {
                            cmd.args(["-pix_fmt", "rgb24"]);
                        }
                        cmd.args(["-vf", "scale=640:-2", "-q:v", "4", "-y"])
                            .arg(&out_bg);
                        cmd.stdout(std::process::Stdio::null());
                        let Ok(process) = crate::core::media_process::MediaProcessExecutorBuilder::new_plain()
                            .command(cmd)
                            .with_cancel_support(vec![batch_id], None)
                            .build() else { return false };
                        process.spawn_and_wait_with_flag(flag).await.is_ok_and(|s| s.success())
                            && out_bg.exists()
                    }).await.unwrap_or(false);
                    if !ok {
                        continue;
                    }
                    let _ = this.update(cx, |app, cx| {
                        if app.comp_generation == comp_gen {
                            if let Some(slot) = app.comp_frames.get_mut(idx) {
                                *slot = Some(out_path.clone());
                            }
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }

        // Poll progress smoothly on the foreground task while FFmpeg runs on background executor
        let retry_bits = Arc::new(AtomicU32::new(0));
        let retry_read = retry_bits.clone();
        let prog_read = progress_bits.clone();
        let cancel_poll = cancel.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let p = f32::from_bits(prog_read.load(Ordering::Relaxed));
                let rb = retry_read.load(Ordering::Relaxed);
                let retry_state = if rb > 0 {
                    Some((rb >> 1, (rb & 1) != 0))
                } else {
                    None
                };
                let keep_going = this
                    .update(cx, |app, cx| {
                        if !app.is_compressing {
                            return false;
                        }
                        let mut changed = false;
                        if app.target_size_retry != retry_state {
                            app.target_size_retry = retry_state;
                            changed = true;
                        }
                        if app.compression_progress != p {
                            app.compression_progress = p;
                            changed = true;
                        }
                        // Keep the backdrop and system status on the polling clock.
                        let d = app.display_progress;
                        let nd = if (p - d).abs() < 0.003 {
                            p
                        } else {
                            d + (p - d) * 0.18
                        };
                        if (nd - d).abs() > 0.0015 {
                            app.display_progress = nd;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going || cancel_poll.load(Ordering::SeqCst) {
                    let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
                    break;
                }
            }
        })
        .detach();

        let prog_write = progress_bits.clone();
        cx.spawn(async move |this, cx| {
            let media_bg = media.clone();
            let cfg_bg = cfg.clone();
            let domain_bg = domain.clone();
            // Phase 2: build the shared domain config and run the
            // core batch engine (the same path the queue uses);
            // progress arrives as batch events and is forwarded into
            // the existing poll/ease loop via progress_bits.
            let app_handle = crate::core::host::AppHandle::new();
            let domain_cfg = cfg_bg.to_domain_config(&media_bg, &domain_bg);
            let out_ext = domain_cfg.convert_to_extension.clone();
            // Effective output duration (trim segments + speed + 2-pass GIF aware)
            // for turning batch progress events (encoded duration) into a fraction.
            let eff_dur_ms = cfg_bg.progress_duration_ms(
                media_bg.duration_secs.unwrap_or(0.0),
                &out_ext,
            );
            // Forward batch progress events into the existing
            // poll/ease loop (progress_bits). Subscribed before the
            // encode starts so no early progress is missed.
            let mut rx = crate::core::host::subscribe_events();
            let prog_fwd = prog_write.clone();
            let retry_fwd = retry_bits.clone();
            let media_id_fwd = media_bg.id.clone();
            let forwarder = crate::core::host::spawn(async move {
                while let Ok(evt) = rx.recv().await {
                    if evt.name == "target-size-retry" {
                        if evt.payload.get("videoId").and_then(|v| v.as_str())
                            == Some(media_id_fwd.as_str())
                        {
                            let pass = evt
                                .payload
                                .get("pass")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(2) as u32;
                            let on_cpu = evt
                                .payload
                                .get("onCpu")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            retry_fwd.store((pass << 1) | u32::from(on_cpu), Ordering::Relaxed);
                        }
                        continue;
                    }
                    if evt.name
                        != crate::core::domain::CustomEvents::BatchMediaCompressionProgress
                            .as_ref()
                    {
                        continue;
                    }
                    let Ok(batch_prog) = serde_json::from_value::<
                        crate::core::domain::BatchMediaCompressionProgress,
                    >(evt.payload.clone()) else {
                        continue;
                    };
                    if let crate::core::domain::MediaCompressionProgress::Video(vp) =
                        batch_prog.media_progress
                    {
                        if vp.video_id == media_id_fwd {
                            let p = (crate::core::queue_runner::parse_duration_ms(
                                &vp.current_duration,
                            ) / eff_dur_ms)
                                .clamp(0.0, 1.0) as f32;
                            prog_fwd.store(p.to_bits(), Ordering::Relaxed);
                        }
                    }
                }
            });
            // The core batch engine spawns Tokio tasks and child
            // processes, so planning + encoding must run inside the
            // host Tokio runtime (like the queue's wrapper), with the
            // result handed back over a oneshot channel.
            let (tx, rx_res) = tokio::sync::oneshot::channel();
            let (estimate_tx, estimate_rx) = tokio::sync::oneshot::channel();
            let app2 = app_handle.clone();
            let media2 = media_bg.clone();
            let cfg2 = cfg_bg.clone();
            let dom2 = domain_bg.clone();
            let _encode_task = crate::core::host::spawn(async move {
                let mut domain_cfg = domain_cfg;
                let plan_res = cfg2
                    .plan_target_size(&app2, &media2, &dom2, &mut domain_cfg)
                    .await;
                let res: Result<CompressionOutput, String> = match plan_res {
                    Err(e) => Err(e),
                    Ok(estimate) => {
                        let _ = estimate_tx.send(estimate);
                        let items = vec![crate::core::domain::MediaItemConfig {
                            video_config: Some(domain_cfg),
                            image_config: None,
                            document_config: None,
                        }];
                        match crate::core::batch::compress_media_batch(
                            app2.clone(),
                            media2.id.clone(),
                            items,
                            cancel,
                            false,
                        )
                        .await
                        {
                            Ok(batch_result) => {
                                match batch_result.results.get(&media2.id) {
                                    Some(crate::core::domain::MediaCompressionResult::Video(
                                        result,
                                    )) => {
                                        let size = std::fs::metadata(&result.file_path)
                                            .map(|m| m.len())
                                            .unwrap_or(0);
                                        let clips: Vec<crate::core::video_compress::ClipOutput> = result
                                            .clips
                                            .iter()
                                            .enumerate()
                                            .map(|(i, c)| crate::core::video_compress::ClipOutput {
                                                index: (i + 1) as u32,
                                                temp_path: PathBuf::from(&c.file_path),
                                                output_size_bytes: std::fs::metadata(&c.file_path)
                                                    .map(|m| m.len())
                                                    .unwrap_or(0),
                                                duration_secs: (c.end_seconds - c.start_seconds).max(0.0),
                                                start_seconds: c.start_seconds,
                                                end_seconds: c.end_seconds,
                                                saved_path: None,
                                            })
                                            .collect();
                                        let total_out_size = if !clips.is_empty() {
                                            clips.iter().map(|c| c.output_size_bytes).sum()
                                        } else {
                                            size
                                        };
                                        let target_bytes = (cfg2.mode == "targetSize")
                                            .then(|| (cfg2.target_size_mb * 1_000_000.0).floor() as u64);
                                        let missed_ts = target_bytes
                                            .is_some_and(|tb| total_out_size > tb);
                                        let mut output_options: Vec<crate::core::domain::OutputOption> =
                                            Vec::new();
                                        if !result.other_outputs.is_empty() && clips.is_empty() {
                                            output_options.push(crate::core::domain::OutputOption {
                                                file_path: result.file_path.clone(),
                                                size: total_out_size,
                                            });
                                            output_options.extend(result.other_outputs.iter().cloned());
                                            output_options.sort_by_key(|o| o.size);
                                        }
                                        Ok(CompressionOutput {
                                            temp_path: PathBuf::from(&result.file_path),
                                            output_size_bytes: total_out_size,
                                            extension: out_ext.clone(),
                                            saved_path: None,
                                            clips,
                                            page_outputs: Vec::new(),
                                            target_size_not_reached: missed_ts,
                                            output_options,
                                            target_size_bytes: target_bytes,
                                            original_trashed: false,
                                            file_dates: None,
                                            preview_option: None,
                                        })
                                    }
                                    Some(_) => {
                                        Err(crate::i18n::t("compression.unexpectedResult").to_string())
                                    }
                                    None => {
                                        Err(crate::i18n::t("compression.noOutput").to_string())
                                    }
                                }
                            }
                            Err(e) => Err(e),
                        }
                    }
                };
                let _ = tx.send(res);
            });
            if let Ok(Some(estimate)) = estimate_rx.await {
                let _ = this.update(cx, |app, cx| {
                    if app.comp_generation == comp_gen && app.is_compressing {
                        app.estimated_output = Some(estimate);
                        cx.notify();
                    }
                });
            }
            let res: Result<CompressionOutput, String> = rx_res
                .await
                .unwrap_or_else(|_| Err(crate::i18n::t("compression.interrupted").to_string()));
            forwarder.abort();

            let _ = this.update(cx, |app, cx| {
                app.is_compressing = false;
                app.target_size_retry = None;
                app.estimated_output = None;
                app.cancel_flag = None;
                app.compression_batch_id = None;
                app.sync_waveform_chunks(cx);
                let res = CompressionOutput::unless_cancelled(res, app.is_cancelling);
                match res {
                    Ok(mut out) => {
                        out.file_dates = media.source_stamp.filter(|_| !cfg.strip_file_dates);
                        app.compression_progress = 1.0;
                        let presets_store = app.settings_state.read(cx).presets_store.clone();
                        let eff = crate::core::video_compress::resolve_effective_save_config(
                            &domain,
                            &presets_store,
                            &app.preset_applied_id,
                        );
                        let is_larger = out.output_size_bytes > media.size_bytes;
                        let pasted_same_folder = eff.save_location == SaveLocation::SameFolder
                            && crate::core::video_compress::is_in_app_data_dir(&media.path);
                        let auto_save_location_ok =
                            eff.save_location != SaveLocation::Ask && !pasted_same_folder;
                        let should_auto_save =
                            auto_save_location_ok && (!is_larger || eff.save_larger_outputs);

                        if auto_save_location_ok && is_larger && !eff.save_larger_outputs {
                            crate::ui::toast::info(
                                cx,
                                crate::i18n::t_fmt(
                                    "save.largerSkipped_one",
                                    "{{count}} output was larger than the original, so it wasn't saved automatically.",
                                    &[("count", "1")],
                                ),
                            );
                        }

                        if should_auto_save {
                            let target_dir = match eff.save_location {
                                SaveLocation::FixedFolder => eff
                                    .save_folder
                                    .as_deref()
                                    .map(PathBuf::from)
                                    .filter(|p| p.is_dir()),
                                _ => media.path.parent().map(PathBuf::from),
                            };
                            if let Some(dir) = target_dir {
                                let stem = render_output_stem(
                                    &media.path,
                                    &eff.file_name_template,
                                    &cfg.preset_name,
                                );
                                if !out.clips.is_empty() {
                                    let mut first_saved = None;
                                    for clip in &mut out.clips {
                                        if clip.saved_path.is_some() {
                                            if first_saved.is_none() {
                                                first_saved = clip.saved_path.clone();
                                            }
                                            continue;
                                        }
                                        let clip_stem = format!("{stem} - Clip {}", clip.index);
                                        let dest = available_output_path(&dir, &clip_stem, &out.extension);
                                        if move_output_file(&clip.temp_path, &dest, out.file_dates).is_ok() {
                                            if first_saved.is_none() {
                                                first_saved = Some(dest.clone());
                                            }
                                            clip.saved_path = Some(dest);
                                        }
                                    }
                                    if out.clips.iter().all(|c| c.saved_path.is_some()) {
                                        out.finish_group(media.trash_source(eff.replace_original));
                                        out.saved_path = first_saved;
                                    }
                                } else {
                                    let replace_orig = media.trash_source(eff.replace_original);
                                    let dest = if replace_orig.is_some()
                                        && dir == media.path.parent().unwrap_or_else(|| std::path::Path::new(""))
                                        && media.path.file_stem().and_then(|s| s.to_str()) == Some(stem.as_str())
                                        && media.path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case(&out.extension)).unwrap_or(false)
                                    {
                                        media.path.clone()
                                    } else {
                                        available_output_path(&dir, &stem, &out.extension)
                                    };
                                    if let Ok(trashed) = crate::core::video_compress::move_output_file_with_replace(
                                        &out.temp_path,
                                        &dest,
                                        replace_orig,
                                        out.file_dates,
                                    ) {
                                        out.original_trashed = trashed;
                                        out.saved_path = Some(dest);
                                    }
                                }
                            }
                        }

                        // Record in history.json
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let history_id = format!("hist-{now_ms}");
                        app.last_history_id = Some(history_id.clone());
                        let entry = HistoryEntry {
                            id: history_id,
                            completed_at: now_ms,
                            media_type: match media.kind {
                                crate::core::probe::MediaKind::Audio => {
                                    "audio".to_string()
                                }
                                _ => "video".to_string(),
                            },
                            source: "main".to_string(),
                            watch_folder_name: None,
                            group_id: None,
                            folder_name: None,
                            relative_dir: media.relative_dir.clone(),
                            original_path: media.path.to_string_lossy().to_string(),
                            original_size: Some(media.size_bytes),
                            output_path: out
                                .saved_path
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string()),
                            output_size: Some(out.output_size_bytes),
                            output_count: out.output_count(),
                            preset_name: Some(cfg.preset_name.clone()),
                            contract: Some(history_contract),
                        };
                        if let Ok(updated) = append_history(entry) {
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = Arc::new(updated);
                                cx.notify();
                            });
                        }

                        if domain.copy_output_to_clipboard {
                            let clip_paths =
                                crate::core::video_compress::output_files_for_clipboard(&out);
                            Self::copy_paths_to_clipboard(&clip_paths, cx, false);
                        }

                        app.set_completed_output(media.size_bytes, out);
                        app.reset_info_state();
                        app.reset_image_info_state();
                        if load_domain_settings().play_completion_sound {
                            crate::sys::sound::play_completion_sound();
                        }
                        // No completion toast: the preview swap to the
                        // output (and the Save actions) is the feedback.
                        // Hand the preview over to the compressed video:
                        // stop frame extraction, snap the counter to
                        // 100%, then probe the output and swap the
                        // player engine to it (paused at frame 0).
                        app.display_progress = 1.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen = app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        app.cleanup_comp_frames(cx);
                        if let Some(ref o) = app.compression_output {
                            let out_path = o
                                .saved_path
                                .clone()
                                .unwrap_or_else(|| o.temp_path.clone());
                            let generation = app.begin_preview_probe(&out_path,o.output_size_bytes,media.kind);
                            let src_path = media.path.clone();
                            let bg_probe = cx.background_executor().clone();
                            let out_for_probe = out_path.clone();
                            cx.spawn(async move |this, cx| {
                                let probed = bg_probe
                                    .spawn(async move {
                                        crate::core::probe::probe_details(out_for_probe)
                                    })
                                    .await;
                                let _ = this.update(cx, |app, cx| {
                                    let still_same = app
                                        .media
                                        .first()
                                        .map(|m| &m.path == &src_path)
                                        .unwrap_or(false);
                                    if still_same && app.header_generation == generation && app.compression_output.is_some() {
                                        if let Ok(p) = &probed {
                                            app.header_output = Some(p.clone());
                                            let w = p.width.unwrap_or(1280);
                                            let h = p.height.unwrap_or(720);
                                            let out_dur = p.duration_secs.unwrap_or(0.1).max(0.1);
                                            app.output_dims = p.width.zip(p.height);
                                            app.output_duration_secs = p.duration_secs;
                                            app.output_fps = p.fps;
                                            if let Some(ref prev) = app.video_player {
                                                prev.stop();
                                            }
                                            app.video_player = Some(if p.kind == MediaKind::Audio {
                                                VideoPlayerEngine::audio_only(
                                                    out_path.clone(),
                                                    out_dur,
                                                )
                                            } else {
                                                VideoPlayerEngine::new(
                                                    out_path.clone(),
                                                    w,
                                                    h,
                                                    out_dur,
                                                    p.fps.unwrap_or(30.0),
                                                    p.audio_codec.is_some(),
                                                    app.preview_cap_long_side(),
                                                ).with_preview_format(p)
                                            });
                                            // Reset the timeline & waveform cleanly to the finished
                                            // output video (fresh duration, no old trim segments or
                                            // "Final:" badge from before compression).
                                            app.reset_waveform_state();
                                            let wf_stride =
                                                crate::ui::timeline::model::waveform_chunk_secs(
                                                    out_dur,
                                                    p.size_bytes,
                                                );
                                            app.timeline_state.update(cx, |tl, cx| {
                                                *tl = TimelineModel::new(out_dur);
                                                tl.show_trim_track = false;
                                                tl.has_audio = p.audio_codec.is_some();
                                                tl.waveform_chunk_secs = wf_stride;
                                                cx.notify();
                                            });
                                        }
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                    }
                    Err(err) => {
                        app.compression_progress = 0.0;
                        app.display_progress = 0.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen = app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        // Restore the original form: frames deleted,
                        // source player/preview untouched by the encode.
                        app.cleanup_comp_frames(cx);
                        // No cancelled toast (the UI returning to the idle
                        // state is the feedback); real failures still report.
                        if !err.contains("cancelled") {
                            crate::ui::toast::error(cx, err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_paths_to_clipboard(paths: &[PathBuf], cx: &mut gpui_kit::App, manual: bool) {
        if paths.is_empty() && !manual {
            return;
        }
        match crate::sys::fs_ops::write_clipboard_files(paths) {
            Ok(()) if manual => crate::ui::toast::success(cx, crate::i18n::t("common.copied")),
            Ok(()) => {}
            Err(err) => {
                log::warn!("[clipboard] Could not copy output: {err}");
                crate::ui::toast::error(cx, crate::i18n::t("save.copyFailed"));
            }
        }
    }

    pub fn copy_output_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.compression_output.clone() else {
            return;
        };
        let paths = crate::core::video_compress::output_files_for_clipboard(&out);
        Self::copy_paths_to_clipboard(&paths, cx, true);
    }

    /// Tauri `previewOutputOption` parity: select one of the target-size attempts
    /// to preview (before save, swaps the active output; after save, stages
    /// `preview_option` so "Replace saved file" can overwrite the saved file).
    pub fn preview_output_option(
        &mut self,
        option: crate::core::domain::OutputOption,
        cx: &mut Context<Self>,
    ) {
        let Some(ref mut out) = self.compression_output else {
            return;
        };
        let active_path = out
            .preview_option
            .as_ref()
            .map(|p| p.file_path.as_str())
            .unwrap_or_else(|| out.temp_path.to_str().unwrap_or(""));
        if active_path == option.file_path {
            return;
        }
        let target_path = PathBuf::from(&option.file_path);
        if out.saved_path.is_some() {
            if out.temp_path == target_path {
                out.preview_option = None;
            } else {
                out.preview_option = Some(option.clone());
            }
        } else {
            out.temp_path = target_path.clone();
            out.output_size_bytes = option.size;
            out.target_size_not_reached = out
                .target_size_bytes
                .is_some_and(|tb| option.size > tb);
            out.preview_option = None;
        }

        self.completion_overlay = None;
        // Reload the output video player with the chosen attempt.
        let play_path = if out.saved_path.is_some() && out.preview_option.is_none() {
            out.saved_path.clone().unwrap_or(target_path)
        } else {
            target_path
        };
        let dur = self
            .output_duration_secs
            .or_else(|| self.active_single_media().and_then(|m| m.duration_secs))
            .unwrap_or(10.0);
        let (w, h) = self
            .output_dims
            .or_else(|| {
                self.active_single_media()
                    .and_then(|m| m.width.zip(m.height))
            })
            .unwrap_or((1280, 720));
        if let Some(ref p) = self.video_player {
            p.pause();
        }
        let fps = self
            .output_fps
            .or_else(|| self.active_single_media().and_then(|m| m.fps))
            .unwrap_or(30.0);
        let has_audio = self
            .active_single_media()
            .is_some_and(|m| m.audio_codec.is_some());
        let new_player = VideoPlayerEngine::new(
            play_path,
            w,
            h,
            dur,
            fps,
            has_audio,
            self.preview_cap_long_side(),
        );
        self.video_player = Some(new_player);
        cx.notify();
    }

    /// Tauri `replaceSavedOutput` parity: overwrite the already-saved output file
    /// with the currently previewed target-size attempt.
    pub fn replace_saved_output_with_preview(&mut self, cx: &mut Context<Self>) {
        if self.is_saving_output {
            return;
        }
        let (saved_path, preview_opt) = match self.compression_output.as_ref() {
            Some(out) => match (&out.saved_path, &out.preview_option) {
                (Some(saved), Some(opt)) => (saved.clone(), opt.clone()),
                _ => return,
            },
            None => return,
        };
        match std::fs::copy(&preview_opt.file_path, &saved_path) {
            Ok(_) => {
                self.header_output = None;
                if let Some(ref mut out) = self.compression_output {
                    if let Some(stamp) = out.file_dates { stamp.apply_dates(&saved_path); }
                    out.temp_path = PathBuf::from(&preview_opt.file_path);
                    out.output_size_bytes = preview_opt.size;
                    out.target_size_not_reached = out
                        .target_size_bytes
                        .is_some_and(|tb| preview_opt.size > tb);
                    out.preview_option = None;
                }
                if let Some(ref hid) = self.last_history_id {
                    crate::core::history::set_history_output(
                        hid.clone(),
                        saved_path.to_string_lossy().to_string(),
                        Some(preview_opt.size),
                    );
                }
                crate::ui::toast::success(
                    cx,
                    t_or("outputOptions.replaced", "Saved file replaced."),
                );
                cx.notify();
            }
            Err(err) => {
                log::error!("Could not replace saved file: {err}");
                crate::ui::toast::error(cx, crate::i18n::t("save.failed"));
            }
        }
    }

    pub fn save_current_output(&mut self, cx: &mut Context<Self>) {
        if self.is_saving_output {
            return;
        }
        let (Some(media), Some(out)) = (self.active_single_media().cloned(), self.compression_output.clone())
        else {
            return;
        };
        self.is_saving_output = true;
        cx.notify();
        let domain = load_domain_settings();
        let presets_store = self.settings_state.read(cx).presets_store.clone();
        let active_preset_id = if media.kind == MediaKind::Image {
            self.image_preset_applied_id.clone()
        } else if media.kind == MediaKind::Document {
            self.document_preset_applied_id.clone()
        } else {
            self.preset_applied_id.clone()
        };
        let eff = crate::core::video_compress::resolve_effective_save_config(
            &domain,
            &presets_store,
            &active_preset_id,
        );
        let default_dir = media
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let preset_name = if media.kind == MediaKind::Image {
            self.image_config.preset_name.clone()
        } else if media.kind == MediaKind::Document {
            self.document_config.preset_name.clone()
        } else {
            self.video_config.preset_name.clone()
        };
        let stem = render_output_stem(
            &media.path,
            &eff.file_name_template,
            &preset_name,
        );
        let merged = self.batch.merge_sources.is_some();
        let suggested = if merged {
            format!("{stem}_merged.pdf")
        } else {
            format!("{stem}.{}", out.extension)
        };
        let allow_trash = eff.replace_original && !merged;
        if !out.page_outputs.is_empty() {
            let template = eff.file_name_template.clone();
            let preset_for_pages = preset_name.clone();
            if out.page_outputs.len() > 1 {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(t_or("clips.chooseFolder", "Choose folder").into()),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = match rx.await {
                        Ok(Ok(Some(mut paths))) => paths.pop().map(PathBuf::from),
                        _ => None,
                    };
                    let _ = this.update(cx, |app, cx| {
                        app.is_saving_output = false;
                        if let Some(dir) = chosen {
                            let mut saved_count = 0usize;
                            let mut failed_count = 0usize;
                            let mut first_saved: Option<PathBuf> = None;
                            let mut all_saved = false;
                            let mut total_out_size: Option<u64> = None;
                            if let Some(ref mut cur) = app.compression_output {
                                let (_, f, first, _) =
                                    document_screen::save_document_pages_to_dir(
                                        cur,
                                        &dir,
                                        &template,
                                        &preset_for_pages,
                                    );
                                saved_count = cur.page_outputs.len() - f;
                                failed_count = f;
                                first_saved = first;
                                all_saved = cur.page_outputs.iter().all(|p| p.saved_path.is_some());
                                total_out_size = Some(cur.output_size_bytes);
                                if all_saved {
                                    if let Some(ref f) = first_saved {
                                        cur.saved_path = Some(f.clone());
                                        cur.finish_group(media.trash_source(allow_trash));
                                    }
                                }
                            }
                            if all_saved {
                                if let (Some(hid), Some(ref first)) =
                                    (app.last_history_id.clone(), first_saved.as_ref())
                                {
                                    crate::core::history::set_history_output(
                                        hid,
                                        first.to_string_lossy().to_string(),
                                        total_out_size,
                                    );
                                    let updated = crate::core::history::load_history();
                                    app.settings_state.update(cx, |s, cx| {
                                        s.history_entries = Arc::new(updated);
                                        cx.notify();
                                    });
                                }
                            }
                            if failed_count > 0 {
                                if saved_count > 0 {
                                    crate::ui::toast::error(
                                        cx,
                                        document_screen::partial_save_message(saved_count, failed_count),
                                    );
                                } else {
                                    crate::ui::toast::error(cx, t_or("save.failed", "Save failed"));
                                }
                            } else if saved_count > 0 {
                                crate::ui::toast::success(cx, t_or("save.saved", "Saved"));
                            }
                            if first_saved.is_some() {
                                app.reset_info_state();
                                app.reset_image_info_state();
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
            // Single exported page (e.g. PDF -> image): save via the normal file prompt.
            let page_file_name = out
                .page_outputs
                .first()
                .map(|p| p.file_name.clone())
                .unwrap_or_else(|| suggested.clone());
            let suggested_page = crate::core::planning::apply_file_name_template(
                &page_file_name,
                Some(&template),
                Some(&preset_name),
            );
            let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested_page));
            cx.spawn(async move |this, cx| {
                let chosen = match rx.await {
                    Ok(Ok(Some(dest))) => Some(dest),
                    _ => None,
                };
                let _ = this.update(cx, |app, cx| {
                    let mut ok = false;
                    if let Some(dest) = chosen {
                        let dest = document_screen::available_document_destination(dest);
                        let pending_src = app
                            .compression_output
                            .as_ref()
                            .and_then(|o| o.page_outputs.first().map(|p| p.path.clone()));
                        if let Some(src) = pending_src {
                            if let Some(ref mut cur) = app.compression_output {
                                if move_output_file(&src, &dest, cur.file_dates).is_ok() {
                                    if let Some(page) = cur.page_outputs.first_mut() {
                                        page.path = dest.clone();
                                        page.saved_path = Some(dest.clone());
                                    }
                                    cur.temp_path = dest.clone();
                                    cur.saved_path = Some(dest.clone());
                                    cur.finish_group(media.trash_source(allow_trash));
                                    ok = true;
                                } else {
                                    crate::ui::toast::error(
                                        cx,
                                        t_or(
                                            "save.failed",
                                            "Could not save media to the given path.",
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    app.is_saving_output = false;
                    if ok {
                        if let Some(ref dest) = app.compression_output.as_ref().and_then(|o| o.saved_path.clone()) {
                            if let Some(hid) = app.last_history_id.clone() {
                                crate::core::history::set_history_output(
                                    hid,
                                    dest.to_string_lossy().to_string(),
                                    app.compression_output.as_ref().map(|o| o.output_size_bytes),
                                );
                                let updated = crate::core::history::load_history();
                                app.settings_state.update(cx, |s, cx| {
                                    s.history_entries = Arc::new(updated);
                                    cx.notify();
                                });
                            }
                            app.reset_info_state();
                            app.reset_image_info_state();
                            crate::ui::toast::success(cx, t_or("save.saved", "Saved"));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        if !out.clips.is_empty() {
            // Tauri parity (saveCompressedMediaWithPrompt clips branch):
            // pick a folder, then save each unsaved clip into it —
            // already-saved clips are skipped, so a partial save can be
            // retried from the same button.
            let rx = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(t_or("clips.chooseFolder", "Choose folder").into()),
            });
            let stem2 = stem.clone();
            cx.spawn(async move |this, cx| {
                let chosen = match rx.await {
                    Ok(Ok(Some(mut paths))) => paths.pop().map(PathBuf::from),
                    _ => None,
                };
                let _ = this.update(cx, |app, cx| {
                    app.is_saving_output = false;
                    if let Some(dir) = chosen {
                        let mut saved_count = 0usize;
                        let mut failed_count = 0usize;
                        let mut first_saved: Option<PathBuf> = None;
                        let mut all_saved = false;
                        let mut total_out_size: Option<u64> = None;
                        if let Some(ref mut cur) = app.compression_output {
                            let ext = cur.extension.clone();
                            for clip in &mut cur.clips {
                                if clip.saved_path.is_some() {
                                    if first_saved.is_none() {
                                        first_saved = clip.saved_path.clone();
                                    }
                                    continue;
                                }
                                let clip_stem =
                                    format!("{stem2} - Clip {}", clip.index);
                                let dest =
                                    available_output_path(&dir, &clip_stem, &ext);
                                match move_output_file(&clip.temp_path, &dest, cur.file_dates) {
                                    Ok(()) => {
                                        if first_saved.is_none() {
                                            first_saved = Some(dest.clone());
                                        }
                                        clip.saved_path = Some(dest);
                                        saved_count += 1;
                                    }
                                    Err(_) => failed_count += 1,
                                }
                            }
                            all_saved = cur.clips.iter().all(|c| c.saved_path.is_some());
                            total_out_size = Some(cur.output_size_bytes);
                            if all_saved {
                                cur.finish_group(media.trash_source(allow_trash));
                                if let Some(f) = first_saved.clone() {
                                    cur.saved_path = Some(f);
                                }
                            }
                        }
                        if all_saved {
                            if let (Some(hid), Some(ref first)) =
                                (app.last_history_id.clone(), first_saved.as_ref())
                            {
                                crate::core::history::set_history_output(
                                    hid,
                                    first.to_string_lossy().to_string(),
                                    total_out_size,
                                );
                                let updated = crate::core::history::load_history();
                                app.settings_state.update(cx, |s, cx| {
                                    s.history_entries = Arc::new(updated);
                                    cx.notify();
                                });
                            }
                        }
                        if failed_count > 0 {
                            if saved_count > 0 {
                                crate::ui::toast::error(
                                    cx,
                                    document_screen::partial_save_message(saved_count, failed_count),
                                );
                            } else {
                                crate::ui::toast::error(
                                    cx,
                                    t_or("save.failed", "Save failed"),
                                );
                            }
                        } else if saved_count > 0 {
                            crate::ui::toast::success(cx, crate::i18n::t("save.saved"));
                        }
                        if first_saved.is_some() {
                            app.reset_info_state();
                            app.reset_image_info_state();
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let temp_path = out.temp_path.clone();
        let out_size = out.output_size_bytes;
        let file_dates = out.file_dates;
        cx.spawn(async move |this, cx| {
            let chosen = match rx.await {
                Ok(Ok(Some(dest))) => Some(dest),
                _ => None,
            };
            let orig_path_for_replace = media.trash_source(allow_trash);
            let chosen = chosen.map(|dest| {
                if orig_path_for_replace != Some(dest.as_path()) {
                    document_screen::available_document_destination(dest)
                } else {
                    dest
                }
            });
            let res = chosen.as_ref().map(|dest| {
                crate::core::video_compress::move_output_file_with_replace(
                    &temp_path,
                    dest,
                    orig_path_for_replace,
                    file_dates,
                )
            });
            let _ = this.update(cx, |app, cx| {
                app.is_saving_output = false;
                match res {
                    Some(Ok(trashed)) => {
                        if let Some(ref mut cur) = app.compression_output {
                            cur.original_trashed = trashed;
                            cur.saved_path = chosen.clone();
                        }
                        if let (Some(hid), Some(ref dest)) =
                            (app.last_history_id.clone(), chosen.as_ref())
                        {
                            crate::core::history::set_history_output(
                                hid,
                                dest.to_string_lossy().to_string(),
                                Some(out_size),
                            );
                            let updated = crate::core::history::load_history();
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = Arc::new(updated);
                                cx.notify();
                            });
                        }
                        app.reset_info_state();
                        app.reset_image_info_state();
                        crate::ui::toast::success(
                            cx,
                            crate::i18n::t("save.saved"),
                        );
                    }
                    Some(Err(err)) => {
                        crate::ui::toast::error(cx, err);
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_media(&mut self, cx: &mut Context<Self>) {
        let exts = crate::core::contract::spec::all_media_input_extensions();
        let rx = Self::prompt_filtered_paths(
            crate::i18n::t("nativeUi.pick"),
            true,
            true,
            true,
            &exts,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Some(paths)) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    app.import_paths(paths, cx);
                });
            }
        })
        .detach();
    }

    /// ⌘V / Ctrl+V media paste (Tauri ReadFilesFromClipboard parity):
    /// Finder-style file copies and copied images import exactly like
    /// a picker selection; plain text never does. Skipped while a
    /// text entry (or any other control) holds focus — the root view
    /// then isn't the focused element — and while compressing/done.
    /// ⌘⇧Enter / ⌘⇧R (Tauri useCommandShiftShortcut parity): Enter
    /// starts compression, or cancels (two-step confirm) while
    /// compressing; R reconfigures after completion. Never while a
    /// text control holds focus, a dialog is open, or key auto-repeat.
    fn handle_command_shortcut(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &ev.keystroke;
        if ev.is_held || self.any_modal_open(cx) || self.is_other_input_focused(window, cx) {
            return;
        }
        // Home screen Enter opens the file picker (Tauri index.tsx parity).
        if (ks.key == "enter" || ks.key == "return")
            && !ks.modifiers.platform
            && !ks.modifiers.control
            && !ks.modifiers.shift
            && !ks.modifiers.alt
            && self.media.is_empty()
            && !self.is_loading_media
        {
            self.pick_media(cx);
            return;
        }
        let cmd = ks.modifiers.platform || ks.modifiers.control;
        if !cmd || !ks.modifiers.shift || ks.modifiers.alt {
            return;
        }
        if ks.key == "r" {
            if self.media.len() > 1 && self.batch.selected_media_index.is_none() {
                if self.batch.is_process_completed && !self.is_compressing {
                    self.redo_batch_compression(cx);
                }
            } else if self.compression_output.is_some() && !self.is_compressing {
                self.reconfigure_to_source(cx);
            }
            return;
        }
        if ks.key != "enter" && ks.key != "return" {
            return;
        }
        if self.is_compressing {
            if self.is_cancelling {
                return;
            }
            if !self.cancel_confirm_pending {
                self.set_cancel_confirm(true, cx);
            } else {
                self.confirm_cancel_compression(cx);
            }
        } else if self.compression_output.is_none()
            && !self.batch.is_process_completed
            && !self.is_loading_media
            && !self.media.is_empty()
        {
            if self.media.len() > 1 && self.batch.selected_media_index.is_none() {
                self.start_batch_compression(cx);
            } else if matches!(self.active_single_media().map(|m| m.kind), Some(MediaKind::Image)) {
                self.start_image_compression(cx);
            } else if matches!(self.active_single_media().map(|m| m.kind), Some(MediaKind::Document)) {
                self.start_document_compression(cx);
            } else {
                self.start_video_compression(cx);
            }
        }
    }

    fn handle_paste_media(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &ev.keystroke;
        if ks.key != "v"
            || !(ks.modifiers.platform || ks.modifiers.control)
            || ks.modifiers.shift
            || ks.modifiers.alt
        {
            return;
        }
        if self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || self.any_modal_open(cx)
            || self.is_other_input_focused(window, cx)
        {
            return;
        }
        self.import_paths(Self::clipboard_paths(cx), cx);
    }

    fn clipboard_paths(cx: &mut gpui_kit::App) -> Vec<PathBuf> {
        let Some(item) = cx.read_from_clipboard() else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut image_bytes: Option<(gpui_kit::ImageFormat, Vec<u8>)> = None;
        for entry in &item.entries {
            match entry {
                gpui_kit::ClipboardEntry::ExternalPaths(p) => {
                    paths.extend(p.paths().iter().cloned());
                }
                gpui_kit::ClipboardEntry::Image(img) => {
                    if image_bytes.is_none() {
                        image_bytes = Some((img.format, img.bytes.clone()));
                    }
                }
                gpui_kit::ClipboardEntry::String(text) => {
                    // Linux/file managers often expose file copies only
                    // as text/uri-list: accept lines that are real paths.
                    if paths.is_empty() {
                        for line in text.text.lines() {
                            let t = line.trim();
                            let Some(path) = crate::sys::fs_ops::clipboard_entry_to_path(t) else { continue };
                            let cand = PathBuf::from(path);
                            if cand.exists() {
                                paths.push(cand);
                            }
                        }
                    }
                }
            }
        }
        if !paths.is_empty() {
            return paths;
        }
        // Copied image blob (e.g. from a browser): save like Tauri's
        // save_clipboard_image, then import the temp file.
        if let Some((format, bytes)) = image_bytes {
            let ext = match format {
                gpui_kit::ImageFormat::Png => "png",
                gpui_kit::ImageFormat::Jpeg => "jpg",
                gpui_kit::ImageFormat::Webp => "webp",
                gpui_kit::ImageFormat::Gif => "gif",
                _ => "png",
            };
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            if let Some(dir) = crate::core::paths::app_cache_dir() {
                let dir = dir.join("clipboard-import");
                if std::fs::create_dir_all(&dir).is_ok() {
                    let path = dir.join(format!("pasted-{nanos}.{ext}"));
                    if std::fs::write(&path, &bytes).is_ok() {
                        return vec![path];
                    }
                }
            }
        }
        Vec::new()
    }

    /// Updates the input frame rate of folded image sequences (0.1–240 fps) and their durations.
    pub fn set_sequence_input_fps(&mut self, fps: f64, cx: &mut Context<Self>) {
        let fps = fps.clamp(
            crate::core::sequence::MIN_INPUT_FPS,
            crate::core::sequence::MAX_INPUT_FPS,
        );
        for media in &mut self.media {
            if let Some(sequence) = media.sequence.as_mut() {
                sequence.fps = fps.to_string();
                media.fps = Some(fps);
                media.duration_secs = Some(sequence.frame_count as f64 / fps);
            }
        }
        // The preview player caches `-framerate` / concat frame durations at
        // construction; rebuild it so playback and scrubbing follow the new fps.
        if let Some(media) = self.active_single_media().cloned() {
            if media.sequence.is_some() && self.video_player.is_some() {
                if let Some(prev) = self.video_player.take() {
                    prev.stop();
                }
                let dur = media.duration_secs.unwrap_or(10.0).max(0.1);
                let engine = VideoPlayerEngine::new(
                    media.path.clone(),
                    media.width.unwrap_or(1280),
                    media.height.unwrap_or(720),
                    dur,
                    fps,
                    false,
                    self.preview_cap_long_side(),
                )
                .with_preview_format(&media);
                self.source_player = Some(engine.clone());
                self.video_player = Some(engine);
                self.reset_timeline_to_preview_source(cx);
                self.seek_video(0.0, cx);
            }
        }
        cx.notify();
    }

    fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.import_paths_then(paths, cx, None);
    }

    fn import_paths_then(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
        on_done: Option<Box<dyn FnOnce(&mut Self, &mut Context<Self>)>>,
    ) {
        if paths.is_empty() {
            return;
        }
        // Tauri canAddMedia parity (drop/paste/pick all funnel here):
        // nothing may be added while compressing or after completion.
        if self.is_compressing {
            return;
        }
        if self.compression_output.is_some() || self.batch.is_process_completed {
            crate::ui::toast::info(
                cx,
                t_or(
                    "media.addAfterCompression",
                    "Media cannot be added after compression. Start a new compression to add more media.",
                ),
            );
            return;
        }
        let was_empty = self.media.is_empty();
        self.is_loading_media = true;
        self.is_appending_media = !was_empty;
        self.total_loading_media_count = 0;
        self.is_dragging_files = false;
        cx.notify();

        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let collected = bg
                .spawn(async move { collect_media_paths(&paths) })
                .await;
            // Numbered images may form image sequences: fold each sequence into one video entry
            let image_paths: Vec<PathBuf> = collected
                .iter()
                .map(|(path, _)| path.clone())
                .filter(|path| {
                    path.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| {
                            crate::core::contract::spec::IMAGE_INPUT_EXTENSIONS
                                .contains(&ext.to_ascii_lowercase().as_str())
                        })
                })
                .collect();
            let sequence_groups: Vec<crate::core::sequence::SequenceGroup> =
                if image_paths.len() >= 2 {
                    crate::core::sequence::detect_sequences(image_paths)
                        .into_iter()
                        .filter(|group| group.frames.len() >= 2)
                        .collect()
                } else {
                    Vec::new()
                };
            let sequence_by_first_frame: std::collections::HashMap<
                PathBuf,
                crate::core::sequence::SequenceGroup,
            > = sequence_groups
                .iter()
                .map(|group| (group.frames[0].path.clone(), group.clone()))
                .collect();
            let sequence_frame_paths: std::collections::HashSet<PathBuf> = sequence_groups
                .iter()
                .flat_map(|group| group.frames.iter().map(|frame| frame.path.clone()))
                .collect();
            let collected: Vec<(PathBuf, Option<String>)> = collected
                .into_iter()
                .filter(|(path, _)| {
                    !sequence_frame_paths.contains(path)
                        || sequence_by_first_frame.contains_key(path)
                })
                .collect();
            let collected_len = collected.len();
            let _ = this.update(cx, |app, cx| {
                app.total_loading_media_count = app.media.len() + collected_len;
                cx.notify();
            });

            let mut loaded_count: usize = 0;
            let mut animated_webp = false;
            let mut encrypted_office = false;
            let mut last_ui_notify = std::time::Instant::now();

            for (path, rel) in collected {
                let sequence_group = sequence_by_first_frame.get(&path).cloned();
                let probe_res = bg
                    .spawn(async move {
                        if let Some(group) = sequence_group {
                            return Some(crate::core::probe::probe_sequence(
                                &group,
                                crate::core::probe::DEFAULT_SEQUENCE_FPS,
                            ));
                        }
                        let is_animated_webp = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("webp"))
                            .unwrap_or(false)
                            && crate::core::image_info::ImageInfo::is_animated_webp(
                                &path.to_string_lossy(),
                            );
                        if is_animated_webp {
                            return None;
                        }
                        Some(probe_media(path, rel))
                    })
                    .await;

                let Some(result) = probe_res else {
                    animated_webp = true;
                    let _ = this.update(cx, |app, _cx| {
                        app.total_loading_media_count =
                            app.total_loading_media_count.saturating_sub(1);
                    });
                    continue;
                };
                if let Err(err) = &result {
                    encrypted_office |= err == crate::core::ooxml::ENCRYPTED_OFFICE_ERROR;
                    log::warn!("Media import failed: {err}");
                }
                if let Ok(item) = result {
                    loaded_count += 1;
                    let should_notify = loaded_count <= 12
                        || last_ui_notify.elapsed() >= std::time::Duration::from_millis(80);
                    if should_notify {
                        last_ui_notify = std::time::Instant::now();
                    }
                    let _ = this.update(cx, |app, cx| {
                        if !app.media.iter().any(|m| m.path == item.path) {
                            app.media.push(item);
                            if app.media.len() > 1 {
                                if let Some(ref prev) = app.video_player {
                                    prev.stop();
                                }
                                app.video_player = None;
                                app.source_player = None;
                                app.batch.sync_items(&app.media);
                                // A single file can become a batch through Add more or a drop.
                                // Its edits belong to that item, never to the new common config.
                                if !was_empty && app.media.len() == 2 {
                                    let original = &app.media[0];
                                    if let Some(first) = app.batch.items.get_mut(&original.id) {
                                        match original.kind {
                                            MediaKind::Audio | MediaKind::Video => {
                                                let cfg = &mut app.video_config;
                                                if !cfg.custom_metadata.is_empty() || cfg.enable_custom_thumbnail
                                                    || cfg.enable_watermark || cfg.enable_subtitles
                                                {
                                                    first.video_config = cfg.clone();
                                                    first.is_config_dirty = true;
                                                }
                                                cfg.clear_file_edits();
                                            }
                                            MediaKind::Image if app.image_config.enable_watermark => {
                                                first.image_config = app.image_config.clone();
                                                first.is_config_dirty = true;
                                                app.image_config.enable_watermark = false;
                                                app.image_config.watermark = None;
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        } else {
                            app.total_loading_media_count =
                                app.total_loading_media_count.saturating_sub(1);
                        }
                        if should_notify {
                            cx.notify();
                        }
                    });
                } else {
                    let _ = this.update(cx, |app, _cx| {
                        app.total_loading_media_count =
                            app.total_loading_media_count.saturating_sub(1);
                    });
                }
            }

            let _ = this.update(cx, |app, cx| {
                app.is_loading_media = false;
                app.is_appending_media = false;
                app.total_loading_media_count = 0;
                if animated_webp {
                    crate::ui::toast::error(
                        cx,
                        t_or(
                            "media.animatedWebp",
                            "Animated WebP images are not supported.",
                        ),
                    );
                }
                if encrypted_office {
                    crate::ui::toast::error(cx, t_or(
                        "media.encryptedOffice",
                        crate::core::ooxml::ENCRYPTED_OFFICE_ERROR,
                    ));
                }
                if loaded_count == 0 && !animated_webp && !encrypted_office {
                    crate::ui::toast::error(cx, t_or("media.invalidFiles", "No supported media files found"));
                } else if app.media.len() > 1 {
                    if let Some(ref prev) = app.video_player {
                        prev.stop();
                    }
                    app.video_player = None;
                    app.source_player = None;
                    app.batch.sync_items(&app.media);
                    if was_empty {
                        app.apply_default_batch_presets(cx);
                    }
                } else if let Some(first) = app.media.first().cloned() {
                    let dur = first.duration_secs.unwrap_or(10.0).max(0.1);
                    let trim_on = app.video_config.enable_trim;
                    if let Some(ref prev) = app.video_player {
                        prev.stop();
                    }
                    app.output_dims = None;
                    app.output_duration_secs = None;
                    app.output_fps = None;
                    app.cleanup_comp_frames(cx);
                    if first.kind == MediaKind::Video {
                        let engine = VideoPlayerEngine::new(
                            first.path.clone(),
                            first.width.unwrap_or(1280),
                            first.height.unwrap_or(720),
                            dur,
                            first.fps.unwrap_or(30.0),
                            first.audio_codec.is_some(),
                            app.preview_cap_long_side(),
                        ).with_preview_format(&first);
                        app.source_player = Some(engine.clone());
                        app.video_player = Some(engine);
                        // Poll for the initial frame-0 decode (started
                        // inside the engine) so the player swaps the
                        // 480px poster for the sharp preview frame
                        // without needing playback or interaction.
                        app.seek_video(0.0, cx);
                    } else if first.kind == MediaKind::Audio {
                        let engine = VideoPlayerEngine::audio_only(
                            first.path.clone(),
                            dur,
                        );
                        app.source_player = Some(engine.clone());
                        app.video_player = Some(engine);
                    } else {
                        app.source_player = None;
                        app.video_player = None;
                    }
                    let wf_stride = crate::ui::timeline::model::waveform_chunk_secs(
                        dur,
                        first.size_bytes,
                    );
                    app.timeline_state.update(cx, |tl, cx| {
                        *tl = TimelineModel::new(dur);
                        tl.show_trim_track = trim_on;
                        tl.has_audio = first.audio_codec.is_some();
                        tl.waveform_chunk_secs = wf_stride;
                        cx.notify();
                    });
                    app.reset_info_state();
                    app.reset_waveform_state();
                    if first.kind == MediaKind::Image {
                        app.reset_image_for_media(&first, cx);
                    } else if first.kind == MediaKind::Document {
                        app.reset_document_for_media(&first, cx);
                        if on_done.is_none() {
                            let default_id = app
                                .settings_state
                                .read(cx)
                                .presets_store
                                .default_preset_ids
                                .get("document")
                                .to_string();
                            if default_id != "standard" {
                                app.apply_document_preset(&default_id, cx);
                            } else {
                                app.document_preset_snapshot =
                                    Some(app.document_config.snapshot());
                            }
                        }
                    } else if on_done.is_none() {
                        let media_type = if first.kind == MediaKind::Audio {
                            "audio"
                        } else {
                            "video"
                        };
                        let default_id = app
                            .settings_state
                            .read(cx)
                            .presets_store
                            .default_preset_ids
                            .get(media_type)
                            .to_string();
                        if default_id != "standard" {
                            app.apply_video_preset(&default_id, cx);
                        } else {
                            app.preset_snapshot = Some(app.cfg_snapshot());
                        }
                    } else {
                        app.preset_snapshot = Some(app.cfg_snapshot());
                    }
                    if let Some(done) = on_done {
                        done(app, cx);
                    }
                    // Kick off lazy waveform loading for the visible
                    // range; further chunks fetch as the view pages
                    // or playback advances (observe-hook sync).
                    app.sync_waveform_chunks(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// History "Open with same settings" (Tauri reopenHistoryEntryWithSettings
    /// parity): reloads the original file with its saved contract applied.
    pub fn reopen_history_entry(
        &mut self,
        entry: &crate::core::history::HistoryEntry,
        cx: &mut Context<Self>,
    ) {
        let Some(contract) = entry.contract.clone() else {
            return;
        };
        if self.is_loading_media || self.image_preview_loading || self.is_saving_output || self.batch.is_saving_all {
            return;
        }
        if self.is_compressing {
            crate::ui::toast::warning(
                cx,
                t_or(
                    "settings.history.cannotReopenWhileCompressing",
                    "Wait for the current compression to finish before reopening from history.",
                ),
            );
            return;
        }
        if self.has_unsaved_outputs() {
            crate::ui::toast::warning(
                cx,
                t_or(
                    "settings.history.cannotReopenUnsaved",
                    "Save or discard your current compressed media before reopening from history.",
                ),
            );
            return;
        }
        let path = PathBuf::from(&entry.original_path);
        if !path.exists() {
            crate::ui::toast::error(
                cx,
                t_or(
                    "settings.history.missing",
                    "The original file was moved or deleted.",
                ),
            );
            return;
        }
        self.settings_state.update(cx, |s, cx| {
            s.is_open = false;
            cx.notify();
        });
        self.clear_selection(cx);
        let preset_hint = entry.preset_name.clone();
        self.import_paths_then(
            vec![path],
            cx,
            Some(Box::new(move |app, cx| {
                app.apply_history_contract(&contract, preset_hint.as_deref(), cx);
            })),
        );
    }

    fn apply_history_contract(
        &mut self,
        contract: &serde_json::Value,
        preset_name_hint: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = self.media.first().cloned() else {
            return;
        };
        let media_type = contract
            .get("mediaType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let matches = matches!(
            (first.kind, media_type),
            (MediaKind::Image, "image")
                | (MediaKind::Audio, "audio")
                | (MediaKind::Video, "video")
                | (MediaKind::Document, "document")
        );
        if !matches {
            return;
        }
        let target_name = contract
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| preset_name_hint.map(|s| s.trim().to_string()))
            .unwrap_or_default();
        let matched_id = {
            let store = &self.settings_state.read(cx).presets_store;
            store
                .presets
                .iter()
                .find(|p| p.media_type == media_type && p.name == target_name)
                .map(|p| p.id.clone())
        };
        let converted = crate::core::contract::translate::contract_to_preset(
            matched_id.unwrap_or_else(|| "standard".to_string()),
            contract,
        );
        let dims = match (first.width, first.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        if matches!(first.kind, MediaKind::Image) {
            self.image_preset_snapshot = Some(self.image_cfg_snapshot());
            self.image_config
                .apply_preset_settings(&converted.settings, dims, &first.extension);
            self.image_config.watermark = crate::core::contract::one_shot::file_edits(contract)
                .watermark.map(Into::into);
            self.image_config.enable_watermark = self.image_config.watermark.is_some();
            self.image_preset_applied_id = converted.id.clone();
            self.image_config.preset_name = converted.name.clone();
        } else if matches!(first.kind, MediaKind::Document) {
            self.document_preset_snapshot = Some(self.document_config.snapshot());
            self.document_config.apply_preset_settings(&converted.settings);
            self.document_config.restore_history_edits(
                &contract["settings"],
                if crate::core::ooxml::is_ooxml_extension(&first.extension) {
                    // Do not clamp history to a worksheet count or stale Word metadata.
                    0
                } else {
                    first.document_info.as_ref().map_or(0, |info| info.page_count)
                },
            );
            self.document_target_in_mb = self.document_config.target_size_kb >= 1000.0;
            self.document_config = self.document_config.for_source(&first.extension);
            self.document_preset_applied_id = converted.id.clone();
            self.document_config.preset_name = converted.name.clone();
            self.sync_document_viewer(cx);
        } else {
            // Internal apply (no snapshot): the import-time snapshot
            // stays, so the reopened config reads as diverged/dirty.
            self.apply_preset_settings(&converted.settings, &converted.name);
            self.video_config.restore_file_edits(contract);
            self.preset_applied_id = converted.id.clone();
            self.video_config.preset_name = converted.name.clone();
        }
        if let Some(target) = watermark_ui::WatermarkTarget::from_media_kind(first.kind) {
            self.load_watermark_preview(target, cx);
        }
        crate::ui::toast::success(
            cx,
            t_or(
                "settings.history.reopened",
                "Opened with saved compression settings.",
            ),
        );
        cx.notify();
    }

    fn render_home(
        &self,
        tokens: &ThemeTokens,
        viewport_w: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact_home = viewport_w < 900.0;
        let primary = tokens.primary();
        div()
            .w_full()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("home-dropzone-trigger")
                    .relative()
                    .px(px(if compact_home { 32.0 } else { 80.0 }))
                    .py(px(if compact_home { 36.0 } else { 64.0 }))
                    .rounded(px(24.0))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.pick_media(cx);
                    }))
                    .child(DashedBorder::new(24.0))
                    .child(
                        CompressoIcon::new(CompressoIconName::AddMedia)
                            .size(if compact_home { 44.0 } else { 60.0 })
                            .color(primary),
                    )
                    .child(
                        div()
                            .mt(px(16.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .text_color(tokens.foreground())
                            .child(div().text_size(px(14.0)).child(t_or("home.dragAndDrop", "Drag & Drop")))
                            .child(div().text_size(px(12.0)).child(t_or("home.or", "Or")))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .child(t_or("home.clickToSelect", "Click to select media")),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_probed_media(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let border = tokens.border();
        let count = self.media.len();

        let header = div()
            .w_full()
            .px(px(24.0))
            .pt(px(36.0))
            .pb(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Button::new("probed-back-btn")
                            .variant(ButtonVariant::Flat)
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Back)
                                    .size(16.0)
                                    .color(fg),
                            )
                            .label(t_or("common.back", "Back"))
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.media.clear();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(if count == 1 {
                                "1 file ready".to_string()
                            } else {
                                format!("{count} files ready")
                            }),
                    ),
            )
            .child(
                Button::new("probed-add-more")
                    .variant(ButtonVariant::Flat)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::Plus)
                            .size(15.0)
                            .color(fg),
                    )
                    .label(t_or("batch.addMoreMedia", "Add more media"))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.pick_media(cx);
                    })),
            );

        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .px(px(24.0))
            .py(px(16.0));

        for (idx, item) in self.media.iter().enumerate() {
            let thumb: AnyElement = if let Some(ref thumb_path) = item.thumbnail_path {
                Image::file(thumb_path.clone())
                    .w(96.0)
                    .h(64.0)
                    .object_fit(ImageFit::Cover)
                    .radius(ImageRadius::Md)
                    .into_any_element()
            } else {
                let icon = match item.kind {
                    MediaKind::Video => CompressoIconName::Video,
                    MediaKind::Image => CompressoIconName::Image,
                    MediaKind::Audio => CompressoIconName::Music,
                    MediaKind::Document => CompressoIconName::Document,
                };
                div()
                    .w(px(96.0))
                    .h(px(64.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(CompressoIcon::new(icon).size(26.0).color(primary))
                    .into_any_element()
            };

            let mut specs: Vec<String> = vec![
                item.kind.label().to_string(),
                item.extension.to_ascii_uppercase(),
                format_bytes(item.size_bytes),
            ];
            if let Some(info) = item.document_info.as_ref() {
                specs.push(format!(
                    "{} {}",
                    info.page_count,
                    t_or("documentInfo.pages", "Pages")
                ));
            }
            if let (Some(w), Some(h)) = (item.width, item.height) {
                specs.push(format!("{w}×{h}"));
            }
            if let Some(dur) = item.duration_secs {
                specs.push(format_duration(dur));
            }
            if let Some(fps) = item.fps {
                specs.push(format!("{fps:.2} fps"));
            }
            if let Some(ref vc) = item.video_codec {
                specs.push(vc.to_ascii_uppercase());
            } else if let Some(ref ac) = item.audio_codec {
                specs.push(ac.to_ascii_uppercase());
            }

            let remove_id = item.id.clone();
            let card = Card::new().child(
                CardBody::new().child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(14.0))
                        .child(thumb)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(item.file_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(muted)
                                        .child(specs.join(" · ")),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(muted)
                                        .child(item.path.to_string_lossy().to_string()),
                                ),
                        )
                        .child(
                            Button::new(gpui_kit::ElementId::Name(
                                format!("probed-rm-{idx}").into(),
                            ))
                            .variant(ButtonVariant::Light)
                            .color(ButtonColor::Danger)
                            .icon_only()
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Cross)
                                    .size(15.0)
                                    .color(muted),
                            )
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                this.media.retain(|m| m.id != remove_id);
                                cx.notify();
                            })),
                        ),
                ),
            );
            list = list.child(card);
        }

        div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(header)
            .child(Divider::horizontal())
            .child(
                div()
                    .id("probed-media-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(list),
            )
            .into_any_element()
    }
}

const EDITOR_TOP_INSET: f32 = if cfg!(target_os = "linux") { 20. } else { 34. };

#[cfg(target_os = "linux")]
impl CompressoApp {
    fn linux_title_bar(
        &self,
        bar: gpui_kit::component::TitleBar,
        tokens: &ThemeTokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::{Icon, IconName};
        const HEIGHT: f32 = EDITOR_TOP_INSET;
        let supported = window.window_controls();
        let maximize = if window.is_maximized() {
            IconName::WindowRestore
        } else {
            IconName::WindowMaximize
        };
        let button = |id: &'static str, icon, hover| {
            div()
                .id(id)
                .size(px(HEIGHT))
                .rounded(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(tokens.foreground())
                .hover(move |s| s.bg(hover))
                .child(Icon::new(icon).size(px(12.)))
        };
        let hover = tokens.foreground().opacity(0.1);
        // Keep the buttons outside the draggable region so their presses
        // cannot initiate a move or double-click the caption.
        div()
            .flex()
            .flex_row()
            .h(px(HEIGHT))
            .items_center()
            .pr(px(3.))
            .w_full()
            .child(div().flex_1().child(bar.window_controls(false).h(px(HEIGHT))))
            .when(supported.minimize, |d| {
                d.child(button("window-minimize", IconName::WindowMinimize, hover)
                    .on_click(|_, window, _| window.minimize_window()))
            })
            .when(supported.maximize, |d| {
                d.child(button("window-zoom", maximize, hover)
                    .on_click(|_, window, _| window.zoom_window()))
            })
            .child(button("window-close", IconName::WindowClose, tokens.danger())
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.should_close_main_window(window, cx) {
                        window.remove_window();
                    }
                })))
    }
}

impl Focusable for CompressoApp {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CompressoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.is_window_active() {
            if crate::sys::fs_ops::take_trash_warning() {
                crate::ui::toast::warning(cx, crate::i18n::t("settings.output.saving.replaceOriginal.failed"));
            }
            if self.settings_state.read(cx).confirm_trash && !window.has_active_prompt() {
                self.settings_state.update(cx, |state, _| state.confirm_trash = false);
                let reply = window.prompt(
                    gpui_kit::PromptLevel::Warning,
                    crate::i18n::t("settings.output.saving.replaceOriginal.confirm"),
                    Some(crate::i18n::trash_description()),
                    &[crate::i18n::t("nativeUi.no"), crate::i18n::t("common.yes")],
                    cx,
                );
                cx.spawn(async move |this, cx| {
                    let enable = matches!(reply.await, Ok(1));
                    let _ = this.update(cx, |app, cx| {
                        app.settings_state.update(cx, |state, cx| {
                            state.replace_original = enable;
                            state.persist_settings();
                            cx.notify();
                        });
                    });
                }).detach();
            }
        }
        self.picture_view.set(None);
        self.transport_view.set(None);
        // Seed the display-tied preview decode cap from the viewport
        // estimate (same chrome subtraction as the video screen's
        // pre-measurer fallback) so engines created by an import before
        // the first video-screen render still get a tied cap. The video
        // screen refines this with the measured pane box every render.
        {
            let vw = f32::from(window.viewport_size().width);
            let est_physical_long =
                (vw - 466.0).max(200.0) * window.scale_factor().max(0.5);
            self.preview_cap_cell
                .set(Self::cap_from_physical(est_physical_long));
        }
        if (self.media.len() > 1 && self.batch.selected_media_index.is_none())
            || self.active_single_media().is_none_or(|m| m.kind != MediaKind::Document)
        {
            self.queue_document_viewer_release();
        }
        self.release_pending_document_viewers(window, cx);
        // Drain forwarded launches from later instances.
        let forwarded: Vec<(Vec<String>, bool)> = match &self.single_rx {
            Some(rx) => {
                let mut v = Vec::new();
                while let Ok(item) = rx.try_recv() {
                    v.push(item);
                }
                v
            }
            None => Vec::new(),
        };
        for (paths, focus) in forwarded {
            if !paths.is_empty() {
                let pbs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
                self.import_paths(pbs, cx);
            }
            if focus {
                window.activate_window();
            }
        }
        // Native window minimum size is enforced directly by AppKit via
        // `WindowOptions.window_min_size` (`NSWindow.setContentMinSize:`),
        // hard-blocking resizes below 900x540 without any post-hoc resize
        // bounce or tiling-WM jitter.
        let (tinted_window, tint_opacity, theme_pref, has_new_version) = {
            let s = self.settings_state.read(cx);
            (s.tinted_window, s.tint_opacity, s.theme_pref, s.has_new_version)
        };
        if theme_pref == ThemePreference::System {
            let sys_dark = matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            );
            if sys_dark != self.dark {
                self.dark = sys_dark;
                crate::theme::apply_mode(
                    cx,
                    if sys_dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    },
                );
            }
        }
        let tokens = ThemeTokens::from_cx(cx);
        let canvas_bg = if tinted_window {
            tokens
                .canvas()
                .opacity((tint_opacity.clamp(30.0, 100.0) / 100.0) as f32)
        } else {
            tokens.canvas()
        };
        let settings_entity = self.settings_state.clone();
        let view_theme = cx.entity();
        let view_accent = cx.entity();

        // Match Tauri's Root screen switch: show a centered spinner only until
        // a fresh multi-file drop has at least 2 files (avoiding a 1-frame flash
        // of single-media view); when appending to an existing selection, keep
        // the current UI visible while the bottom progress bar streams files in.
        let show_center_loading = self.is_loading_media
            && (self.media.is_empty()
                || (!self.is_appending_media
                    && self.total_loading_media_count > 1
                    && self.media.len() == 1));
        if self.output_replaced_original() {
            self.image_compare = false;
        }
        self.sync_header_output(cx);
        let main_content: AnyElement = if show_center_loading {
            div()
                .w_full()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(HeroSpinner::new("app-loading-media").size_px(36.0))
                .into_any_element()
        } else if self.media.is_empty() {
            self.render_home(&tokens, f32::from(window.viewport_size().width), cx)
        } else if self.media.len() == 1
            && matches!(self.media[0].kind, MediaKind::Video | MediaKind::Audio)
        {
            let media = self.media[0].clone();
            let vp = window.viewport_size();
            self.render_video_screen(
                &media,
                &tokens,
                (f32::from(vp.width), f32::from(vp.height)),
                window,
                cx,
            )
        } else if self.media.len() == 1 && self.media[0].kind == MediaKind::Image {
            let media = self.media[0].clone();
            let vp = window.viewport_size();
            self.render_image_screen(
                &media,
                &tokens,
                (f32::from(vp.width), f32::from(vp.height)),
                window,
                cx,
            )
        } else if self.media.len() == 1 && self.media[0].kind == MediaKind::Document {
            let media = self.media[0].clone();
            let vp = window.viewport_size();
            self.render_document_screen(
                &media,
                &tokens,
                (f32::from(vp.width), f32::from(vp.height)),
                window,
                cx,
            )
        } else if self.media.len() > 1 {
            let vp = window.viewport_size();
            let vp_tuple = (f32::from(vp.width), f32::from(vp.height));
            if let Some(idx) = self.batch.selected_media_index {
                if let Some(media) = self.media.get(idx).cloned() {
                    let view_gen = self.batch.view_transition_gen;
                    let inner = if media.kind == MediaKind::Image {
                        self.render_image_screen(&media, &tokens, vp_tuple, window, cx)
                    } else if media.kind == MediaKind::Document {
                        self.render_document_screen(&media, &tokens, vp_tuple, window, cx)
                    } else {
                        self.render_video_screen(&media, &tokens, vp_tuple, window, cx)
                    };
                    div()
                        .w_full()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .child(inner)
                        .with_animation(
                            SharedString::from(format!("batch-customize-in-{view_gen}")),
                            crate::ui::motion::anim(crate::ui::motion::SMOOTH_MS),
                            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 12.0)),
                        )
                        .into_any_element()
                } else {
                    self.batch.selected_media_index = None;
                    self.render_batch_screen(&tokens, vp_tuple, window, cx)
                }
            } else {
                self.render_batch_screen(&tokens, vp_tuple, window, cx)
            }
        } else {
            self.render_probed_media(&tokens, cx)
        };

        let mut root = div()
            .id("compresso-main-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let held = ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control;
                if this.command_held != held {
                    this.command_held = held;
                    cx.notify();
                }
                this.handle_command_shortcut(ev, window, cx);
                this.handle_paste_media(ev, window, cx);
                this.handle_transport_key(ev, window, cx);
            }))
            .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, _w, cx| {
                let held = ev.modifiers.platform || ev.modifiers.control;
                if this.command_held != held {
                    this.command_held = held;
                    cx.notify();
                }
            }))
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, _w, cx| {
                let held = ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control;
                if this.command_held != held {
                    this.command_held = held;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _w, cx| {
                this.settings_state.update(cx, |s, cx| {
                    s.is_open = !s.is_open;
                    cx.notify();
                });
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenAbout, _w, cx| {
                this.settings_state.update(cx, |s, cx| {
                    s.page = crate::ui::settings_dialog::SettingsPageId::About;
                    s.is_open = true;
                    cx.notify();
                });
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CheckForUpdates, _w, cx| {
                this.settings_state.update(cx, |s, cx| {
                    s.page = crate::ui::settings_dialog::SettingsPageId::About;
                    s.is_open = true;
                    cx.notify();
                });
                crate::ui::settings_dialog::trigger_update_check(
                    this.settings_state.clone(), false, cx,
                );
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &AddMedia, _w, cx| {
                this.pick_media(cx);
            }))
            .on_action(cx.listener(|this, _: &SaveOutput, _w, cx| {
                this.save_current_output(cx);
            }))
            .on_action(cx.listener(|_this, _: &ToggleFullscreen, window, _cx| {
                window.toggle_fullscreen();
            }))
            .on_action(cx.listener(|_, _: &HideApp, _, cx| cx.hide()))
            .on_action(cx.listener(|_, _: &HideOthers, _, cx| cx.hide_other_apps()))
            .on_action(cx.listener(|_, _: &MinimizeWindow, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &ZoomWindow, window, _| window.zoom_window()))
            .on_action(cx.listener(|this, _: &CloseMainWindow, window, cx| {
                if this.should_close_main_window(window, cx) {
                    window.remove_window();
                }
            }))
            // Edit-menu items carry OsAction selectors (handled by the
            // platform/first responder on macOS); these are harmless
            // payloads if the action itself is ever dispatched.
            .on_action(cx.listener(|_this, _: &EditUndo, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &EditRedo, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &EditCut, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &EditCopy, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &EditPaste, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &EditSelectAll, _w, _cx| {}))
            .on_action(cx.listener(|_this, _: &HelpBugReport, _w, cx| {
                if let Err(err) = crate::core::paths::open_url(
                    "https://github.com/codeforreal1/compressO/issues/new",
                ) {
                    crate::ui::toast::error(cx, err);
                }
            }))
            .on_action(cx.listener(|_this, _: &HelpFeatureRequest, _w, cx| {
                if let Err(err) = crate::core::paths::open_url(
                    "https://github.com/codeforreal1/compressO/discussions/new?category=ideas",
                ) {
                    crate::ui::toast::error(cx, err);
                }
            }))
            .on_action(cx.listener(|_this, _: &HelpChangelog, _w, cx| {
                if let Err(err) = crate::core::paths::open_url(
                    "https://compresso.codeforreal.com/changelog",
                ) {
                    crate::ui::toast::error(cx, err);
                }
            }))
            .on_action(cx.listener(|_this, _: &HelpGithub, _w, cx| {
                if let Err(err) =
                    crate::core::paths::open_url("https://github.com/codeforreal1/compressO")
                {
                    crate::ui::toast::error(cx, err);
                }
            }))
            .on_action(cx.listener(|_this, _: &HelpWebsite, _w, cx| {
                if let Err(err) =
                    crate::core::paths::open_url("https://compresso.codeforreal.com")
                {
                    crate::ui::toast::error(cx, err);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseSettings, _w, cx| {
                this.handle_escape(cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, window, cx| {
                let b = this.bounds_for_restore(window);
                crate::bridge::store_last_bounds(b.clone());
                let _ = crate::bridge::save_window_state(&b);
                if !this.allow_force_close {
                    if let Some(reason) = this.quit_reason() {
                        this.confirm_quit_native(reason, true, cx);
                        return;
                    }
                }
                let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
                cx.quit();
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _w, cx| {
                this.import_paths(paths.paths().to_vec(), cx);
            }))
            .on_drag_move(
                cx.listener(|this, _ev: &DragMoveEvent<ExternalPaths>, _w, cx| {
                    if !this.is_dragging_files
                        && !this.is_compressing
                        && this.compression_output.is_none()
                    {
                        this.is_dragging_files = true;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_exit(cx.listener(|this, _ev: &MouseExitEvent, _w, cx| {
                if this.is_dragging_files {
                    this.is_dragging_files = false;
                    cx.notify();
                }
            }))
            .relative()
            .w_full()
            .h_full()
            .bg(canvas_bg)
            .text_color(tokens.foreground())
            .font_family("Poppins")
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .image_cache(self.media_image_cache.clone())
                    .child(main_content),
            );

        #[cfg(target_os = "linux")]
        {
            root = root.capture_any_mouse_down(|_, _, _| tray_window::linux::main_window_pressed());
        }

        // Reuse the space above the editor. On Linux the compositor can
        // negotiate decorations after the window is created.
        #[cfg(any(windows, target_os = "linux"))]
        if !window.is_fullscreen()
            && (cfg!(windows)
                || matches!(window.window_decorations(), gpui_kit::Decorations::Client { .. }))
        {
            let title_bar = gpui_kit::component::TitleBar::new()
                .bg(gpui_kit::transparent_black())
                .border_b_0();
            #[cfg(target_os = "linux")]
            let title_bar = self.linux_title_bar(title_bar, &tokens, window, cx);
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .child(title_bar),
            );
        }

        // Paint the interactive island above the caption drag region.
        root = root
            .child(self.drop_zone_island.clone())
            // Settings gear: home page only (no media loaded). Once a
            // video/media is open it must not overlay that screen.
            .when(self.media.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(16.0))
                        .bottom(px(16.0))
                        .flex()
                        .flex_row_reverse()
                        .items_center()
                        .gap(px(6.0))
                        .when(matches!(self.settings_state.read(cx).update_phase, crate::ui::settings_dialog::UpdatePhase::Ready(_)), |row| {
                            let state = self.settings_state.clone();
                            row.child(Button::new("restart-update")
                                .size(ButtonSize::Xs)
                                .variant(ButtonVariant::Solid)
                                .color(ButtonColor::Primary)
                                .label(t_or("settings.general.preview.restart", "Restart"))
                                .on_click(move |_, _, cx| crate::ui::settings_dialog::request_restart(&state, cx)))
                        })
                        .child(SettingsTriggerButton::new(has_new_version).on_open(
                            move |_w, cx| {
                                settings_entity.update(cx, |s, cx| {
                                    s.is_open = true;
                                    cx.notify();
                                });
                            },
                        )),
                )
            })
            .child(
                SettingsDialog::new(self.settings_state.clone())
                    .on_reopen_history({
                        let app_ent = cx.entity().clone();
                        move |entry, cx| {
                            let entry = entry.clone();
                            app_ent.update(cx, |app, cx| {
                                app.reopen_history_entry(&entry, cx);
                            });
                        }
                    })
                    .on_theme_change(move |next_dark, _w, cx| {
                        view_theme.update(cx, |this, cx| {
                            this.dark = next_dark;
                            cx.notify();
                        });
                    })
                    .on_accent_change(move |next_accent, _w, cx| {
                        view_accent.update(cx, |this, cx| {
                            this.accent = next_accent;
                            cx.notify();
                        });
                    }),
            )
            .child(Toaster::new());

        let show_metadata = self.metadata_open && !self.settings_state.read(cx).is_open;
        if crate::ui::Modal::should_mount("metadata-editor", show_metadata, window, cx) {
            if let Some(editor) = &self.metadata_editor {
                root = root.child(self.render_metadata_editor(editor, show_metadata, &tokens, window, cx));
            }
        } else if !self.metadata_open {
            self.metadata_editor = None;
        }

        let show_preset = self.preset_save_open && !self.settings_state.read(cx).is_open;
        if crate::ui::Modal::should_mount("save-preset", show_preset, window, cx) {
            if let Some(draft) = &self.save_preset {
                root = root.child(self.render_save_preset(draft, show_preset, &tokens, cx));
            }
        }

        let exit_open = self.exit_confirm_open;
        if crate::ui::Modal::should_mount("exit-confirm-modal", exit_open, window, cx) {
            let app_backdrop = cx.entity().clone();
            let app_back = cx.entity().clone();
            let app_discard = cx.entity().clone();
            let count = self.media.len().max(1);
            let count_text = count.to_string();
            let description = if count == 1 {
                t_or(
                    "exit.discardConfirm_one",
                    "Are you sure you want to discard this compressed media?",
                )
                .to_string()
            } else {
                crate::i18n::t_fmt(
                    "exit.discardConfirm_other",
                    "Are you sure you want to discard these {{count}} compressed files?",
                    &[("count", &count_text)],
                )
            };
            root = root.child(
                crate::ui::Modal::new("exit-confirm-modal", exit_open)
                    .raw_surface(true)
                    .max_width(320.0)
                    .on_close(move |_w, cx| {
                        app_backdrop.update(cx, |this, cx| {
                            this.exit_confirm_open = false;
                            cx.notify();
                        });
                    })
                    .child(
                        crate::ui::AlertDialogCard::new(
                            t_or("exit.notSaved", "Media is not saved!"),
                            description,
                        )
                        .alert_type(crate::ui::AlertType::Warning)
                        .action(
                            Button::new("exit-confirm-back")
                                .label(t_or("exit.goBack", "Go Back"))
                                .variant(ButtonVariant::Flat)
                                .size(ButtonSize::Sm)
                                .full_width()
                                .on_click(move |_ev, _w, cx| {
                                    app_back.update(cx, |this, cx| {
                                        this.exit_confirm_open = false;
                                        cx.notify();
                                    });
                                }),
                        )
                        .action(
                            Button::new("exit-confirm-discard")
                                .label(t_or("common.yes", "Yes"))
                                .color(ButtonColor::Danger)
                                .variant(ButtonVariant::Solid)
                                .size(ButtonSize::Sm)
                                .full_width()
                                .on_click(move |_ev, _w, cx| {
                                    app_discard.update(cx, |this, cx| {
                                        this.discard_and_exit_media(cx);
                                    });
                                }),
                        ),
                    ),
            );
        }

        let large_image_cache = window.use_keyed_state(
            gpui_kit::ElementId::Name("large-image-confirm-cache".into()),
            cx,
            |_w, _cx| None::<LargeImageConfirmState>,
        );
        if let Some(lic) = self.large_image_confirm {
            large_image_cache.update(cx, |c, _| *c = Some(lic));
        }
        let large_open = self.large_image_confirm.is_some();
        if crate::ui::Modal::should_mount("large-image-confirm-modal", large_open, window, cx) {
            if let Some(lic) = self.large_image_confirm.or(*large_image_cache.read(cx)) {
                let app_backdrop = cx.entity().clone();
                let app_cancel = cx.entity().clone();
                let app_toggle = cx.entity().clone();
                let app_continue = cx.entity().clone();
                let (mw, mh) = lic.max_dims;
                let mp = ((mw as f64 * mh as f64) / 1_000_000.0).round() as u64;
                let title = if lic.count > 1 {
                    t_or("largeImageWarning.titleBatch", "Very large images detected")
                } else {
                    t_or("largeImageWarning.titleSingle", "Very large image detected")
                };
                let dims_text = format!("{mw} × {mh}");
                let mp_text = format!("{mp} MP");
                let count_text = lic.count.to_string();
                let message = if lic.is_batch && lic.count > 1 {
                    crate::i18n::t_fmt(
                        "largeImageWarning.descriptionBatch",
                        "{{count}} images in this batch exceed 200 MP (largest: {{dims}}, {{mp}}). Compressing them may use a very large amount of memory and slow down or freeze your device.",
                        &[
                            ("count", &count_text),
                            ("dims", &dims_text),
                            ("mp", &mp_text),
                        ],
                    )
                } else {
                    crate::i18n::t_fmt(
                        "largeImageWarning.descriptionSingle",
                        "This image is {{dims}} ({{mp}}). Compressing images over 200 MP may use a very large amount of memory and slow down or freeze your device.",
                        &[("dims", &dims_text), ("mp", &mp_text)],
                    )
                };
                let fg = tokens.foreground();
                let row_bg = if tokens.dark {
                    rgba(255, 255, 255, 0.05)
                } else {
                    rgba(0, 0, 0, 0.04)
                };
                root = root.child(
                    crate::ui::Modal::new("large-image-confirm-modal", large_open)
                        .raw_surface(true)
                        .max_width(380.0)
                        .on_close(move |_w, cx| {
                            app_backdrop.update(cx, |this, cx| {
                                this.large_image_confirm = None;
                                cx.notify();
                            });
                        })
                        .child(
                            crate::ui::AlertDialogCard::new(title, message)
                                .alert_type(crate::ui::AlertType::Warning)
                                .max_width(380.0)
                                .extra(
                                    div()
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(10.0))
                                        .bg(row_bg)
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(fg)
                                                .child(t_or(
                                                    "largeImageWarning.allowAlways",
                                                    "Allow very large images (don't ask again)",
                                                )),
                                        )
                                        .child(
                                            crate::ui::Switch::new("large-image-allow-always-sw")
                                                .size(crate::ui::SwitchSize::Xs)
                                                .checked(lic.allow_always)
                                                .on_change(move |v, _w, cx| {
                                                    app_toggle.update(cx, |this, cx| {
                                                        if let Some(ref mut st) =
                                                            this.large_image_confirm
                                                        {
                                                            st.allow_always = v;
                                                        }
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                )
                                .action(
                                    Button::new("large-image-cancel")
                                        .label(t_or("common.cancel", "Cancel"))
                                        .variant(ButtonVariant::Flat)
                                        .size(ButtonSize::Sm)
                                        .full_width()
                                        .on_click(move |_ev, _w, cx| {
                                            app_cancel.update(cx, |this, cx| {
                                                this.large_image_confirm = None;
                                                cx.notify();
                                            });
                                        }),
                                )
                                .action(
                                    Button::new("large-image-continue")
                                        .label(t_or(
                                            "largeImageWarning.continue",
                                            "Continue anyway",
                                        ))
                                        .color(ButtonColor::Primary)
                                        .variant(ButtonVariant::Solid)
                                        .size(ButtonSize::Sm)
                                        .full_width()
                                        .on_click(move |_ev, _w, cx| {
                                            app_continue.update(cx, |this, cx| {
                                                let Some(st) =
                                                    this.large_image_confirm.take()
                                                else {
                                                    return;
                                                };
                                                if st.allow_always {
                                                    this.settings_state.update(cx, |s, cx| {
                                                        s.allow_large_images = true;
                                                        s.persist_settings();
                                                        cx.notify();
                                                    });
                                                }
                                                if st.is_batch {
                                                    this.start_batch_compression_confirmed(cx);
                                                } else {
                                                    this.start_image_compression_confirmed(cx);
                                                }
                                                cx.notify();
                                            });
                                        }),
                                ),
                        ),
                );
            }
        }

        // Native file drags can end without sending a mouse exit (e.g. Escape).
        self.is_dragging_files &= cx.has_active_drag();
        if self.is_dragging_files {
            let overlay_bg = if tokens.dark {
                rgb(24, 24, 27)
            } else {
                rgb(228, 228, 231)
            };
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(overlay_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .px(px(80.0))
                            .py(px(64.0))
                            .rounded(px(24.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.0))
                            .child(DashedBorder::new(24.0))
                            .child(
                                CompressoIcon::new(CompressoIconName::DragAndDrop)
                                    .size(50.0)
                                    .color(tokens.primary()),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(tokens.foreground())
                                    .child(t_or("home.dropAnywhere", "Drop anywhere...")),
                            ),
                    ),
            );
        }

        root
    }
}

/// Decode a `file://` URL (including `%XX` percent-encoding) or plain path
/// into a local `PathBuf` for macOS Finder "Open With" / Dock drops.
fn decode_open_url(raw: &str) -> Option<PathBuf> {
    let stripped = raw.strip_prefix("file://localhost").or_else(|| raw.strip_prefix("file://"));
    let decoded = if let Some(rest) = stripped {
        let bytes = rest.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8(out).ok()?
    } else {
        raw.to_string()
    };
    let path = PathBuf::from(decoded);
    if path.exists() { Some(path) } else { None }
}

fn build_main_window_options(cx: &gpui_kit::App) -> WindowOptions {
    let ui_prefs = crate::core::settings::load_ui_preferences();
    let mut window_options = WindowOptions {
        window_bounds: Some(restored_window_bounds(cx)),
        // Keep the Windows backdrop hidden while the first scene is built.
        show: !cfg!(windows),
        focus: !cfg!(windows),
        window_min_size: Some(size(px(MIN_WINDOW_W), px(MIN_WINDOW_H))),
        window_background: if ui_prefs.window_tint_enabled() {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        },
        titlebar: Some(TitlebarOptions {
            title: cfg!(any(windows, target_os = "linux")).then(|| "CompressO".into()),
            appears_transparent: true,
            traffic_light_position: cfg!(target_os = "macos").then(|| point(px(14.0), px(14.0))),
        }),
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    {
        window_options.window_decorations = Some(gpui_kit::WindowDecorations::Client);
        window_options.app_id = Some(crate::core::paths::APP_IDENTIFIER.into());
    }
    window_options.icon = window_icon();
    window_options
}

fn window_icon() -> Option<Arc<image::RgbaImage>> {
    gpui_kit::AssetSource::load(
        &crate::ui::icons::CompressoAssets,
        "images/logo.png",
    )
    .ok()
    .flatten()
    .and_then(|bytes| image::load_from_memory(&bytes).ok())
    .map(|img| std::sync::Arc::new(img.to_rgba8()))
}

#[cfg(windows)]
fn reveal_window(window: &mut Window, _cx: &mut gpui_kit::App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};

    // GPUI builds the scene in open_window, but hidden windows receive no frame
    // ticks. Queue a paint so the renderer can submit it before activation.
    if let Ok(handle) = HasWindowHandle::window_handle(window) {
        if let RawWindowHandle::Win32(handle) = handle.as_raw() {
            // SAFETY: this window owns the HWND and WM_PAINT carries no pointers.
            if unsafe { PostMessageW(handle.hwnd.get() as _, WM_PAINT, 0, 0) } != 0 {
                // Windows queues activation on its executor after the paint callback.
                window.on_next_frame(|window, _| window.activate_window());
                return;
            }
        }
    }
    window.activate_window();
}

fn open_or_focus_main_window(
    paths: Vec<PathBuf>,
    main_window_slot: &Arc<std::sync::Mutex<Option<gpui_kit::AnyWindowHandle>>>,
    main_app_slot: &Arc<std::sync::Mutex<Option<Entity<CompressoApp>>>>,
    cx: &mut gpui_kit::App,
) {
    #[cfg(target_os = "linux")]
    if crate::sys::cli_server::is_launched_for_cli() {
        tray_window::sync_menu_bar_icon(crate::core::settings::load_domain_settings().show_menu_bar_icon, cx);
    }
    crate::sys::cli_server::keep_app_open();
    cx.activate(true);
    let paths = match preparation::gate(paths, main_window_slot, main_app_slot, cx) {
        Some(paths) => paths,
        None => return,
    };
    open_prepared_main_window(paths, main_window_slot, main_app_slot, None, cx);
}

// A launch can be forwarded after preparation completes but before GPUI
// finishes opening the main window. Only one window may own the player.
#[derive(Default)]
struct MainWindowOpening {
    pending: Option<Vec<PathBuf>>,
}

impl gpui_kit::Global for MainWindowOpening {}

impl MainWindowOpening {
    fn begin(&mut self, paths: Vec<PathBuf>) -> bool {
        if let Some(pending) = &mut self.pending {
            pending.extend(paths);
            return false;
        }
        self.pending = Some(paths);
        true
    }
}

#[test]
fn simultaneous_launches_share_one_main_window_and_keep_forwarded_files() {
    let mut opening = MainWindowOpening::default();
    assert!(opening.begin(Vec::new()));
    assert!(!opening.begin(Vec::new()));
    assert!(!opening.begin(vec!["one.mp4".into()]));
    assert!(!opening.begin(vec!["two.wav".into()]));
    assert_eq!(
        opening.pending.take().unwrap(),
        [PathBuf::from("one.mp4"), PathBuf::from("two.wav")]
    );
    assert!(opening.begin(Vec::new()));
}

fn open_prepared_main_window(
    paths: Vec<PathBuf>,
    main_window_slot: &Arc<std::sync::Mutex<Option<gpui_kit::AnyWindowHandle>>>,
    main_app_slot: &Arc<std::sync::Mutex<Option<Entity<CompressoApp>>>>,
    preparation: Option<gpui_kit::AnyWindowHandle>,
    cx: &mut gpui_kit::App,
) {
    let existing_win = main_window_slot.lock().ok().and_then(|g| *g);
    if let Some(handle) = existing_win {
        let focused = cx
            .update_window(handle, |_root, window, _cx| {
                window.activate_window();
            })
            .is_ok();
        if focused {
            if let Some(setup) = preparation {
                let _ = cx.update_window(setup, |_, window, _| window.remove_window());
            }
            if !paths.is_empty() {
                let existing_app = main_app_slot.lock().ok().and_then(|g| g.clone());
                if let Some(app_entity) = existing_app {
                    app_entity.update(cx, |this, cx| {
                        this.import_paths(paths, cx);
                    });
                }
            }
            return;
        }
    }
    if !cx.default_global::<MainWindowOpening>().begin(paths) {
        return;
    }
    let mw_open = main_window_slot.clone();
    let ma_open = main_app_slot.clone();
    let window_options = build_main_window_options(cx);
    #[cfg(target_os = "linux")]
    let geometry = LinuxWindowGeometry {
        requested: window_options.window_bounds.filter(|_| {
            std::env::var_os("WAYLAND_DISPLAY").is_some()
                && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.split(':').any(|d| d == "COSMIC"))
        }).map(saved_bounds_from_window),
        opened_at: std::time::Instant::now(),
        title_height: 0.0,
    };
    let opening = gpui_kit::open_window(window_options, cx, move |window, cx| {
        let paths = cx.default_global::<MainWindowOpening>().pending.take().unwrap_or_default();
        #[cfg(windows)]
        window.defer(cx, reveal_window);
        if let Ok(mut g) = mw_open.lock() {
            *g = Some(window.window_handle());
        }
        // Keep the original entity, including the weak targets of all in-flight
        // progress, history and save tasks. Only the native window is new.
        let retained = ma_open.lock().ok().and_then(|slot| slot.clone());
        let view = if let Some(view) = retained {
            view.update(cx, |app, cx| {
                app.retain_on_close = false;
                #[cfg(target_os = "linux")]
                {
                    app.window_geometry = geometry;
                }
                app.bind_main_window(window, cx);
                app.import_paths(paths, cx);
                cx.notify();
            });
            view
        } else {
            cx.new(|cx| CompressoApp::new(
                paths,
                #[cfg(target_os = "linux")]
                geometry,
                window, cx, None,
            ))
        };
        if let Ok(mut g) = ma_open.lock() {
            *g = Some(view.clone());
        }
        // gpui_kit::open_window already installs Root. A second Linux
        // frame puts the title bar inside another 20 px shadow inset.
        #[cfg(target_os = "linux")]
        return view;
        #[cfg(not(target_os = "linux"))]
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(err) = opening.await {
            cx.update(|cx| cx.default_global::<MainWindowOpening>().pending = None);
            log::error!("Could not open main window: {err}");
        }
        // Without a tray host, closing the last window quits the app. Keep
        // setup alive until GPUI has registered its replacement.
        if let Some(setup) = preparation {
            // AppKit delivers popup deactivation asynchronously. Keep its
            // handle alive through the handoff, even when tools were ready.
            #[cfg(target_os = "macos")]
            for _ in 0..10 {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if !cx.update_window(setup, |_, window, _| window.is_window_active()).unwrap_or(false) {
                    break;
                }
            }
            let _ = cx.update_window(setup, |_, window, _| window.remove_window());
        }
    })
    .detach();
}

/// Build localized native OS menu bar (macOS) using the active i18n locale.
pub(crate) fn build_native_menus() -> Vec<Menu> {
    vec![
        Menu::new("CompressO").items(vec![
            MenuItem::action(t_or("native.aboutApp", "About CompressO"), OpenAbout),
            MenuItem::separator(),
            MenuItem::action(t_or("native.settings", "Settings…"), OpenSettings),
            MenuItem::action(
                t_or("settings.about.checkForUpdates", "Check for Updates"),
                CheckForUpdates,
            ),
            MenuItem::separator(),
            MenuItem::os_submenu(t_or("native.services", "Services"), gpui_kit::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(t_or("native.hideApp", "Hide CompressO"), HideApp),
            MenuItem::action(t_or("native.hideOthers", "Hide Others"), HideOthers),
            MenuItem::separator(),
            MenuItem::action(t_or("native.quitApp", "Quit CompressO"), QuitApp),
        ]),
        Menu::new(t_or("native.file", "File")).items(vec![
            MenuItem::action(t_or("menu.addMedia", "Add Media…"), AddMedia),
            MenuItem::separator(),
            MenuItem::action(t_or("menu.saveOutput", "Save Output…"), SaveOutput),
            MenuItem::separator(),
            MenuItem::action(t_or("native.closeWindow", "Close Window"), CloseMainWindow),
        ]),
        Menu::new(t_or("native.edit", "Edit")).items(vec![
            MenuItem::os_action(t_or("native.undo", "Undo"), EditUndo, gpui_kit::OsAction::Undo),
            MenuItem::os_action(t_or("native.redo", "Redo"), EditRedo, gpui_kit::OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(t_or("native.cut", "Cut"), EditCut, gpui_kit::OsAction::Cut),
            MenuItem::os_action(t_or("native.copy", "Copy"), EditCopy, gpui_kit::OsAction::Copy),
            MenuItem::os_action(t_or("native.paste", "Paste"), EditPaste, gpui_kit::OsAction::Paste),
            MenuItem::os_action(
                t_or("native.selectAll", "Select All"),
                EditSelectAll,
                gpui_kit::OsAction::SelectAll,
            ),
        ]),
        Menu::new(t_or("native.view", "View")).items(vec![MenuItem::action(
            t_or("native.fullScreen", "Toggle Full Screen"),
            ToggleFullscreen,
        )]),
        Menu::new(t_or("native.window", "Window")).items(vec![
            MenuItem::action(t_or("native.minimize", "Minimize"), MinimizeWindow),
            MenuItem::action(t_or("native.zoom", "Zoom"), ZoomWindow),
            MenuItem::separator(),
            MenuItem::action(t_or("native.closeWindow", "Close Window"), CloseMainWindow),
        ]),
        Menu::new(t_or("native.help", "Help")).items(vec![
            MenuItem::action(t_or("menu.fileBug", "File Bug Report"), HelpBugReport),
            MenuItem::action(
                t_or("menu.requestFeature", "Request Feature"),
                HelpFeatureRequest,
            ),
            MenuItem::action(t_or("settings.about.changelog.view", "View Changelog"), HelpChangelog),
            MenuItem::separator(),
            MenuItem::action("GitHub", HelpGithub),
            MenuItem::action(t_or("settings.about.website.title", "Website"), HelpWebsite),
        ]),
    ]
}

fn show_initial_window(files: bool, background: bool, login: bool, tray: bool, tray_only: bool) -> bool {
    files || !(background || (login && tray && tray_only))
}

#[test]
fn playback_cap_uses_physical_pane_size() {
    assert_eq!(CompressoApp::cap_from_physical(640.0), 854);
    assert_eq!(CompressoApp::cap_from_physical(900.0), 1080);
    assert_eq!(CompressoApp::cap_from_physical(1280.0), 1280);
    assert_eq!(CompressoApp::cap_from_physical(2560.0), 1600);
}

#[test]
fn startup_respects_login_and_cli_but_always_shows_requested_files() {
    assert!(!show_initial_window(false, true, false, false, false));
    assert!(!show_initial_window(false, false, true, true, true));
    assert!(show_initial_window(false, false, true, false, true));
    assert!(show_initial_window(false, false, true, true, false));
    assert!(show_initial_window(false, false, false, true, true));
    assert!(show_initial_window(true, true, true, true, true));
}

/// Launch the native GPUI CompressO desktop application.
pub fn run() {
    // Single-instance: a launch while CompressO is already running
    // (e.g. the login item firing at boot next to a manual launch, or
    // an open-with invocation) forwards its paths to the running
    // instance and exits, instead of opening a second window.
    let forward_paths = crate::bridge::argv_import_paths();
    if crate::bridge::try_forward_to_running_instance(&forward_paths) {
        return;
    }
    let single_rx = crate::bridge::start_single_instance_listener();
    crate::core::host::init_native_host();
    crate::sys::logging::init_logging();
    let host_app = crate::core::host::AppHandle::new();
    // CLI and login-only launches also need the bundled tools without a window.
    crate::core::tool_bundle::start_preparation();
    // CLI-only launches must not install folder watchers while loading settings.
    crate::sys::cli_server::init_launch_mode();
    let main_window_slot: Arc<std::sync::Mutex<Option<gpui_kit::AnyWindowHandle>>> =
        Arc::new(std::sync::Mutex::new(None));
    let main_app_slot: Arc<std::sync::Mutex<Option<Entity<CompressoApp>>>> =
        Arc::new(std::sync::Mutex::new(None));

    // Unified event channel for Finder "Open With" / Dock drops (`on_open_urls`)
    // and single-instance forwarded launches (`single_rx`). Wakes GPUI
    // reactively with zero polling CPU even when the window is idle or closed.
    let (open_tx, mut open_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<PathBuf>>();
    if let Some(rx) = single_rx {
        let single_tx = open_tx.clone();
        std::thread::Builder::new()
            .name("compresso-single-bridge".into())
            .spawn(move || {
                while let Ok((raw_paths, focus)) = rx.recv() {
                    if !focus && raw_paths.is_empty() {
                        continue;
                    }
                    let paths: Vec<PathBuf> = raw_paths.into_iter().map(PathBuf::from).collect();
                    if single_tx.send(paths).is_err() {
                        break;
                    }
                }
            })
            .ok();
    }

    let app = crate::ui_scale::application().with_assets(CompressoAssets);
    let url_tx = open_tx.clone();
    app.on_open_urls(move |urls| {
        let paths: Vec<PathBuf> = urls.iter().filter_map(|u| decode_open_url(u)).collect();
        if !paths.is_empty() {
            let _ = url_tx.send(paths);
        }
    });
    // Buffer reopen events just like open-with files during first-run migration.
    app.on_reopen(move |_cx| {
        let _ = open_tx.send(Vec::new());
    });

    app.run(move |cx| {
        gpui_kit::init(cx);
        crate::ui::fonts::register(cx);
        preparation::startup(cx, move |setup, cx| {
            crate::sys::cli_settings::load_from_disk(&host_app);
            crate::sys::watch_folders::init(&host_app);
            #[cfg(not(target_os = "linux"))]
            crate::sys::clipboard_watch::init(&host_app);
            #[cfg(target_os = "linux")]
            crate::sys::clipboard_watch::linux::init(cx);
            crate::sys::cli_server::start(&host_app);

            std::mem::forget(cx.on_app_quit(|_cx| async {
                crate::core::media_process::kill_running_processes();
                let host = crate::core::host::AppHandle::new();
                crate::sys::history::flush_blocking(&host);
                crate::sys::logging::finish_crash_reporting();
                let _ = crate::sys::dock::clear_dock_badge(host);
            }));

            #[cfg(target_os = "macos")]
            cx.bind_keys([
                KeyBinding::new("cmd-h", HideApp, None),
                KeyBinding::new("cmd-alt-h", HideOthers, None),
                KeyBinding::new("cmd-m", MinimizeWindow, None),
                KeyBinding::new("cmd-w", CloseMainWindow, None),
                KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, None),
            ]);
            cx.bind_keys([
                KeyBinding::new("cmd-,", OpenSettings, None),
                KeyBinding::new("ctrl-,", OpenSettings, None),
                KeyBinding::new("escape", CloseSettings, None),
                KeyBinding::new("cmd-q", QuitApp, None),
                KeyBinding::new("ctrl-q", QuitApp, None),
                KeyBinding::new("cmd-o", AddMedia, None),
                KeyBinding::new("ctrl-o", AddMedia, None),
            ]);

            // Native menu bar (macOS): localized via active i18n locale.
            crate::i18n::set_language(&crate::core::settings::load_ui_preferences().language);
            cx.set_menus(build_native_menus());

            let mw_closed = main_window_slot.clone();
            let ma_closed = main_app_slot.clone();
            std::mem::forget(cx.on_window_closed(move |cx, window_id| {
                if let Some(b) = crate::bridge::last_bounds() {
                    let _ = crate::bridge::save_window_state(&b);
                }
                if let Ok(mut g) = mw_closed.lock() {
                    if g.is_some_and(|h| h.window_id() == window_id) {
                        *g = None;
                        if let Ok(mut app_g) = ma_closed.lock() {
                            if !app_g.as_ref().is_some_and(|view| view.read(cx).retain_on_close) {
                                *app_g = None;
                                crate::core::compression_status::update_compression_status(
                                    &crate::core::host::AppHandle::new(),
                                    Default::default(),
                                );
                            }
                        }
                    }
                }
            }));

            let initial_paths: Vec<PathBuf> = std::env::args()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();

            tray_window::start_tray_controller(
                main_window_slot.clone(),
                main_app_slot.clone(),
                cx,
            );

            let mw_rx = main_window_slot.clone();
            let ma_rx = main_app_slot.clone();
            cx.spawn(async move |cx| {
                while let Some(paths) = open_rx.recv().await {
                    let _ = cx.update(|cx| {
                        open_or_focus_main_window(paths, &mw_rx, &ma_rx, cx);
                    });
                }
            })
            .detach();

            let domain = crate::core::settings::load_domain_settings();
            let login = std::env::args().any(|arg| arg == crate::sys::login_item::OPENED_AT_LOGIN_ARG);
            if show_initial_window(
                !initial_paths.is_empty(),
                crate::sys::cli_server::take_background_launch(),
                login && cfg!(any(windows, target_os = "macos")),
                domain.show_menu_bar_icon,
                domain.open_in_menu_bar_only,
            ) {
                if setup.is_some() {
                    cx.activate(true);
                    open_prepared_main_window(initial_paths, &main_window_slot, &main_app_slot, setup, cx);
                } else {
                    open_or_focus_main_window(initial_paths, &main_window_slot, &main_app_slot, cx);
                }
            }
        });
    });
}

// COSMIC requests an outer size but reports client height after its first
// configure. Measure the decoration once so each restart preserves the size.
#[cfg(target_os = "linux")]
pub(crate) struct LinuxWindowGeometry {
    requested: Option<crate::bridge::SavedWindowBounds>,
    opened_at: std::time::Instant,
    title_height: f32,
}

#[cfg(target_os = "linux")]
impl LinuxWindowGeometry {
    fn for_restore(&mut self, mut b: crate::bridge::SavedWindowBounds) -> crate::bridge::SavedWindowBounds {
        if let Some(requested) = &self.requested {
            if b.w != requested.w || b.h != requested.h || b.maximized || b.fullscreen {
                let delta = requested.h - b.h;
                if self.opened_at.elapsed() < std::time::Duration::from_secs(2)
                    && !b.maximized && !b.fullscreen && !requested.maximized && !requested.fullscreen
                    && b.w == requested.w && (20.0..=60.0).contains(&delta)
                {
                    self.title_height = delta;
                }
                self.requested = None;
            }
        }
        b.h += self.title_height;
        b
    }
}

fn saved_bounds_from_window(wb: WindowBounds) -> crate::bridge::SavedWindowBounds {
    let (b, maximized, fullscreen) = match wb {
        WindowBounds::Windowed(b) => (b, false, false),
        WindowBounds::Maximized(b) => (b, true, false),
        WindowBounds::Fullscreen(b) => (b, false, true),
    };
    crate::bridge::SavedWindowBounds {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
        maximized,
        fullscreen,
    }
}

fn restored_window_bounds(cx: &gpui_kit::App) -> WindowBounds {
    let default_bounds = || {
        WindowBounds::Windowed(Bounds::new(
            point(px(160.0), px(80.0)),
            size(px(1000.0), px(760.0)),
        ))
    };
    let Some(saved) = crate::bridge::load_window_state() else {
        return default_bounds();
    };
    let w = saved.w.max(MIN_WINDOW_W);
    let h = saved.h.max(MIN_WINDOW_H);
    let mut x = saved.x;
    let mut y = saved.y;

    // Ensure at least a 64x64 portion of the restored window is visible on a
    // connected display (e.g. if an external monitor was disconnected).
    let displays = cx.displays();
    if !displays.is_empty() {
        let visible_on_any = displays.iter().any(|d| {
            let db = d.bounds();
            let dx = f32::from(db.origin.x);
            let dy = f32::from(db.origin.y);
            let dw = f32::from(db.size.width);
            let dh = f32::from(db.size.height);
            let ix0 = x.max(dx);
            let iy0 = y.max(dy);
            let ix1 = (x + w).min(dx + dw);
            let iy1 = (y + h).min(dy + dh);
            (ix1 - ix0) >= 64.0 && (iy1 - iy0) >= 64.0
        });
        if !visible_on_any {
            let db = displays[0].bounds();
            let dx = f32::from(db.origin.x);
            let dy = f32::from(db.origin.y);
            let dw = f32::from(db.size.width);
            let dh = f32::from(db.size.height);
            x = (dx + (dw - w).max(0.0) * 0.5).max(dx);
            y = (dy + (dh - h).max(0.0) * 0.5).max(dy);
        }
    }

    let bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    if saved.fullscreen {
        WindowBounds::Fullscreen(bounds)
    } else if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}


#[cfg(test)]
mod preset_mapping_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preset_settings_round_trip_through_cfg() {
        // Start from a fully customized config, serialize to preset
        // settings, apply onto a default config, compare the subset.
        let mut src = VideoUiConfig::default();
        src.mode = "targetSize".to_string();
        src.quality = 72;
        src.target_size_mb = 42.5;
        src.enable_codec = true;
        src.codec = "h265".to_string();
        src.enable_dimensions = true;
        src.dimensions = Some((1280, 720));
        src.enable_fps = true;
        src.fps = 24;
        src.enable_speed = true;
        src.speed = 1.5;
        src.enable_transform = true;
        src.rotate_deg = 90;
        src.flip_h = true;
        src.extension = "mkv".to_string();
        src.keep_metadata = false;
        src.volume_pct = 150.0;
        src.enable_audio_codec = true;
        src.audio_codec = "opus".to_string();
        src.enable_audio_channels = true;
        src.audio_channels = 1;
        src.enable_audio_bitrate = true;
        src.audio_bitrate_kbps = 192;

        let settings = CompressoApp::cfg_to_preset_settings(&src);
        let mut dst = VideoUiConfig::default();
        CompressoApp::apply_preset_settings_to(&mut dst, &settings, Some((1280, 720)));

        assert_eq!(dst.mode, src.mode);
        assert_eq!(dst.quality, src.quality);
        assert_eq!(dst.target_size_mb, src.target_size_mb);
        assert!(dst.enable_codec && dst.codec == src.codec);
        assert!(dst.enable_dimensions && dst.dimensions == src.dimensions);
        assert_eq!(dst.longer_side(), Some(1280));
        assert!(dst.enable_fps && dst.fps == src.fps);
        assert!(dst.enable_speed && dst.speed == src.speed);
        assert!(dst.enable_transform && dst.rotate_deg == 90 && dst.flip_h && !dst.flip_v);
        assert_eq!(dst.extension, src.extension);
        assert_eq!(dst.keep_metadata, src.keep_metadata);
        assert_eq!(dst.volume_pct, 150.0);
        assert!(dst.enable_audio_codec && dst.audio_codec == src.audio_codec);
        assert!(dst.enable_audio_channels && dst.audio_channels == 1);
        assert!(dst.enable_audio_bitrate && dst.audio_bitrate_kbps == 192);
        let _ = json!(null);
    }
}

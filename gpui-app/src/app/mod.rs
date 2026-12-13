//! Production native GPUI CompressO desktop application root (`CompressoApp`).
//!
//! Replaces the old skeleton spike as the default entry point (`./target/debug/compresso`).
//! Keeps `--gallery` permanently available for component parity inspection.

mod batch_screen;
mod image_screen;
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

use gpui_kit::component::Root;
use gpui_kit::component::ThemeMode;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    actions, div, point, px, size, AnimationExt, AnyElement, AppContext, Bounds, Context, Entity,
    ExternalPaths, DragMoveEvent, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseExitEvent, Menu,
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
use crate::ui::tokens::{rgb, rgba, ThemeTokens, UiAccent, ZINC_400, ZINC_600};
use crate::ui::{
    Button, ButtonColor, ButtonVariant, Card, CardBody, CompressoAssets, CompressoIcon,
    CompressoIconName, DashedBorder, Divider, Image, ImageFit, ImageRadius, SettingsDialog,
    SettingsState, SettingsTriggerButton, Spinner, SpinnerSize, TimelineModel, Toaster,
    VideoPlayer, VideoTimeline,
};

actions!(compresso_app, [OpenSettings, CloseSettings, QuitApp]);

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

pub struct CompressoApp {
    pub settings_state: Entity<SettingsState>,
    pub timeline_state: Entity<TimelineModel>,
    pub video_player: Option<VideoPlayerEngine>,
    pub media: Vec<ProbedMedia>,
    pub batch: batch_screen::BatchState,
    pub is_loading_media: bool,
    pub is_dragging_files: bool,
    /// Forwarded launches from later instances (single-instance socket).
    pub single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    pub video_config: VideoUiConfig,
    pub video_settings_tab: SharedString,
    /// Single-image config/state (Tauri `ImageConfig` parity).
    pub image_config: image_ui_config::ImageUiConfig,
    pub image_settings_tab: SharedString,
    pub image_dr_info: Option<crate::core::image_dynamic_range::ImageDynamicRangeInfo>,
    /// Rasterized preview for SVG sources (GPUI cannot render SVG).
    pub image_preview_path: Option<PathBuf>,
    pub image_compare: bool,
    pub image_compare_frac: f32,
    pub image_compare_drag: bool,
    pub image_show_original: bool,
    pub image_target_in_mb: bool,
    pub image_preset_applied_id: String,
    pub image_preset_snapshot: Option<String>,
    pub image_preset_save_open: bool,
    pub image_info_tab: SharedString,
    pub image_info_basic: Option<crate::core::domain::ImageBasicInfo>,
    pub image_info_dimensions: Option<crate::core::domain::ImageDimensions>,
    pub image_info_color: Option<crate::core::domain::ImageColorInfo>,
    pub image_info_exif: Option<crate::core::domain::ExifInfo>,
    pub image_info_loading: bool,
    /// Watermark preview edit state (video/image single screens).
    pub watermark_edit_mode: bool,
    pub watermark_drag: Option<(f64, f64)>,
    pub watermark_box_cell: Rc<Cell<(f32, f32, f32, f32)>>,
    pub watermark_dims: Option<(u32, u32)>,
    pub watermark_dims_for: String,
    pub is_compressing: bool,
    pub compression_progress: f32,
    /// Smoothed copy of `compression_progress` for display (eases toward
    /// the target so pass-boundary jumps don't jerk the big % counter).
    pub display_progress: f32,
    pub compression_output: Option<CompressionOutput>,
    /// Source player kept while the output player is previewed, so
    /// "Compress Again" can restore it.
    pub source_player: Option<VideoPlayerEngine>,
    /// Probed dimensions of the compressed output (preview box aspect).
    pub output_dims: Option<(u32, u32)>,
    /// Lazily extracted slideshow frames shown during compression
    /// (`comp_frames[i]` is the extracted JPG for `comp_frame_times[i]`,
    /// `None` until extracted). Generation invalidates stale work.
    pub comp_frames: Vec<Option<PathBuf>>,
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
    pub is_saving_output: bool,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// Batch id of the in-flight main-window compression (the media
    /// id), sent with the shared cancel event on confirm-cancel.
    pub compression_batch_id: Option<String>,
    pub target_size_unit_gb: bool,
    pub clips_in_minutes: bool,
    /// Transform editor (left preview surface) state.
    pub transform_edit_mode: bool,
    pub transform_still_path: Option<PathBuf>,
    pub transform_render_path: Option<PathBuf>,
    pub transform_render_gen: u64,
    pub transform_render_in_flight: bool,
    pub transform_render_dirty: bool,
    /// Measured (x, y, w, h) of the editor image box in window
    /// coordinates, for crop-drag hit math.
    pub transform_box_cell: Rc<Cell<(f32, f32, f32, f32)>>,
    pub crop_drag: Option<CropDragState>,
    pub show_full_info: bool,
    /// File the Media Info modal describes: the input before
    /// compression, the OUTPUT afterwards (saved path once saved,
    /// else the temp output) — the header fully switches to the
    /// output file on completion, so the info must too.
    pub info_path: Option<PathBuf>,
    /// Measured (w, h) of the video preview flex area, updated by a
    /// canvas measurer during paint; drives the player box size so the
    /// video fills the available space (like the Tauri preview).
    pub preview_area_cell: Rc<Cell<(f32, f32)>>,
    /// Last viewport size seen by render + how many consecutive
    /// renders it has been stable (settled-clamp for the window
    /// minimum: only resize once the user stops dragging, so the
    /// clamp never fights a live resize with jitter).
    pub last_viewport: (f32, f32),
    pub viewport_stable: u32,
    pub clamp_scheduled: bool,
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

impl CompressoApp {
    pub fn new(
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
        single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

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

        window.set_background_appearance(if loaded.tinted_window {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        });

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

        let timeline_state = cx.new(|_cx| TimelineModel::new(10.0));
        // Every timeline change (seek, page, playhead tick, first
        // viewport measure) re-evaluates which waveform chunks are
        // needed; `sync_waveform_chunks` no-ops when nothing is missing.
        cx.observe(&timeline_state, |this, tl_ent, cx| {
            // Keep VideoUiConfig::trim_segments synced live with every
            // timeline edit (drag handles, split, delete, undo, redo, reset).
            let (show_trim, segs) = {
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
                )
            };
            if show_trim && !segs.is_empty() {
                this.video_config.trim_start_secs = segs.first().map(|s| s.start).unwrap_or(0.0);
                this.video_config.trim_end_secs = segs.last().map(|s| s.end).unwrap_or(0.0);
                this.video_config.trim_segments = segs;
            }
            this.sync_waveform_chunks(cx);
            cx.notify();
        })
        .detach();

        let mut app = Self {
            settings_state,
            timeline_state,
            video_player: None,
            media: Vec::new(),
            is_loading_media: false,
            is_dragging_files: false,
            single_rx,
            video_config: VideoUiConfig::default(),
            video_settings_tab: "video".into(),
            image_config: image_ui_config::ImageUiConfig::default(),
            image_settings_tab: "image".into(),
            image_dr_info: None,
            image_preview_path: None,
            image_compare: false,
            image_compare_frac: 0.5,
            image_compare_drag: false,
            image_show_original: false,
            image_target_in_mb: false,
            image_preset_applied_id: "standard".to_string(),
            image_preset_snapshot: None,
            image_preset_save_open: false,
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
            is_compressing: false,
            compression_progress: 0.0,
            display_progress: 0.0,
            compression_output: None,
            source_player: None,
            output_dims: None,
            comp_frames: Vec::new(),
            comp_frame_times: Vec::new(),
            comp_generation: 0,
            cancel_confirm_pending: false,
            is_cancelling: false,
            cancel_confirm_gen: 0,
            cancel_btn_opacity: 1.0,
            preset_applied_id: "standard".to_string(),
            preset_snapshot: None,
            preset_save_open: false,
            is_saving_output: false,
            cancel_flag: None,
            compression_batch_id: None,
            target_size_unit_gb: false,
            clips_in_minutes: true,
            transform_edit_mode: false,
            transform_still_path: None,
            transform_render_path: None,
            transform_render_gen: 0,
            transform_render_in_flight: false,
            transform_render_dirty: false,
            transform_box_cell: Rc::new(Cell::new((0.0, 0.0, 0.0, 0.0))),
            crop_drag: None,
            show_full_info: false,
            info_path: None,
            preview_area_cell: Rc::new(Cell::new((0.0, 0.0))),
            last_viewport: (0.0, 0.0),
            viewport_stable: 0,
            clamp_scheduled: false,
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
        if !initial_paths.is_empty() {
            app.import_paths(initial_paths, cx);
        }
        app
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
        if self.settings_state.read(cx).is_open {
            self.settings_state.update(cx, |s, cx| {
                s.is_open = false;
                cx.notify();
            });
            cx.notify();
            return;
        }
        if self.show_full_info {
            self.show_full_info = false;
            cx.notify();
            return;
        }
        if self.preset_save_open || self.image_preset_save_open {
            self.preset_save_open = false;
            self.image_preset_save_open = false;
            cx.notify();
            return;
        }
        if self.transform_edit_mode {
            self.exit_transform_edit(cx);
            return;
        }
        if self.watermark_edit_mode {
            self.watermark_edit_mode = false;
            self.watermark_drag = None;
            cx.notify();
            return;
        }
        if self.batch.selected_media_index.is_some() {
            self.apply_customize_media(cx);
            return;
        }
        if !self.media.is_empty() && !self.is_compressing && !self.is_loading_media {
            if self.media.len() > 1 {
                self.exit_batch_media(cx);
            } else {
                self.clear_selection(cx);
            }
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(ref player) = self.video_player {
            player.stop();
        }
        self.video_player = None;
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        self.media.clear();
        self.batch.reset();
        self.is_compressing = false;
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.compression_output = None;
        self.source_player = None;
        self.output_dims = None;
        self.cleanup_comp_frames(cx);
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        self.cancel_flag = None;
        self.compression_batch_id = None;
        self.transform_edit_mode = false;
        self.transform_still_path = None;
        self.transform_render_path = None;
        self.transform_render_gen = self.transform_render_gen.wrapping_add(1);
        self.crop_drag = None;
        self.show_full_info = false;
        self.reset_info_state();
        self.reset_waveform_state();
        self.video_config = VideoUiConfig::default();
        self.video_settings_tab = "video".into();
        self.image_config = image_ui_config::ImageUiConfig::default();
        self.image_settings_tab = "image".into();
        self.image_dr_info = None;
        self.image_preview_path = None;
        self.image_compare = false;
        self.image_compare_frac = 0.5;
        self.image_compare_drag = false;
        self.image_show_original = false;
        self.image_target_in_mb = false;
        self.image_preset_applied_id = "standard".to_string();
        self.image_preset_snapshot = None;
        self.image_preset_save_open = false;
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
        if let Some(dir) =
            crate::core::paths::app_cache_dir().map(|d| d.join("compression-frames"))
        {
            cx.background_executor()
                .spawn(async move {
                    let _ = std::fs::remove_dir_all(&dir);
                })
                .detach();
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
        const AUDIO_KEYS: [&str; 11] = [
            "shouldUseTargetSize",
            "targetSizeInMB",
            "convertToExtension",
            "quality",
            "shouldEnableCustomSpeed",
            "customSpeed",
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

    /// Save the current config as a new video preset (Tauri Save-as-new).
    pub fn save_current_as_preset(&mut self, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let is_audio = self.active_media_is_audio_file();
        let settings = if is_audio {
            Self::cfg_to_audio_preset_settings(&self.video_config)
        } else {
            Self::cfg_to_preset_settings(&self.video_config)
        };
        let applied = self.preset_applied_id.clone();
        let new_id = self.settings_state.update(cx, |s, cx| {
            let created = s.presets_store.duplicate(&applied, if is_audio { "audio" } else { "video" });
            if let Some(p) = s
                .presets_store
                .presets
                .iter_mut()
                .find(|p| p.id == created.id)
            {
                p.name = name.clone();
                p.settings = settings.clone();
            }
            s.persist_presets();
            cx.notify();
            created.id
        });
        self.preset_applied_id = new_id;
        self.video_config.preset_name = name;
        self.preset_snapshot = Some(self.cfg_snapshot());
        self.preset_save_open = false;
        cx.notify();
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

    /// Re-apply the applied preset, discarding config changes since.
    pub fn revert_preset(&mut self, cx: &mut Context<Self>) {
        let id = self.preset_applied_id.clone();
        self.apply_video_preset(&id, cx);
    }

    /// Build the JSON Contract for the current video config (the same
    /// document Tauri's Copy/Export JSON produces), via the shared
    /// core translator.
    /// The current config as a StoredPreset (shared by JSON export
    /// and history contract recording).
    pub fn current_contract_preset(&self, cx: &mut Context<Self>) -> crate::core::presets::StoredPreset {
        let is_image = matches!(
            self.active_single_media().map(|m| m.kind),
            Some(crate::core::probe::MediaKind::Image)
        );
        let applied_id = if is_image {
            self.image_preset_applied_id.clone()
        } else {
            self.preset_applied_id.clone()
        };
        let output = {
            let store = &self.settings_state.read(cx).presets_store;
            store
                .presets
                .iter()
                .find(|p| p.id == applied_id)
                .and_then(|p| p.output.clone())
        };
        let is_audio = self.active_media_is_audio_file();
        let preset = crate::core::presets::StoredPreset {
            id: applied_id,
            name: if is_image {
                self.image_config.preset_name.clone()
            } else {
                self.video_config.preset_name.clone()
            },
            media_type: if is_image {
                "image"
            } else if is_audio {
                "audio"
            } else {
                "video"
            }
            .to_string(),
            settings: if is_image {
                self.image_config.to_preset_settings()
            } else if is_audio {
                Self::cfg_to_audio_preset_settings(&self.video_config)
            } else {
                Self::cfg_to_preset_settings(&self.video_config)
            },
            output,
            revision: None,
            updated_at: None,
        };
        preset
    }

    pub fn build_export_contract_json(&self, cx: &mut Context<Self>) -> String {
        let preset = self.current_contract_preset(cx);
        let contract = crate::core::contract::translate::preset_to_contract(&preset);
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
                            format!("Exported {}", dest.display()),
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
            (Some(out), Some(media)) => out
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
        self.compression_output = None;
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.output_dims = None;
        self.transform_edit_mode = false;
        self.crop_drag = None;
        if let Some(ref src) = self.source_player {
            self.video_player = Some(src.clone());
        }
        cx.notify();
    }

    pub fn set_video_playing(&mut self, playing: bool, cx: &mut Context<Self>) {
        let Some(player) = self.video_player.clone() else {
            return;
        };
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
        let start_t = self.timeline_state.read(cx).current_time;
        player.play_from(start_t);
        self.timeline_state.update(cx, |tl, cx| {
            tl.is_playing = true;
            cx.notify();
        });
        cx.notify();

        let tl_ent = self.timeline_state.clone();
        let player_poll = player;
        cx.spawn(async move |this, cx| loop {
            // 8ms poll (~120Hz) so the timeline playhead tracks the
            // wall clock smoothly on 60/120Hz displays instead of
            // stepping at 30fps; GPUI coalesces redraws to vsync.
            cx.background_executor()
                .timer(Duration::from_millis(8))
                .await;
            let keep_going = this
                .update(cx, |app, cx| {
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
                    tl_ent.update(cx, |tl, cx| {
                        // Skip trimmed-out regions during playback when trim is enabled
                        if tl.show_trim_track && tl.is_trimmed() && !tl.trim_segments.is_empty() {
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
                        // tail beyond the last video frame): pause here
                        // instead of the engine slamming the clock.
                        if tl.current_time >= tl.duration - 0.01 {
                            end_reached = true;
                            tl.is_playing = false;
                        }
                        tl.ensure_playhead_visible();
                        cx.notify();
                    });
                    if stop_eof || end_reached {
                        player_poll.pause();
                        cx.notify();
                        return false;
                    }
                    if let Some(target) = jump_to {
                        player_poll.play_from(target);
                    }
                    let _ = app;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    /// Transport keyboard shortcuts, parity with the Tauri player
    /// (`usePlayPauseOnSpace` + VideoPlayer arrows): Space play/pause,
    /// M mute/unmute, Left/Right seek -/+3s. Fires only while the root
    /// focus handle holds focus — switches/buttons/sliders here never
    /// take keyboard focus, so Space still plays/pauses right after
    /// toggling a setting (Tauri behavior), while text entries,
    /// steppers and other focusable controls keep their keys. Never
    /// fires while a dialog/modal is open or without a loaded video.
    pub fn handle_transport_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.video_player.is_none() || self.show_full_info {
            return;
        }
        if self.settings_state.read(cx).is_open {
            return;
        }
        // Escape saves & closes the transform editor (like its Save button).
        if ev.keystroke.key == "escape"
            && self.transform_edit_mode
            && !self.preset_save_open
        {
            self.transform_edit_mode = false;
            self.crop_drag = None;
            cx.notify();
            return;
        }
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let ks = &ev.keystroke;
        // ⌘⇧R reconfigure (back to the original settings) after a
        // completed compression — Tauri CompressionActions parity.
        if ks.key == "r"
            && ks.modifiers.platform
            && ks.modifiers.shift
            && self.compression_output.is_some()
            && !self.is_compressing
        {
            self.reconfigure_to_source(cx);
            return;
        }
        if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
            return;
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
                if ev.is_held {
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
    /// All tabs are prefetched here so inactive panels can be
    /// pre-measured (hidden measurers) and the first tab switch
    /// animates from a known height instead of glitching.
    pub fn open_full_info(&mut self, cx: &mut Context<Self>) {
        self.show_full_info = true;
        if matches!(
            self.active_single_media().map(|m| m.kind),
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
        self.fetch_info_tab_id(&tab, cx);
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
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let path = self
            .info_path
            .clone()
            .unwrap_or_else(|| media.path.clone())
            .to_string_lossy()
            .to_string();
        self.info_inflight.push(tab.clone());
        let show_loading = tab == self.info_tab.as_ref();
        if show_loading {
            self.info_loading = true;
            self.info_error = None;
        }
        cx.notify();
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
                            app.info_error = Some("Failed to load media info".to_string());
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
        self.info_path = None;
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
        let (needed, present, chunk_secs, duration) = {
            let tl = self.timeline_state.read(cx);
            (
                tl.needed_waveform_chunks(),
                tl.waveform_chunks.keys().copied().collect::<Vec<u32>>(),
                tl.waveform_chunk_secs,
                tl.duration,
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
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        if media.audio_codec.is_none() || !self.settings_state.read(cx).audio_waveforms {
            return;
        }
        let generation = self.waveform_generation;
        let path = media.path.to_string_lossy().to_string();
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
        let secs = chunk_secs.min((duration - start).max(0.0));
        if secs <= 0.0 {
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
                    secs,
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
                        let peaks =
                            crate::ui::timeline::model::decode_waveform_peaks(&bytes);
                        if peaks.is_empty() {
                            if !app.waveform_failed.contains(&chunk_idx) {
                                app.waveform_failed.push(chunk_idx);
                            }
                        } else {
                            app.timeline_state.update(cx, |tl, cx| {
                                tl.set_waveform_chunk(chunk_idx, peaks);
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
    /// preview (rotate/flip/straighten via FFmpeg, mirroring the
    /// engine's filter order; the crop stays an overlay).
    pub fn enter_transform_edit(&mut self, cx: &mut Context<Self>) {
        self.set_video_playing(false, cx);
        self.transform_edit_mode = true;
        if self.video_config.crop.is_none() {
            self.video_config.crop = Some(video_ui_config::CropFractions::full());
        }
        let Some(media) = self.active_single_media().cloned() else {
            cx.notify();
            return;
        };
        let dur = media.duration_secs.unwrap_or(0.0);
        let t = self
            .timeline_state
            .read(cx)
            .current_time
            .clamp(0.0, (dur - 0.05).max(0.0));
        let Ok(ffmpeg_path) = crate::core::tool_bundle::resolve_tool_path("ffmpeg") else {
            // Fall back to the probed thumbnail as the still.
            self.transform_still_path = media.thumbnail_path.clone();
            self.render_transform_preview(cx);
            cx.notify();
            return;
        };
        let cache = crate::core::paths::app_cache_dir()
            .map(|d| d.join("transform-preview"))
            .unwrap_or_else(|| PathBuf::from("."));
        let out_path = cache.join(format!("still-{}.jpg", media.id));
        let src_path = media.path.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let out_bg = out_path.clone();
            let ok = bg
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
                    matches!(cmd.status(), Ok(s) if s.success()) && out_bg.exists()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if ok && app.transform_edit_mode && app.video_config.enable_transform {
                    app.transform_still_path = Some(out_path);
                    app.render_transform_preview(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn exit_transform_edit(&mut self, cx: &mut Context<Self>) {
        self.transform_edit_mode = false;
        self.crop_drag = None;
        cx.notify();
    }

    /// Re-render the transformed still (rotate/flip/straighten) after
    /// a control change. Coalesces rapid drags (at most 1 FFmpeg render in
    /// flight, displaying each completed frame immediately and chaining one
    /// follow-up render if the slider moved while it ran).
    pub fn render_transform_preview(&mut self, cx: &mut Context<Self>) {
        let Some(still) = self.transform_still_path.clone() else {
            return;
        };
        if self.transform_render_in_flight {
            self.transform_render_dirty = true;
            return;
        }
        self.transform_render_in_flight = true;
        self.transform_render_dirty = false;
        self.transform_render_gen = self.transform_render_gen.wrapping_add(1);
        let gen = self.transform_render_gen;
        let filters = self.video_config.preview_filters();
        let cache = still
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let out_path = cache.join(format!("render-{gen}.jpg"));
        let Ok(ffmpeg_path) = crate::core::tool_bundle::resolve_tool_path("ffmpeg") else {
            self.transform_render_in_flight = false;
            self.transform_render_path = Some(still);
            return;
        };
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let out_bg = out_path.clone();
            let still_bg = still.clone();
            let ok = bg
                .spawn(async move {
                    let mut cmd = std::process::Command::new(&ffmpeg_path);
                    cmd.arg("-hide_banner")
                        .arg("-loglevel")
                        .arg("error")
                        .arg("-i")
                        .arg(&still_bg);
                    if !filters.is_empty() {
                        cmd.arg("-vf").arg(filters.join(","));
                    }
                    cmd.args(["-frames:v", "1", "-q:v", "3", "-y"]).arg(&out_bg);
                    cmd.stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    matches!(cmd.status(), Ok(s) if s.success()) && out_bg.exists()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.transform_render_in_flight = false;
                if ok && app.transform_edit_mode {
                    app.transform_render_path = Some(out_path);
                    cx.notify();
                }
                if app.transform_render_dirty && app.transform_edit_mode {
                    app.transform_render_dirty = false;
                    app.render_transform_preview(cx);
                }
            });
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
            cx.notify();
        }
    }

    /// Pick an external audio file and attach it to the video
    /// (Tauri AudioTracks "Add audio file"): probed for its first
    /// audio stream/duration, then merged at encode time.
    pub fn add_external_audio_track(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t_or("audio.selectFile", "Select an audio file").into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            // The native panel cannot filter by type (gpui-fast has
            // no file-type filter), so validate after picking —
            // only audio files can be attached (Tauri's list).
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| {
                    [
                        "mp3", "wav", "aac", "m4a", "m4b", "flac", "ogg", "oga", "opus",
                        "aiff", "aif", "wma", "mp2",
                    ]
                    .contains(&e.to_ascii_lowercase().as_str())
                })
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
    /// default English language (Tauri Subtitles parity). The native
    /// panel cannot filter by type, so the extension is validated
    /// after picking.
    pub fn add_subtitle_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t_or("subtitles.selectFile", "Select subtitle file (SRT)").into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let is_srt = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("srt"))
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

    /// Pick a custom thumbnail image (png/jpg/jpeg/webp, validated
    /// after picking — see `add_subtitle_file`).
    pub fn pick_custom_thumbnail(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t_or("thumbnail.select", "Select thumbnail image.").into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let ok = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| {
                    ["png", "jpg", "jpeg", "webp"].contains(&e.to_ascii_lowercase().as_str())
                })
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

    pub fn start_video_compression(&mut self, cx: &mut Context<Self>) {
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
        self.compression_output = None;
        self.output_dims = None;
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
        if let Ok(ffmpeg_path) = crate::core::tool_bundle::resolve_tool_path("ffmpeg") {
            let src_path = media.path.clone();
            let bg_frames = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                let Some(frames_dir) = crate::core::paths::app_cache_dir()
                    .map(|d| d.join("compression-frames"))
                else {
                    return;
                };
                let bg_init = bg_frames.clone();
                let frames_dir_init = frames_dir.clone();
                let dir_ready = bg_init
                    .spawn(async move {
                        let _ = std::fs::remove_dir_all(&frames_dir_init);
                        std::fs::create_dir_all(&frames_dir_init).is_ok()
                    })
                    .await;
                if !dir_ready {
                    return;
                }
                for (idx, t) in frame_times.iter().copied().enumerate() {
                    if idx > 0 {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                    }
                    let still_active = this
                        .update(cx, |app, _cx| {
                            app.comp_generation == comp_gen && app.is_compressing
                        })
                        .unwrap_or(false);
                    if !still_active {
                        break;
                    }
                    let out_path = frames_dir.join(format!("f{idx}.jpg"));
                    let ff = ffmpeg_path.clone();
                    let src = src_path.clone();
                    let out_bg = out_path.clone();
                    let ok = bg_frames
                        .spawn(async move {
                            let mut cmd = std::process::Command::new(&ff);
                            cmd.args([
                                "-hide_banner",
                                "-loglevel",
                                "error",
                                "-ss",
                                &format!("{t:.3}"),
                                "-i",
                            ])
                            .arg(&src)
                            .args([
                                "-frames:v",
                                "1",
                                "-vf",
                                "scale=640:-2",
                                "-q:v",
                                "4",
                                "-y",
                            ])
                            .arg(&out_bg);
                            cmd.stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null());
                            matches!(cmd.status(), Ok(s) if s.success()) && out_bg.exists()
                        })
                        .await;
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
        let prog_read = progress_bits.clone();
        let cancel_poll = cancel.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let p = f32::from_bits(prog_read.load(Ordering::Relaxed));
                let keep_going = this
                    .update(cx, |app, cx| {
                        if !app.is_compressing {
                            return false;
                        }
                        let mut changed = false;
                        if (app.compression_progress - p).abs() > 0.002 {
                            app.compression_progress = p;
                            changed = true;
                        }
                        // Ease the display value toward the target so the
                        // big % counter and frame boundary don't jerk at
                        // pass boundaries / stall ends.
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
                    break;
                }
            }
        })
        .detach();

        // Effective output duration (trim/speed aware) for turning
        // batch progress events (encoded duration) into a fraction.
        let eff_dur_ms = {
            let mut d = media.duration_secs.unwrap_or(0.0);
            if cfg.enable_trim && cfg.trim_end_secs > cfg.trim_start_secs {
                d = cfg.trim_end_secs - cfg.trim_start_secs;
            }
            if cfg.enable_speed && cfg.speed > 0.0 {
                d /= cfg.speed.clamp(0.25, 4.0);
            }
            (d * 1000.0).max(1.0)
        };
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
            // Forward batch progress events into the existing
            // poll/ease loop (progress_bits). Subscribed before the
            // encode starts so no early progress is missed.
            let mut rx = crate::core::host::subscribe_events();
            let prog_fwd = prog_write.clone();
            let media_id_fwd = media_bg.id.clone();
            let forwarder = crate::core::host::spawn(async move {
                while let Ok(evt) = rx.recv().await {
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
                    Ok(()) => {
                        let items = vec![crate::core::domain::MediaItemConfig {
                            video_config: Some(domain_cfg),
                            image_config: None,
                            document_config: None,
                        }];
                        match crate::core::batch::compress_media_batch(
                            app2.clone(),
                            media2.id.clone(),
                            items,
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
                                        Ok(CompressionOutput {
                                            temp_path: PathBuf::from(&result.file_path),
                                            output_size_bytes: size,
                                            extension: out_ext.clone(),
                                            saved_path: None,
                                        })
                                    }
                                    Some(_) => {
                                        Err("Unexpected compression result type.".to_string())
                                    }
                                    None => {
                                        Err("Compression produced no output.".to_string())
                                    }
                                }
                            }
                            Err(e) => Err(e),
                        }
                    }
                };
                let _ = tx.send(res);
            });
            let res: Result<CompressionOutput, String> = rx_res
                .await
                .unwrap_or_else(|_| Err("Compression task ended unexpectedly".to_string()));
            forwarder.abort();

            let _ = this.update(cx, |app, cx| {
                app.is_compressing = false;
                app.cancel_flag = None;
                app.compression_batch_id = None;
                app.sync_waveform_chunks(cx);
                match res {
                    Ok(mut out) => {
                        app.compression_progress = 1.0;
                        let is_larger = out.output_size_bytes > media.size_bytes;
                        let should_auto_save =
                            domain.save_location != SaveLocation::Ask && (!is_larger || domain.save_larger_outputs);

                        if should_auto_save {
                            let target_dir = match domain.save_location {
                                SaveLocation::FixedFolder => domain
                                    .save_folder
                                    .as_deref()
                                    .map(PathBuf::from)
                                    .filter(|p| p.is_dir())
                                    .or_else(|| media.path.parent().map(PathBuf::from)),
                                _ => media.path.parent().map(PathBuf::from),
                            };
                            if let Some(dir) = target_dir {
                                let stem = render_output_stem(
                                    &media.path,
                                    &domain.output_file_name_template,
                                    &cfg.preset_name,
                                );
                                let dest = available_output_path(&dir, &stem, &out.extension);
                                if move_output_file(&out.temp_path, &dest).is_ok() {
                                    out.saved_path = Some(dest);
                                }
                            }
                        }

                        // Record in history.json
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let entry = HistoryEntry {
                            id: format!("hist-{now_ms}"),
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
                            preset_name: Some(cfg.preset_name.clone()),
                            contract: Some(
                                crate::core::contract::translate::preset_to_contract(
                                    &app.current_contract_preset(cx),
                                ),
                            ),
                        };
                        if let Ok(updated) = append_history(entry) {
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = updated;
                                cx.notify();
                            });
                        }

                        app.compression_output = Some(out);
                        app.reset_info_state();
                        app.reset_image_info_state();
                        app.info_path = app.compression_output.as_ref().map(|o| {
                            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
                        });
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
                            let src_path = media.path.clone();
                            let bg_probe = cx.background_executor().clone();
                            let out_for_probe = out_path.clone();
                            cx.spawn(async move |this, cx| {
                                let probed = bg_probe
                                    .spawn(async move {
                                        probe_media(out_for_probe, None)
                                    })
                                    .await;
                                let _ = this.update(cx, |app, cx| {
                                    let still_same = app
                                        .media
                                        .first()
                                        .map(|m| &m.path == &src_path)
                                        .unwrap_or(false);
                                    if still_same {
                                        if let Ok(p) = &probed {
                                            let w = p.width.unwrap_or(1280);
                                            let h = p.height.unwrap_or(720);
                                            app.output_dims = Some((w, h));
                                            app.video_player = Some(if p.kind == MediaKind::Audio {
                                                VideoPlayerEngine::audio_only(
                                                    out_path.clone(),
                                                    p.duration_secs.unwrap_or(0.1),
                                                )
                                            } else {
                                                VideoPlayerEngine::new(
                                                    out_path.clone(),
                                                    w,
                                                    h,
                                                    p.duration_secs.unwrap_or(0.1),
                                                    p.fps.unwrap_or(30.0),
                                                    p.audio_codec.is_some(),
                                                )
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

    pub fn copy_output_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.compression_output.clone() else {
            return;
        };
        let path = out.saved_path.clone().unwrap_or_else(|| out.temp_path.clone());
        let mut ext_paths = gpui_kit::ExternalPaths::default();
        ext_paths.0.push(path);
        cx.write_to_clipboard(gpui_kit::ClipboardItem {
            entries: vec![gpui_kit::ClipboardEntry::ExternalPaths(ext_paths)],
        });
        crate::ui::toast::success(cx, t_or("common.copied", "Copied to clipboard."));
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
        let default_dir = media
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let preset_name = if media.kind == MediaKind::Image {
            self.image_config.preset_name.clone()
        } else {
            self.video_config.preset_name.clone()
        };
        let stem = render_output_stem(
            &media.path,
            &domain.output_file_name_template,
            &preset_name,
        );
        let suggested = format!("{stem}.{}", out.extension);
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let temp_path = out.temp_path.clone();
        cx.spawn(async move |this, cx| {
            let chosen = match rx.await {
                Ok(Ok(Some(dest))) => Some(dest),
                _ => None,
            };
            let res = chosen.as_ref().map(|dest| move_output_file(&temp_path, dest));
            let _ = this.update(cx, |app, cx| {
                app.is_saving_output = false;
                match res {
                    Some(Ok(())) => {
                        if let Some(ref mut cur) = app.compression_output {
                            cur.saved_path = chosen.clone();
                        }
                        app.reset_info_state();
                        app.reset_image_info_state();
                        app.info_path = chosen.clone();
                        crate::ui::toast::success(
                            cx,
                            if app.active_single_media().map(|m| m.kind) == Some(MediaKind::Image) {
                                "Saved compressed image"
                            } else {
                                "Saved compressed video"
                            },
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
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Select media to compress".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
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
        if ks.key == "escape" && self.batch.selected_media_index.is_some() {
            self.apply_customize_media(cx);
            return;
        }
        let cmd = ks.modifiers.platform || ks.modifiers.control;
        if !cmd || !ks.modifiers.shift || ks.modifiers.alt || ev.is_held {
            return;
        }
        if self.settings_state.read(cx).is_open
            || self.show_full_info
            || self.preset_save_open
            || self.image_preset_save_open
        {
            return;
        }
        if !self.focus_handle.is_focused(window) {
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
        if self.is_compressing || self.compression_output.is_some() || self.is_loading_media {
            return;
        }
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return;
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
                            let t = t.strip_prefix("file://").unwrap_or(t);
                            let cand = PathBuf::from(t);
                            if cand.exists() {
                                paths.push(cand);
                            }
                        }
                    }
                }
            }
        }
        if !paths.is_empty() {
            self.import_paths(paths, cx);
            return;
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
                        self.import_paths(vec![path], cx);
                    }
                }
            }
        }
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
        self.is_loading_media = true;
        self.is_dragging_files = false;
        cx.notify();

        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let probed = bg
                .spawn(async move {
                    let collected = collect_media_paths(&paths);
                    let mut results = Vec::with_capacity(collected.len());
                    let mut animated_webp = false;
                    for (path, rel) in collected {
                        let is_animated_webp = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("webp"))
                            .unwrap_or(false)
                            && crate::core::image_info::ImageInfo::is_animated_webp(
                                &path.to_string_lossy(),
                            );
                        if is_animated_webp {
                            animated_webp = true;
                            continue;
                        }
                        if let Ok(item) = probe_media(path, rel) {
                            results.push(item);
                        }
                    }
                    (results, animated_webp)
                })
                .await;

            let (probed, animated_webp) = probed;
            let _ = this.update(cx, |app, cx| {
                app.is_loading_media = false;
                if animated_webp {
                    crate::ui::toast::error(
                        cx,
                        t_or(
                            "media.animatedWebp",
                            "Animated WebP images are not supported.",
                        ),
                    );
                }
                if probed.is_empty() && !animated_webp {
                    crate::ui::toast::error(cx, t_or("media.invalidFiles", "No supported media files found"));
                } else {
                    for item in probed {
                        if !app.media.iter().any(|m| m.path == item.path) {
                            app.media.push(item);
                        }
                    }
                    if app.media.len() > 1 {
                        if let Some(ref prev) = app.video_player {
                            prev.stop();
                        }
                        app.video_player = None;
                        app.source_player = None;
                        app.batch.sync_items(&app.media);
                    } else if let Some(first) = app.media.first().cloned() {
                        let dur = first.duration_secs.unwrap_or(10.0).max(0.1);
                        let trim_on = app.video_config.enable_trim;
                        if let Some(ref prev) = app.video_player {
                            prev.stop();
                        }
                        app.output_dims = None;
                        app.comp_generation = app.comp_generation.wrapping_add(1);
                        app.comp_frames.clear();
                        app.comp_frame_times.clear();
                        if first.kind == MediaKind::Video {
                            let engine = VideoPlayerEngine::new(
                                first.path.clone(),
                                first.width.unwrap_or(1280),
                                first.height.unwrap_or(720),
                                dur,
                                first.fps.unwrap_or(30.0),
                                first.audio_codec.is_some(),
                            );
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
                        app.preset_snapshot = Some(app.cfg_snapshot());
                        if let Some(done) = on_done {
                            done(app, cx);
                        }
                        if first.kind == MediaKind::Image {
                            app.reset_image_for_media(&first, cx);
                        }
                        // Kick off lazy waveform loading for the visible
                        // range; further chunks fetch as the view pages
                        // or playback advances (observe-hook sync).
                        app.sync_waveform_chunks(cx);
                    }
                    // No "Loaded N media files" toast: the loaded media
                    // itself appears immediately (video screen / grid).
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
        if self
            .compression_output
            .as_ref()
            .is_some_and(|o| o.saved_path.is_none())
        {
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
            (MediaKind::Image, "image") | (MediaKind::Audio, "audio") | (MediaKind::Video, "video")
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
            self.image_preset_applied_id = converted.id.clone();
            self.image_config.preset_name = converted.name.clone();
        } else {
            // Internal apply (no snapshot): the import-time snapshot
            // stays, so the reopened config reads as diverged/dirty.
            self.apply_preset_settings(&converted.settings, &converted.name);
            self.preset_applied_id = converted.id.clone();
            self.video_config.preset_name = converted.name.clone();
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
        let text_col = if tokens.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
        };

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
                            .text_color(text_col)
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
                            .label("Back")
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

impl Focusable for CompressoApp {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CompressoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        // Enforce the window minimum (780x480, set via
        // WindowOptions.window_min_size at creation): gpui-fast's
        // live-resize path can bypass AppKit's contentMinSize, and
        // programmatic frames ignore it, so clamp here on render.
        // Windowed windows only (never fullscreen/maximized).
        if matches!(
            window.window_bounds(),
            gpui_kit::WindowBounds::Windowed(_)
        ) {
            let vp = window.viewport_size();
            let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
            if (vw - self.last_viewport.0).abs() > 0.5
                || (vh - self.last_viewport.1).abs() > 0.5
            {
                self.last_viewport = (vw, vh);
                self.viewport_stable = 0;
            } else {
                self.viewport_stable = self.viewport_stable.saturating_add(1);
            }
            if vw < MIN_WINDOW_W - 0.5 || vh < MIN_WINDOW_H - 0.5 {
                if self.viewport_stable >= 3 {
                    window.resize(gpui_kit::size(
                        gpui_kit::px(vw.max(MIN_WINDOW_W)),
                        gpui_kit::px(vh.max(MIN_WINDOW_H)),
                    ));
                    self.viewport_stable = 0;
                } else if !self.clamp_scheduled {
                    // No further renders happen once a drag ends, so
                    // schedule delayed rechecks: each wake re-renders
                    // once, letting the stability counter reach the
                    // threshold only after the size settles. One
                    // outstanding timer at a time.
                    self.clamp_scheduled = true;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            this.clamp_scheduled = false;
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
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

        let main_content: AnyElement = if self.is_loading_media && self.media.is_empty() {
            div()
                .w_full()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new("app-loading-media").size(SpinnerSize::Lg))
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
        } else if self.media.len() > 1 {
            let vp = window.viewport_size();
            let vp_tuple = (f32::from(vp.width), f32::from(vp.height));
            if let Some(idx) = self.batch.selected_media_index {
                if let Some(media) = self.media.get(idx).cloned() {
                    let view_gen = self.batch.view_transition_gen;
                    let inner = if media.kind == MediaKind::Image {
                        self.render_image_screen(&media, &tokens, vp_tuple, window, cx)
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
            .on_action(cx.listener(|this, _: &CloseSettings, _w, cx| {
                this.handle_escape(cx);
            }))
            .on_action(cx.listener(|_this, _: &QuitApp, _w, cx| {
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
            .child(main_content)
            // Settings gear: home page only (no media loaded). Once a
            // video/media is open it must not overlay that screen.
            .when(self.media.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(16.0))
                        .bottom(px(16.0))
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

        if self.is_dragging_files {
            let overlay_bg = if tokens.dark {
                rgba(24, 24, 27, 0.92)
            } else {
                rgba(228, 228, 231, 0.92)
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
                                    .text_color(tokens.muted_foreground())
                                    .child(t_or("home.dropAnywhere", "Drop anywhere...")),
                            ),
                    ),
            );
        }

        root
    }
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
    crate::sys::cli_settings::load_from_disk(&host_app);
    crate::sys::watch_folders::init(&host_app);
    crate::sys::clipboard_watch::init(&host_app);
    crate::sys::cli_server::start(&host_app);

    gpui_kit::application()
        .with_assets(CompressoAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::ui::fonts::register(cx);

            cx.bind_keys([
                KeyBinding::new("cmd-,", OpenSettings, None),
                KeyBinding::new("ctrl-,", OpenSettings, None),
                KeyBinding::new("escape", CloseSettings, None),
                KeyBinding::new("cmd-q", QuitApp, None),
            ]);

            cx.set_menus(vec![Menu::new("CompressO").items(vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Quit CompressO", QuitApp),
            ])]);

            let ui_prefs = crate::core::settings::load_ui_preferences();
            let mut window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(160.0), px(80.0)),
                    size(px(1000.0), px(760.0)),
                ))),
                window_background: if ui_prefs.tinted_window {
                    WindowBackgroundAppearance::Blurred
                } else {
                    WindowBackgroundAppearance::Opaque
                },
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(14.0), px(14.0))),
                }),
                ..Default::default()
            };

            // App/window icon (dock, task switcher, Alt-Tab): the
            // embedded logo, decoded once at startup.
            window_options.icon = gpui_kit::AssetSource::load(
                &crate::ui::icons::CompressoAssets,
                "images/logo.png",
            )
            .ok()
            .flatten()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| std::sync::Arc::new(img.to_rgba8()));

            let initial_paths: Vec<PathBuf> = std::env::args()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();

            cx.activate(true);
            gpui_kit::open_window(window_options, cx, move |window, cx| {
                let view = cx.new(|cx| CompressoApp::new(initial_paths, window, cx, single_rx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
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

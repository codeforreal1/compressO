//! Native GPUI Batch Mode screen (mixed Video / Image / Audio batches).
//!
//! Matches Tauri 5.0 `PreviewBatchMedia.tsx`, `MediaConfig.tsx`,
//! `output-settings/-index.tsx`, `CustomizeMediaOnBatchActions.tsx`,
//! `PauseCompression.tsx`, and `StartCompression.tsx`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    div, px, AnimationExt, AnyElement, ClickEvent, Context, ElementId, FontWeight,
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window,
};

use super::document_ui_config::DocumentUiConfig;
use super::image_ui_config::ImageUiConfig;
use super::video_ui_config::VideoUiConfig;
use super::CompressoApp;
use crate::core::history::{append_history, HistoryEntry};
use crate::core::paths::format_bytes;
use crate::core::probe::{format_duration, MediaKind, ProbedMedia};
use crate::core::settings::{load_domain_settings, SaveLocation};
use crate::core::video_compress::{
    available_output_path, move_output_file, render_output_stem, CompressionOutput,
};
use crate::i18n::t_or;
use crate::ui::motion::{anim, spring_to, NORMAL_MS, SMOOTH_MS, SPRING_GENTLE};
use crate::ui::components::batch_progress::BatchProgress;
use crate::ui::components::compression_progress::{CompressionProgress, EncoderProgress, ease};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, RADIUS_MD};
use crate::ui::{
    Accordion, AccordionItem, Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant,
    CompressoIcon, CompressoIconName, Divider, Dropdown, DropdownItem, Image,
    ImageFit, ImageRadius, Select, SelectOption, TabItem, Tabs, Tooltip,
    TooltipPlacement,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BatchFilterTab {
    #[default]
    All,
    Videos,
    Images,
    Audio,
    Documents,
}

impl BatchFilterTab {
    pub fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Videos => "videos",
            Self::Images => "images",
            Self::Audio => "audio",
            Self::Documents => "documents",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "videos" => Self::Videos,
            "images" => Self::Images,
            "audio" => Self::Audio,
            "documents" => Self::Documents,
            _ => Self::All,
        }
    }

    pub fn matches(self, kind: MediaKind) -> bool {
        match self {
            Self::All => true,
            Self::Videos => kind == MediaKind::Video,
            Self::Images => kind == MediaKind::Image,
            Self::Audio => kind == MediaKind::Audio,
            Self::Documents => kind == MediaKind::Document,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BatchAccordionKey {
    Video,
    Image,
    Audio,
    Document,
}

/// Resolution presets for batch video compression (longer side in px).
pub fn batch_resolution_px(key: &str) -> Option<u32> {
    match key {
        "480p" => Some(854),
        "720p" => Some(1280),
        "1080p" => Some(1920),
        "2k" => Some(2560),
        "4k" => Some(3840),
        _ => None,
    }
}

#[derive(Clone)]
pub struct BatchItemState {
    pub video_config: VideoUiConfig,
    pub image_config: ImageUiConfig,
    pub document_config: DocumentUiConfig,
    pub is_config_dirty: bool,
    pub is_compressing: bool,
    /// When this item's lane started it (indeterminate minimum display:
    /// the first progress tick can arrive bundled with the start
    /// event, which would otherwise skip the indeterminate phase).
    pub started_at: Option<Instant>,
    finished_at: Option<Instant>,
    pub progress: f32,
    encoder_mode: Option<crate::core::ffmpeg::EncoderMode>,
    pub target_size_round: Option<u32>,
    pub is_completed: bool,
    pub is_failed: bool,
    pub output: Option<CompressionOutput>,
    pub clips_count: usize,
    pub missed_target_size: bool,
    pub history_id: Option<String>,
    pub replaced_original: bool,
}

// When Add more turns a single file into a batch, keep controls that only
// exist in the individual editor out of the new shared settings.
impl BatchItemState {
    pub(super) fn retain_image_edits(&mut self, shared: &mut ImageUiConfig) {
        if shared.enable_watermark || shared.enable_dimensions || shared.enable_transform {
            self.image_config = shared.clone();
            self.is_config_dirty = true;
        }
        shared.enable_watermark = false;
        shared.watermark = None;
        shared.enable_dimensions = false;
        shared.dimensions = None;
        shared.enable_transform = false;
        shared.rotate_deg = 0;
        shared.flip_h = false;
        shared.flip_v = false;
        shared.straighten = 0.0;
        shared.crop = None;
        shared.crop_aspect = None;
    }

    pub(super) fn retain_document_edits(&mut self, shared: &mut DocumentUiConfig) {
        let meta = &shared.metadata;
        if shared.should_select_pages || meta.title.is_some() || meta.author.is_some()
            || meta.subject.is_some() || meta.keywords.is_some()
        {
            self.document_config = shared.clone();
            self.is_config_dirty = true;
        }
        shared.metadata = Default::default();
        shared.should_select_pages = false;
        shared.selected_pages = None;
        shared.page_order = None;
        shared.page_rotations = None;
    }
}

impl Default for BatchItemState {
    fn default() -> Self {
        Self {
            video_config: VideoUiConfig::default(),
            image_config: ImageUiConfig::default(),
            document_config: DocumentUiConfig::default(),
            is_config_dirty: false,
            is_compressing: false,
            started_at: None,
            finished_at: None,
            progress: 0.0,
            encoder_mode: None,
            target_size_round: None,
            is_completed: false,
            is_failed: false,
            output: None,
            clips_count: 0,
            missed_target_size: false,
            history_id: None,
            replaced_original: false,
        }
    }
}

pub struct BatchState {
    pub active_tab: BatchFilterTab,
    pub selected_media_index: Option<usize>,
    pub items: HashMap<String, BatchItemState>,
    pub common_video_config: VideoUiConfig,
    pub common_audio_config: VideoUiConfig,
    pub common_image_config: ImageUiConfig,
    pub common_document_config: DocumentUiConfig,
    // A merged preview represents several sources. Keep their original order and edits for Redo.
    pub(super) merge_sources: Option<Vec<(ProbedMedia, BatchItemState)>>,
    pub batch_video_resolution: String,
    pub video_preset_id: String,
    pub audio_preset_id: String,
    pub image_preset_id: String,
    pub document_preset_id: String,
    pub video_preset_snapshot: Option<String>,
    pub audio_preset_snapshot: Option<String>,
    pub image_preset_snapshot: Option<String>,
    pub document_preset_snapshot: Option<String>,
    pub video_tab: SharedString,
    pub audio_tab: SharedString,
    pub image_tab: SharedString,
    pub document_tab: SharedString,
    pub expanded_accordion: Option<BatchAccordionKey>,
    pub is_process_completed: bool,
    progress_start: Instant,
    progress_generation: u64,
    pub is_paused: bool,
    pub is_cancelled: bool,
    pub is_saving_all: bool,
    pub all_saved: bool,
    pub last_saved_folder: Option<PathBuf>,
    /// Generation counter bumped on Batch <-> Customize-One screen transitions.
    pub view_transition_gen: u64,
    /// Generation counter bumped when switching Media Filter tabs.
    pub filter_transition_gen: u64,
    /// Persistent scroll handle for the virtualized Batch Grid (`uniform_list`).
    pub grid_scroll_handle: gpui_kit::UniformListScrollHandle,
}

impl Default for BatchState {
    fn default() -> Self {
        Self {
            active_tab: BatchFilterTab::All,
            selected_media_index: None,
            items: HashMap::new(),
            common_video_config: VideoUiConfig::default(),
            common_audio_config: VideoUiConfig::default(),
            common_image_config: ImageUiConfig::default(),
            common_document_config: DocumentUiConfig::default(),
            merge_sources: None,
            batch_video_resolution: "original".to_string(),
            video_preset_id: "standard".to_string(),
            audio_preset_id: "standard".to_string(),
            image_preset_id: "standard".to_string(),
            document_preset_id: "standard".to_string(),
            video_preset_snapshot: None,
            audio_preset_snapshot: None,
            image_preset_snapshot: None,
            document_preset_snapshot: None,
            video_tab: SharedString::from("video"),
            audio_tab: SharedString::from("audio"),
            image_tab: SharedString::from("image"),
            document_tab: SharedString::from("document"),
            expanded_accordion: None,
            is_process_completed: false,
            progress_start: Instant::now(),
            progress_generation: 0,
            is_paused: false,
            is_cancelled: false,
            is_saving_all: false,
            all_saved: false,
            last_saved_folder: None,
            view_transition_gen: 0,
            filter_transition_gen: 0,
            grid_scroll_handle: gpui_kit::UniformListScrollHandle::new(),
        }
    }
}

impl BatchState {
    /// Check actual files, even if a partial save left a stale batch summary.
    pub(super) fn has_unsaved_outputs(&self) -> bool {
        self.items.values().filter_map(|it| it.output.as_ref())
            .any(CompressoApp::compression_output_unsaved)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn present_tabs(media: &[ProbedMedia]) -> Vec<BatchFilterTab> {
        let mut tabs = Vec::new();
        if media.iter().any(|m| m.kind == MediaKind::Video) {
            tabs.push(BatchFilterTab::Videos);
        }
        if media.iter().any(|m| m.kind == MediaKind::Image) {
            tabs.push(BatchFilterTab::Images);
        }
        if media.iter().any(|m| m.kind == MediaKind::Audio) {
            tabs.push(BatchFilterTab::Audio);
        }
        if media.iter().any(|m| m.kind == MediaKind::Document) {
            tabs.push(BatchFilterTab::Documents);
        }
        tabs
    }

    /// Ensure every `ProbedMedia` has a `BatchItemState`, initialized from the
    /// current common config for its kind. Removes orphaned entries.
    pub fn sync_items(&mut self, media: &[ProbedMedia]) {
        let valid_ids: std::collections::HashSet<&str> =
            media.iter().map(|m| m.id.as_str()).collect();
        self.items.retain(|id, _| valid_ids.contains(id.as_str()));

        for m in media {
            if !self.items.contains_key(&m.id) {
                let mut item = BatchItemState::default();
                match m.kind {
                    MediaKind::Video => {
                        item.video_config = self.common_video_config.clone();
                        Self::apply_batch_resolution(
                            &mut item.video_config,
                            &self.batch_video_resolution,
                            m,
                        );
                    }
                    MediaKind::Audio => {
                        item.video_config = self.common_audio_config.clone();
                    }
                    MediaKind::Image => {
                        item.image_config = self.common_image_config.clone();
                    }
                    MediaKind::Document => {
                        item.document_config = self.common_document_config.for_source(&m.extension);
                    }
                }
                self.items.insert(m.id.clone(), item);
            }
        }

        let present = Self::present_tabs(media);
        if self.active_tab != BatchFilterTab::All && !present.contains(&self.active_tab) {
            self.active_tab = BatchFilterTab::All;
        }
    }

    fn apply_batch_resolution(cfg: &mut VideoUiConfig, res_key: &str, m: &ProbedMedia) {
        if let Some(longer) = batch_resolution_px(res_key) {
            if let (Some(w), Some(h)) = (m.width, m.height) {
                let (nw, nh) = scale_longer_side((w, h), longer);
                cfg.enable_dimensions = true;
                cfg.dimensions = Some((nw, nh));
            }
        } else {
            cfg.enable_dimensions = false;
            cfg.dimensions = None;
        }
    }

    // Audio edits common_audio_config directly. The other panels reuse the
    // single-file editors, so snapshot them before consuming any card settings.
    fn sync_panels(
        &mut self,
        media: &[ProbedMedia],
        video: &VideoUiConfig,
        image: &ImageUiConfig,
        document: &DocumentUiConfig,
    ) {
        if self.selected_media_index.is_some() || self.is_process_completed {
            return;
        }
        self.common_video_config = video.clone();
        self.common_image_config = image.clone();
        self.common_document_config = document.clone();
        self.normalize_to_non_dirty(media);
    }

    /// Propagate common batch configs to every non-customized item.
    pub fn normalize_to_non_dirty(&mut self, media: &[ProbedMedia]) {
        for m in media {
            if let Some(item) = self.items.get_mut(&m.id) {
                if item.is_config_dirty {
                    continue;
                }
                match m.kind {
                    MediaKind::Video => {
                        item.video_config = self.common_video_config.clone();
                        Self::apply_batch_resolution(
                            &mut item.video_config,
                            &self.batch_video_resolution,
                            m,
                        );
                    }
                    MediaKind::Audio => {
                        item.video_config = self.common_audio_config.clone();
                    }
                    MediaKind::Image => {
                        item.image_config = self.common_image_config.clone();
                    }
                    MediaKind::Document => {
                        item.document_config = self.common_document_config.for_source(&m.extension);
                    }
                }
            }
        }
    }

    pub fn filtered_indices(&self, media: &[ProbedMedia]) -> Vec<usize> {
        media
            .iter()
            .enumerate()
            .filter(|(_, m)| self.active_tab.matches(m.kind))
            .map(|(i, _)| i)
            .collect()
    }
}

/// Column count for the batch grid from the *available* grid width:
/// pick the count that lands card width nearest the ~340px target, so
/// cards stretch to fill the row exactly (no dead space) while staying
/// in a consistent size band at any window width.
pub(crate) fn grid_columns(avail_w: f32) -> usize {
    const TARGET_CARD_W: f32 = 340.0;
    const GAP: f32 = 16.0;
    (((avail_w + GAP) / (TARGET_CARD_W + GAP)).round() as usize).clamp(1, 8)
}

/// Live batch progress/completion updates shared between Tokio event forwarder and GPUI poll loop.
#[derive(Default)]
struct LiveBatchUpdates {
    progress: HashMap<String, f32>,
    active: HashMap<String, bool>,
    completed: HashMap<String, (bool, Option<CompressionOutput>, usize, bool)>,
    rounds: HashMap<String, u32>,
}

impl CompressoApp {
    /// Header buttons rendered on the single video/image screen when opened via
    /// Customize-One from a batch (`Reset` + `Apply`, or `Close` after completion).
    pub fn render_customize_batch_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let completed = self.batch.is_process_completed;
        let app_reset = cx.entity().clone();
        let app_apply = cx.entity().clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .when(!completed, |d| {
                d.child(
                    Button::new("batch-customize-reset")
                        .label(t_or("common.reset", "Reset"))
                        .color(ButtonColor::Danger)
                        .variant(ButtonVariant::Flat)
                        .size(ButtonSize::Xs)
                        .on_click(move |_ev, _w, cx| {
                            app_reset.update(cx, |this, cx| this.reset_customize_media(cx));
                        }),
                )
            })
            .child(
                Button::new("batch-customize-apply")
                    .label(if completed {
                        t_or("common.close", "Close")
                    } else {
                        t_or("common.apply", "Apply")
                    })
                    .variant(ButtonVariant::Flat)
                    .size(ButtonSize::Xs)
                    .on_click(move |_ev, _w, cx| {
                        app_apply.update(cx, |this, cx| this.apply_customize_media(cx));
                    }),
            )
            .into_any_element()
    }

    pub(super) fn sync_batch_common_from_live(&mut self) {
        self.batch.sync_panels(
            &self.media,
            &self.video_config,
            &self.image_config,
            &self.document_config,
        );
    }

    /// Enter Customize-One mode for `media[index]` from the batch grid.
    pub fn enter_customize_media(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(media) = self.media.get(index).cloned() else {
            return;
        };
        if self.is_compressing || self.is_loading_media {
            return;
        }
        if self.batch.items.len() != self.media.len() {
            self.batch.sync_items(&self.media);
        }
        self.sync_batch_common_from_live();
        if let Some(item) = self.batch.items.get(&media.id).cloned() {
            if self.batch.is_process_completed && item.is_failed {
                return;
            }
            // Set selected_media_index BEFORE setup_single_media_preview so
            // sync_waveform_chunks / active_single_media() see this item!
            self.batch.selected_media_index = Some(index);
            self.batch.view_transition_gen = self.batch.view_transition_gen.wrapping_add(1);
            match media.kind {
                MediaKind::Video | MediaKind::Audio => {
                    self.video_config = item.video_config.clone();
                    self.compression_output = item.output.clone();
                    self.setup_single_media_preview(&media, cx);
                }
                MediaKind::Image => {
                    self.image_config = item.image_config.clone();
                    self.compression_output = item.output.clone();
                    self.reset_image_for_media(&media, cx);
                    self.image_config = item.image_config.clone();
                    self.compression_output = item.output.clone();
                }
                MediaKind::Document => {
                    // Select the result before reset starts the background preview.
                    self.compression_output = item.output.clone();
                    self.reset_document_for_media(&media, cx);
                    self.document_config = item.document_config.clone();
                    self.document_preset_applied_id = self.batch.document_preset_id.clone();
                    self.last_history_id = item.history_id.clone();
                    self.document_target_in_mb = self.document_config.target_size_kb >= 1000.0;
                    self.document_preset_snapshot = Some(self.document_config.snapshot());
                    self.sync_document_viewer(cx);
                }
            }
        } else {
            self.batch.selected_media_index = Some(index);
        }
        cx.notify();
    }

    fn setup_single_media_preview(&mut self, media: &ProbedMedia, cx: &mut Context<Self>) {
        // One derivation for what the preview describes (source being
        // edited vs compressed output) — see `preview_source`. The
        // selected index is already set by the caller, so the descriptor
        // resolves against this item.
        let src = self.preview_source();
        let dur = src
            .as_ref()
            .map(|s| s.duration_secs)
            .unwrap_or_else(|| media.duration_secs.unwrap_or(10.0).max(0.1));
        let has_output = src.as_ref().is_some_and(|s| s.is_output);
        let src_has_audio = src
            .as_ref()
            .map(|s| s.has_audio)
            .unwrap_or_else(|| media.audio_codec.is_some());
        let play_path = src
            .as_ref()
            .map(|s| s.path.clone())
            .unwrap_or_else(|| media.path.clone());
        let trim_on = self.video_config.enable_trim;
        if let Some(ref prev) = self.video_player {
            prev.stop();
        }
        self.output_dims = None;
        if media.kind == MediaKind::Video {
            let engine = crate::core::video_player::VideoPlayerEngine::new(
                play_path,
                media.width.unwrap_or(1280),
                media.height.unwrap_or(720),
                dur,
                media.fps.unwrap_or(30.0),
                src_has_audio,
                self.preview_cap_long_side(),
            ).with_preview_format(media);
            self.source_player = Some(engine.clone());
            self.video_player = Some(engine);
            self.seek_video(0.0, cx);
        } else if media.kind == MediaKind::Audio {
            let engine = crate::core::video_player::VideoPlayerEngine::audio_only(play_path, dur);
            self.source_player = Some(engine.clone());
            self.video_player = Some(engine);
        }
        let wf_size = src
            .as_ref()
            .map(|s| s.size_bytes)
            .unwrap_or(media.size_bytes);
        let wf_stride = crate::ui::timeline::model::waveform_chunk_secs(dur, wf_size);
        let saved_segs = self.video_config.trim_segments.clone();
        self.timeline_state.update(cx, |tl, cx| {
            *tl = crate::ui::TimelineModel::new(dur);
            // Trim editing targets the source; like the single-media
            // output preview, don't show/seed source trim segments on
            // the output timeline.
            tl.show_trim_track = trim_on && !has_output;
            tl.has_audio = src_has_audio;
            tl.waveform_chunk_secs = wf_stride;
            if !has_output && !saved_segs.is_empty() {
                tl.trim_segments = saved_segs
                    .iter()
                    .enumerate()
                    .map(|(i, s)| crate::ui::timeline::model::TrimSegment {
                        id: format!("seg-{}", i + 1),
                        start: s.start.clamp(0.0, dur),
                        end: s.end.clamp(0.0, dur),
                    })
                    .filter(|s| s.end > s.start)
                    .collect();
            }
            cx.notify();
        });
        self.reset_info_state();
        self.reset_waveform_state();
        self.sync_waveform_chunks(cx);
    }

    /// Save changes from Customize-One back to the batch item and return to the batch grid.
    pub fn apply_customize_media(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.batch.selected_media_index.take() else {
            return;
        };
        if let Some(ref player) = self.video_player {
            player.stop();
        }
        self.video_player = None;
        self.source_player = None;
        self.transform_edit_mode = false;
        self.watermark_edit_mode = false;
        self.image_compare = false;

        if let Some(media) = self.media.get(idx).cloned() {
            if self.batch.is_process_completed {
                if let (Some(item), Some(out)) = (
                    self.batch.items.get_mut(&media.id),
                    self.compression_output.clone(),
                ) {
                    item.output = Some(out);
                }
                self.batch.all_saved = self
                    .batch
                    .items
                    .values()
                    .filter(|it| it.output.is_some())
                    .all(|it| it.output.as_ref().is_some_and(|o| !CompressoApp::compression_output_unsaved(o)))
                    && self.batch.items.values().any(|it| it.output.is_some());
            } else {
                let common_v = self.batch.common_video_config.clone();
                let common_a = self.batch.common_audio_config.clone();
                let common_i = self.batch.common_image_config.clone();
                let common_d = self.batch.common_document_config.for_source(&media.extension);
                let batch_res = self.batch.batch_video_resolution.clone();
                if let Some(item) = self.batch.items.get_mut(&media.id) {
                    match media.kind {
                        MediaKind::Video => {
                            item.video_config = self.video_config.clone();
                            let mut expected = common_v;
                            BatchState::apply_batch_resolution(&mut expected, &batch_res, &media);
                            item.is_config_dirty =
                                format!("{:?}", item.video_config) != format!("{:?}", expected);
                        }
                        MediaKind::Audio => {
                            item.video_config = self.video_config.clone();
                            item.is_config_dirty =
                                format!("{:?}", item.video_config) != format!("{:?}", common_a);
                        }
                        MediaKind::Image => {
                            item.image_config = self.image_config.clone();
                            item.is_config_dirty =
                                format!("{:?}", item.image_config) != format!("{:?}", common_i);
                        }
                        MediaKind::Document => {
                            item.document_config = self.document_config.clone();
                            item.is_config_dirty =
                                format!("{:?}", item.document_config) != format!("{:?}", common_d);
                        }
                    }
                }
            }
        }
        self.video_config = self.batch.common_video_config.clone();
        self.image_config = self.batch.common_image_config.clone();
        self.document_config = self.batch.common_document_config.clone();
        self.sync_document_viewer(cx);
        self.completion_overlay = None;
        self.compression_output = None;
        self.batch.view_transition_gen = self.batch.view_transition_gen.wrapping_add(1);
        cx.notify();
    }

    /// Reset the customized item back to the batch common config and return to the batch grid.
    pub fn reset_customize_media(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.batch.selected_media_index.take() else {
            return;
        };
        if let Some(ref player) = self.video_player {
            player.stop();
        }
        self.video_player = None;
        self.source_player = None;
        self.transform_edit_mode = false;
        self.watermark_edit_mode = false;

        if let Some(media) = self.media.get(idx).cloned() {
            let common_v = self.batch.common_video_config.clone();
            let common_a = self.batch.common_audio_config.clone();
            let common_i = self.batch.common_image_config.clone();
            let common_d = self.batch.common_document_config.for_source(&media.extension);
            let batch_res = self.batch.batch_video_resolution.clone();
            if let Some(item) = self.batch.items.get_mut(&media.id) {
                match media.kind {
                    MediaKind::Video => {
                        item.video_config = common_v;
                        BatchState::apply_batch_resolution(
                            &mut item.video_config,
                            &batch_res,
                            &media,
                        );
                    }
                    MediaKind::Audio => {
                        item.video_config = common_a;
                    }
                    MediaKind::Image => {
                        item.image_config = common_i;
                    }
                    MediaKind::Document => {
                        item.document_config = common_d;
                    }
                }
                item.is_config_dirty = false;
            }
        }
        self.video_config = self.batch.common_video_config.clone();
        self.image_config = self.batch.common_image_config.clone();
        self.document_config = self.batch.common_document_config.clone();
        self.sync_document_viewer(cx);
        self.completion_overlay = None;
        self.compression_output = None;
        self.batch.view_transition_gen = self.batch.view_transition_gen.wrapping_add(1);
        cx.notify();
    }

    /// Remove a single media item from the batch; if 1 item remains, hand its
    /// config/preview over to the single-media screen.
    pub fn remove_batch_media(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.is_compressing || self.batch.is_process_completed || index >= self.media.len() {
            return;
        }
        let removed = self.media.remove(index);
        self.batch.items.remove(&removed.id);
        self.batch.sync_items(&self.media);
        self.sync_batch_common_from_live();

        if self.media.len() == 1 {
            let last = self.media[0].clone();
            if let Some(item) = self.batch.items.get(&last.id).cloned() {
                match last.kind {
                    MediaKind::Video | MediaKind::Audio => {
                        self.video_config = item.video_config;
                        self.setup_single_media_preview(&last, cx);
                    }
                    MediaKind::Image => {
                        self.image_config = item.image_config.clone();
                        self.reset_image_for_media(&last, cx);
                        self.image_config = item.image_config;
                    }
                    MediaKind::Document => {
                        let cfg = item.document_config.clone();
                        self.reset_document_for_media(&last, cx);
                        self.document_config = cfg;
                        self.sync_document_viewer(cx);
                    }
                }
            }
            self.batch.selected_media_index = None;
        }
        cx.notify();
    }

    /// Apply user's starred default presets (`default_preset_ids`) to fresh
    /// batch common configs and normalize them onto all non-dirty items.
    pub fn apply_default_batch_presets(&mut self, cx: &mut Context<Self>) {
        let store = self.settings_state.read(cx).presets_store.clone();
        let vid_def = store.default_preset_ids.get("video").to_string();
        if vid_def != "standard" {
            if let Some(p) = store
                .presets
                .iter()
                .find(|p| p.id == vid_def && p.media_type == "video")
            {
                self.batch.video_preset_id = p.id.clone();
                self.video_config.apply_preset_settings(&p.settings, None);
                self.video_config.preset_name = p.name.clone();
                self.batch.common_video_config = self.video_config.clone();
            }
        }
        let img_def = store.default_preset_ids.get("image").to_string();
        if img_def != "standard" {
            if let Some(p) = store
                .presets
                .iter()
                .find(|p| p.id == img_def && p.media_type == "image")
            {
                self.batch.image_preset_id = p.id.clone();
                self.image_config.apply_preset_settings(&p.settings, None, "png");
                self.image_config.preset_name = p.name.clone();
                self.batch.common_image_config = self.image_config.clone();
            }
        }
        let aud_def = store.default_preset_ids.get("audio").to_string();
        if aud_def != "standard" {
            if let Some(p) = store
                .presets
                .iter()
                .find(|p| p.id == aud_def && p.media_type == "audio")
            {
                self.batch.audio_preset_id = p.id.clone();
                self.batch
                    .common_audio_config
                    .apply_preset_settings(&p.settings, None);
                self.batch.common_audio_config.preset_name = p.name.clone();
            }
        }
        let doc_def = store.default_preset_ids.get("document").to_string();
        if doc_def != "standard" {
            if let Some(p) = store
                .presets
                .iter()
                .find(|p| p.id == doc_def && p.media_type == "document")
            {
                self.batch.document_preset_id = p.id.clone();
                self.document_config.apply_preset_settings(&p.settings);
                self.batch.document_preset_snapshot = Some(self.document_config.snapshot());
                self.document_config.preset_name = p.name.clone();
                self.batch.common_document_config = self.document_config.clone();
            }
        }
        self.batch.normalize_to_non_dirty(&self.media);
    }

    /// Exit batch mode back to Home Dropzone.
    pub fn exit_batch_media(&mut self, cx: &mut Context<Self>) {
        if self.is_compressing {
            return;
        }
        self.request_exit_media(cx);
    }

    /// Reconfigure batch after completion (Redo button).
    pub fn redo_batch_compression(&mut self, cx: &mut Context<Self>) {
        if self.is_compressing {
            return;
        }
        if self.batch.items.values().any(|it| it.replaced_original) {
            crate::ui::toast::info(
                cx,
                t_or(
                    "compression.cannotReconfigureReplaced",
                    "Cannot reconfigure because original files were replaced.",
                ),
            );
            return;
        }
        if let Some(sources) = self.batch.merge_sources.take() {
            self.queue_document_viewer_release();
            self.media.clear();
            self.batch.items.clear();
            for (media, item) in sources {
                self.batch.items.insert(media.id.clone(), item);
                self.media.push(media);
            }
            self.document_config = self.batch.common_document_config.clone();
            if let Some(out) = self.compression_output.take() {
                out.discard_unsaved_files();
            }
            self.last_history_id = None;
        }
        self.batch.is_process_completed = false;
        self.batch.is_cancelled = false;
        self.batch.is_paused = false;
        self.batch.all_saved = false;
        self.batch.is_saving_all = false;
        self.batch.last_saved_folder = None;
        for item in self.batch.items.values_mut() {
            item.is_compressing = false;
            item.progress = 0.0;
            item.started_at = None;
            item.finished_at = None;
            item.encoder_mode = None;
            item.target_size_round = None;
            item.is_completed = false;
            item.is_failed = false;
            item.output = None;
            item.clips_count = 0;
            item.missed_target_size = false;
            item.history_id = None;
            item.replaced_original = false;
        }
        cx.notify();
    }

    /// Toggle pause-after-current for an active batch compression.
    pub fn toggle_batch_pause(&mut self, cx: &mut Context<Self>) {
        if !self.is_compressing {
            return;
        }
        if let Some(batch_id) = self.compression_batch_id.clone() {
            self.batch.is_paused = !self.batch.is_paused;
            crate::core::batch::set_batch_paused(batch_id, self.batch.is_paused);
            cx.notify();
        }
    }

    /// Start compressing every media item in the batch via `compress_media_batch`.
    pub fn start_batch_compression(&mut self, cx: &mut Context<Self>) {
        if self.is_compressing || self.is_loading_media || self.media.len() < 2 {
            return;
        }
        let mut large_count = 0usize;
        let mut max_dims = (0u32, 0u32);
        let mut max_px = 0u64;
        for m in &self.media {
            if super::is_very_large_image(m) {
                large_count += 1;
                let w = m.width.unwrap_or(0);
                let h = m.height.unwrap_or(0);
                let px_count = (w as u64) * (h as u64);
                if px_count > max_px {
                    max_px = px_count;
                    max_dims = (w, h);
                }
            }
        }
        if large_count > 0 && !super::load_domain_settings().allow_large_images {
            self.large_image_confirm = Some(super::LargeImageConfirmState {
                is_batch: true,
                count: large_count,
                max_dims,
                allow_always: false,
            });
            cx.notify();
            return;
        }
        self.start_batch_compression_confirmed(cx);
    }

    pub(crate) fn start_batch_compression_confirmed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.settings_state.read(cx).update_phase, crate::ui::settings_dialog::UpdatePhase::Restarting) {
            return;
        }
        if self.is_compressing || self.is_loading_media || self.media.len() < 2 {
            return;
        }
        if self.batch.items.len() != self.media.len() {
            self.batch.sync_items(&self.media);
        }
        self.sync_batch_common_from_live();
        let merge_requested = self.document_config.merge_pdfs && self.batch_outputs_are_pdfs();
        for m in self.media.iter().filter(|m| m.kind == MediaKind::Document) {
            let count = m.document_info.as_ref().map_or(0, |info| info.page_count);
            if count > 0
                && self.batch.items.get(&m.id).is_some_and(|item| {
                    item.document_config.should_select_pages
                        && item.document_config.selected_set(count).is_empty()
                })
            {
                crate::ui::toast::error(
                    cx,
                    t_or(
                        "documentSettings.pageSelection.selectAtLeastOne",
                        "Select at least one page.",
                    ),
                );
                return;
            }
        }
        let merge_cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.cancel_flag = Some(merge_cancel.clone());
        let batch_cancel = merge_cancel.clone();
        let merge_config = self.document_config.clone();
        self.batch.is_process_completed = false;
        self.batch.is_cancelled = false;
        self.batch.is_paused = false;
        self.batch.all_saved = false;
        self.batch.is_saving_all = false;
        self.batch.last_saved_folder = None;
        for item in self.batch.items.values_mut() {
            item.is_compressing = false;
            item.progress = 0.0;
            item.started_at = None;
            item.finished_at = None;
            item.encoder_mode = None;
            item.target_size_round = None;
            item.is_completed = false;
            item.is_failed = false;
            item.output = None;
            item.clips_count = 0;
            item.missed_target_size = false;
        }

        let batch_id = format!(
            "batch-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        self.batch.progress_start = Instant::now();
        self.batch.progress_generation = self.batch.progress_generation.wrapping_add(1);
        self.is_compressing = true;
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.compression_batch_id = Some(batch_id.clone());

        let domain = load_domain_settings();
        let media_list = self.media.clone();
        let item_map: HashMap<String, BatchItemState> = self.batch.items.clone();
        let live = Arc::new(Mutex::new(LiveBatchUpdates::default()));

        let mut eff_durs_ms: HashMap<String, f64> = HashMap::new();
        for m in &media_list {
            if matches!(m.kind, MediaKind::Video | MediaKind::Audio) {
                let cfg = item_map
                    .get(&m.id)
                    .map(|it| &it.video_config)
                    .cloned()
                    .unwrap_or_default();
                let dur_ms = cfg.progress_duration_ms(
                    m.duration_secs.unwrap_or(1.0),
                    &cfg.extension,
                );
                eff_durs_ms.insert(m.id.clone(), dur_ms);
            }
        }

        let mut encoder_status = super::encoder_status::EncoderStatus::watch(batch_id.clone());
        let live_poll = live.clone();
        let poll_id = batch_id.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(66))
                .await;
            let keep_going = this
                .update(cx, |app, cx| {
                    if !app.is_compressing || app.compression_batch_id.as_ref() != Some(&poll_id) {
                        return false;
                    }
                    let mut dirty = false;
                    if !app.is_cancelling {
                        encoder_status.poll(cx, |id, mode| {
                            if let Some(item) = app.batch.items.get_mut(&id) {
                                item.encoder_mode = Some(mode);
                                dirty = true;
                            }
                        });
                    }
                    if let Ok(mut guard) = live_poll.lock() {
                        for (id, p) in guard.progress.drain() {
                            if let Some(it) = app.batch.items.get_mut(&id).filter(|it| !it.is_completed) {
                                if !it.is_compressing {
                                    it.started_at = Some(std::time::Instant::now());
                                }
                                it.is_compressing = true;
                                it.progress = p;
                                dirty = true;
                            }
                        }
                        for (id, active) in guard.active.drain() {
                            if let Some(it) = app.batch.items.get_mut(&id).filter(|it| !it.is_completed) {
                                if active && !it.is_compressing {
                                    it.started_at = Some(std::time::Instant::now());
                                }
                                it.is_compressing = active;
                                if !active {
                                    it.started_at = None;
                                }
                                dirty = true;
                            }
                        }
                        for (id, r) in guard.rounds.drain() {
                            if let Some(it) = app.batch.items.get_mut(&id) {
                                it.target_size_round = Some(r);
                                dirty = true;
                            }
                        }
                        for (id, (ok, out, clips, missed)) in guard.completed.drain() {
                            if let Some(it) = app.batch.items.get_mut(&id) {
                                it.is_compressing = false;
                                it.started_at = None;
                                it.finished_at = Some(Instant::now());
                                it.is_completed = true;
                                it.is_failed = !ok;
                                it.progress = if ok { 100.0 } else { it.progress };
                                it.output = out;
                                it.clips_count = clips;
                                it.missed_target_size = missed;
                                dirty = true;
                            }
                        }
                    }
                    if dirty {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                let _ = crate::sys::dock::clear_dock_badge(crate::core::host::AppHandle::new());
                break;
            }
        })
        .detach();

        let live_evt = live.clone();
        // Keep the same snapshot for live results retained on cancellation and final saves.
        let file_dates: HashMap<_, _> = media_list.iter().filter_map(|media| {
            let item = item_map.get(&media.id)?;
            let strip = match media.kind {
                MediaKind::Video | MediaKind::Audio => item.video_config.strip_file_dates,
                MediaKind::Image => item.image_config.strip_file_dates,
                MediaKind::Document => item.document_config.strip_file_dates,
            };
            media.source_stamp.filter(|_| !strip).map(|dates| (media.id.clone(), dates))
        }).collect();
        let live_dates = file_dates.clone();
        let item_cfg_map = item_map.clone();
        cx.spawn(async move |this, cx| {
            let app_handle = crate::core::host::AppHandle::new();
            let mut rx = crate::core::host::subscribe_events();
            let batch_id_fwd = batch_id.clone();
            let eff_durs_fwd = eff_durs_ms.clone();
            let live_fwd = live_evt.clone();

            let forwarder = crate::core::host::spawn(async move {
                while let Ok(evt) = rx.recv().await {
                    let name = evt.name.as_str();
                    if name
                        == crate::core::domain::CustomEvents::BatchMediaCompressionProgress
                            .as_ref()
                    {
                        if let Ok(bp) = serde_json::from_value::<
                            crate::core::domain::BatchMediaCompressionProgress,
                        >(evt.payload.clone())
                        {
                            if bp.batch_id != batch_id_fwd {
                                continue;
                            }
                            if let Ok(mut g) = live_fwd.lock() {
                                match bp.media_progress {
                                    crate::core::domain::MediaCompressionProgress::Video(vp) => {
                                        let dur_ms = eff_durs_fwd
                                            .get(&vp.video_id)
                                            .copied()
                                            .unwrap_or(1000.0);
                                        let pct = ((crate::core::queue_runner::parse_duration_ms(
                                            &vp.current_duration,
                                        ) / dur_ms)
                                            .clamp(0.0, 1.0)
                                            * 100.0) as f32;
                                        g.progress.insert(vp.video_id, pct);
                                    }
                                    crate::core::domain::MediaCompressionProgress::Image(ip) => {
                                        g.active.insert(ip.image_id, true);
                                    }
                                    crate::core::domain::MediaCompressionProgress::Document(dp) => {
                                        g.progress.insert(dp.document_id, dp.progress.clamp(0.0, 100.0));
                                    }
                                }
                            }
                        }
                    } else if name
                        == crate::core::domain::CustomEvents::BatchMediaIndividualCompressionCompletion
                            .as_ref()
                    {
                        if let Ok(done) = serde_json::from_value::<
                            crate::core::domain::BatchMediaIndividualCompressionResult,
                        >(evt.payload.clone())
                        {
                            if done.batch_id != batch_id_fwd {
                                continue;
                            }
                            if let Ok(mut g) = live_fwd.lock() {
                                match done.result {
                                    crate::core::domain::MediaCompressionResult::Video(vr) => {
                                        let size = std::fs::metadata(&vr.file_path)
                                            .map(|m| m.len())
                                            .unwrap_or(0);
                                        let ext = PathBuf::from(&vr.file_path)
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .unwrap_or("mp4")
                                            .to_string();
                                        let clip_outputs: Vec<crate::core::video_compress::ClipOutput> = vr
                                            .clips
                                            .iter()
                                            .enumerate()
                                            .map(|(i, c)| crate::core::video_compress::ClipOutput {
                                                index: (i + 1) as u32,
                                                temp_path: PathBuf::from(&c.file_path),
                                                output_size_bytes: std::fs::metadata(&c.file_path)
                                                    .map(|meta| meta.len())
                                                    .unwrap_or(0),
                                                duration_secs: (c.end_seconds - c.start_seconds).max(0.0),
                                                start_seconds: c.start_seconds,
                                                end_seconds: c.end_seconds,
                                                saved_path: None,
                                            })
                                            .collect();
                                        let clips = clip_outputs.len();
                                        let total_out_size = if !clip_outputs.is_empty() {
                                            clip_outputs.iter().map(|c| c.output_size_bytes).sum()
                                        } else {
                                            size
                                        };
                                        let out = CompressionOutput {
                                            temp_path: PathBuf::from(&vr.file_path),
                                            output_size_bytes: total_out_size,
                                            extension: ext,
                                            saved_path: None,
                                            clips: clip_outputs,
                                            page_outputs: Vec::new(),
                                            target_size_not_reached: false,
                                            output_options: Vec::new(),
                                            target_size_bytes: None,
                                            original_trashed: false,
                                            file_dates: live_dates.get(&vr.video_id).copied(),
                                            preview_option: None,
                                        };
                                        g.completed
                                            .insert(vr.video_id, (true, Some(out), clips, false));
                                    }
                                    crate::core::domain::MediaCompressionResult::Image(ir) => {
                                        let size = std::fs::metadata(&ir.file_path)
                                            .map(|m| m.len())
                                            .unwrap_or(0);
                                        let ext = PathBuf::from(&ir.file_path)
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .unwrap_or("png")
                                            .to_string();
                                        let out = CompressionOutput {
                                            temp_path: PathBuf::from(&ir.file_path),
                                            output_size_bytes: size,
                                            extension: ext,
                                            saved_path: None,
                                            clips: Vec::new(),
                                            page_outputs: Vec::new(),
                                            target_size_not_reached: false,
                                            output_options: Vec::new(),
                                            target_size_bytes: None,
                                            original_trashed: false,
                                            file_dates: live_dates.get(&ir.image_id).copied(),
                                            preview_option: None,
                                        };
                                        g.completed
                                            .insert(ir.image_id, (true, Some(out), 0, false));
                                    }
                                    crate::core::domain::MediaCompressionResult::Document(dr) => {
                                        let item_cfg = item_cfg_map
                                            .get(&dr.document_id)
                                            .map(|it| it.document_config.clone())
                                            .unwrap_or_default();
                                        let target_bytes = if item_cfg.is_target_size_mode()
                                            && !item_cfg.lossless
                                        {
                                            Some((item_cfg.target_size_kb * 1000.0).round() as u64)
                                        } else {
                                            None
                                        };
                                        let mut out = super::document_screen::compression_output_from_document_result(
                                            &dr, None, target_bytes,
                                        );
                                        out.file_dates = live_dates.get(&dr.document_id).copied();
                                        let id = dr.document_id.clone();
                                        g.completed.insert(id, (true, Some(out), 0, false));
                                    }
                                }
                            }
                        }
                    } else if name == "target-size-retry" {
                        if let (Some(id), Some(pass)) = (
                            evt.payload.get("videoId").and_then(|v| v.as_str()),
                            evt.payload.get("pass").and_then(|v| v.as_u64()),
                        ) {
                            if let Ok(mut g) = live_fwd.lock() {
                                g.rounds.insert(id.to_string(), pass as u32);
                            }
                        }
                    }
                }
            });

            let (tx, rx_res) = tokio::sync::oneshot::channel();
            let app2 = app_handle.clone();
            let batch_id2 = batch_id.clone();
            let media_bg = media_list.clone();
            let items_bg = item_map.clone();
            let dom_bg = domain.clone();

            let _encode_task = crate::core::host::spawn(async move {
                let mut configs = Vec::with_capacity(media_bg.len());
                for m in &media_bg {
                    let st = items_bg.get(&m.id).cloned().unwrap_or_default();
                    match m.kind {
                        MediaKind::Video | MediaKind::Audio => {
                            let mut dc = st.video_config.to_domain_config(m, &dom_bg);
                            // Missing results mark the item failed. Keep the remaining jobs running.
                            if let Err(err) = st.video_config
                                .plan_target_size(&app2, m, &dom_bg, &mut dc)
                                .await
                            {
                                log::warn!("[batch] Could not plan target size for {}: {err}", m.id);
                                continue;
                            }
                            configs.push(crate::core::domain::MediaItemConfig {
                                video_config: Some(dc),
                                image_config: None,
                                document_config: None,
                            });
                        }
                        MediaKind::Image => {
                            let dr = crate::core::image_dynamic_range::inspect(
                                &m.path.to_string_lossy(),
                            )
                            .ok();
                            let dc = st.image_config.to_domain_config(m, dr.as_ref());
                            configs.push(crate::core::domain::MediaItemConfig {
                                video_config: None,
                                image_config: Some(dc),
                                document_config: None,
                            });
                        }
                        MediaKind::Document => {
                            let dc = st.document_config.to_domain_config(m, merge_requested);
                            configs.push(crate::core::domain::MediaItemConfig {
                                video_config: None,
                                image_config: None,
                                document_config: Some(dc),
                            });
                        }
                    }
                }
                let res = crate::core::batch::compress_media_batch(
                    app2, batch_id2, configs, batch_cancel, merge_requested,
                ).await;
                let _ = tx.send(res);
            });

            let res = rx_res
                .await
                .unwrap_or_else(|_| Err(crate::i18n::t("compression.interrupted").to_string()));
            forwarder.abort();

            // Run the CPU-heavy final merge off the GPUI event loop. A failed merge
            // must not auto-save intermediates or replace any original.
            let merged = if merge_requested {
                if let Ok(batch) = &res {
                    let paths = media_list.iter().filter_map(|m| {
                        match batch.results.get(&m.id)? {
                            crate::core::domain::MediaCompressionResult::Document(dr)
                                if dr.page_outputs.as_ref().is_none_or(Vec::is_empty) =>
                                    Some(PathBuf::from(&dr.file_path)),
                            _ => None,
                        }
                    }).collect::<Vec<_>>();
                    let count = media_list.len();
                    let id = batch_id.clone();
                    Some(cx.background_executor().spawn(async move {
                        let result = super::document_screen::merge_pdf_outputs(
                            &id, &paths, count, &merge_config, &merge_cancel,
                        );
                        // These are the compressor's intermediate files, never the inputs.
                        if let Some(cache) = crate::core::paths::app_cache_dir() {
                            let assets = cache.join("assets");
                            for path in paths {
                                if path.parent() == Some(assets.as_path()) {
                                    let _ = std::fs::remove_file(path);
                                }
                            }
                        }
                        result
                    }).await)
                } else { None }
            } else { None };
            let _ = this.update(cx, |app, cx| {
                let merged = merged.map(|result| {
                    crate::core::video_compress::CompressionOutput::unless_cancelled(result, app.is_cancelling)
                });
                app.is_compressing = false;
                app.cancel_flag = None;
                app.is_cancelling = false;
                app.cancel_confirm_pending = false;
                app.compression_batch_id = None;
                app.batch.is_paused = false;

                match res {
                    Ok(batch_result) => {
                        app.batch.is_process_completed = true;
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let domain = load_domain_settings();
                        let presets_store = app.settings_state.read(cx).presets_store.clone();
                        let mut any_unsaved = false;
                        let mut larger_skipped: usize = 0;
                        let mut clipboard_paths: Vec<PathBuf> = Vec::new();
                        if let Some(Err(err)) = &merged {
                            log::warn!("[batch] PDF merge failed: {err}");
                            app.batch.is_process_completed = false;
                            for item in app.batch.items.values_mut() {
                                item.is_compressing = false;
                                item.is_completed = false;
                                item.output = None;
                                item.progress = 0.0;
                            }
                            if !err.contains("cancel") {
                                crate::ui::toast::error(cx, t_or("compression.failed", "Something went wrong during compression."));
                            }
                            cx.notify();
                            return;
                        }
                        for m in &app.media {
                            let Some(item) = app.batch.items.get_mut(&m.id) else {
                                continue;
                            };
                            item.is_compressing = false;
                            item.finished_at.get_or_insert_with(Instant::now);
                            item.is_completed = true;
                            match batch_result.results.get(&m.id) {
                                Some(crate::core::domain::MediaCompressionResult::Video(vr)) => {
                                    let size = std::fs::metadata(&vr.file_path)
                                        .map(|meta| meta.len())
                                        .unwrap_or(0);
                                    let ext = PathBuf::from(&vr.file_path)
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .unwrap_or("mp4")
                                        .to_string();
                                    let clips: Vec<crate::core::video_compress::ClipOutput> = vr
                                        .clips
                                        .iter()
                                        .enumerate()
                                        .map(|(i, c)| crate::core::video_compress::ClipOutput {
                                            index: (i + 1) as u32,
                                            temp_path: PathBuf::from(&c.file_path),
                                            output_size_bytes: std::fs::metadata(&c.file_path)
                                                .map(|meta| meta.len())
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
                                    let missed_ts = item.video_config.mode == "targetSize"
                                        && total_out_size
                                            > (item.video_config.target_size_mb * 1_000_000.0)
                                                as u64;
                                    let mut out = CompressionOutput {
                                        temp_path: PathBuf::from(&vr.file_path),
                                        output_size_bytes: total_out_size,
                                        extension: ext,
                                        saved_path: None,
                                        clips,
                                        page_outputs: Vec::new(),
                                        target_size_not_reached: missed_ts,
                                        output_options: Vec::new(),
                                        target_size_bytes: None,
                                        original_trashed: false,
                                        file_dates: file_dates.get(&m.id).copied(),
                                        preview_option: None,
                                    };
                                    let preset_id = if m.kind == MediaKind::Audio {
                                        &app.batch.audio_preset_id
                                    } else {
                                        &app.batch.video_preset_id
                                    };
                                    let eff = crate::core::video_compress::resolve_effective_save_config(
                                        &domain,
                                        &presets_store,
                                        preset_id,
                                    );
                                    let is_larger = out.output_size_bytes > m.size_bytes;
                                    let pasted_same = eff.save_location == SaveLocation::SameFolder
                                        && crate::core::video_compress::is_in_app_data_dir(&m.path);
                                    let auto_loc_ok =
                                        eff.save_location != SaveLocation::Ask && !pasted_same;
                                    let should_auto_save =
                                        auto_loc_ok && (!is_larger || eff.save_larger_outputs);
                                    if auto_loc_ok && is_larger && !eff.save_larger_outputs {
                                        larger_skipped += 1;
                                    }
                                    if should_auto_save {
                                        let (saved, replaced) = save_single_batch_output(
                                            m,
                                            &mut out,
                                            &domain,
                                            &presets_store,
                                            preset_id,
                                            &item.video_config.preset_name,
                                            None,
                                        );
                                        if replaced {
                                            item.replaced_original = true;
                                        }
                                        if let Some(saved) = saved {
                                            app.batch.last_saved_folder =
                                                saved.parent().map(PathBuf::from);
                                            out.saved_path = Some(saved);
                                        }
                                    }
                                    if out.saved_path.is_none() {
                                        any_unsaved = true;
                                    }
                                    let hid = format!("hist-{}-{now_ms}", m.id);
                                    item.history_id = Some(hid.clone());
                                    let entry = HistoryEntry {
                                        id: hid,
                                        completed_at: now_ms,
                                        media_type: if m.kind == MediaKind::Audio {
                                            "audio".to_string()
                                        } else {
                                            "video".to_string()
                                        },
                                        source: "main".to_string(),
                                        watch_folder_name: None,
                                        group_id: None,
                                        folder_name: None,
                                        relative_dir: m.relative_dir.clone(),
                                        original_path: m.path.to_string_lossy().to_string(),
                                        original_size: Some(m.size_bytes),
                                        output_path: out
                                            .saved_path
                                            .as_ref()
                                            .map(|p| p.to_string_lossy().to_string()),
                                        output_size: Some(out.output_size_bytes),
                                        output_count: out.output_count(),
                                        preset_name: Some(item.video_config.preset_name.clone()),
                                        contract: Some(super::media_contract::media_contract(
                                            m.kind, Some(&m.extension), &item.video_config,
                                            &item.image_config, preset_id, &presets_store,
                                        )),
                                    };
                                    let _ = append_history(entry);
                                    clipboard_paths.extend(
                                        crate::core::video_compress::output_files_for_clipboard(&out),
                                    );
                                    item.clips_count = vr.clips.len();
                                    item.is_failed = false;
                                    item.progress = 100.0;
                                    item.output = Some(out);
                                }
                                Some(crate::core::domain::MediaCompressionResult::Document(dr)) => {
                                    let target_bytes = if item.document_config.is_target_size_mode()
                                        && !item.document_config.lossless
                                    {
                                        Some(
                                            (item.document_config.target_size_kb * 1000.0)
                                                .round() as u64,
                                        )
                                    } else {
                                        None
                                    };
                                    let mut out = super::document_screen::compression_output_from_document_result(
                                        &dr,
                                        Some(&m.file_name),
                                        target_bytes,
                                    );
                                    out.file_dates = file_dates.get(&m.id).copied();
                                    let preset_id = app.batch.document_preset_id.clone();
                                    let eff = crate::core::video_compress::resolve_effective_save_config(
                                        &domain,
                                        &presets_store,
                                        &preset_id,
                                    );
                                    let is_larger = out.output_size_bytes > m.size_bytes;
                                    let pasted_same = eff.save_location == SaveLocation::SameFolder
                                        && crate::core::video_compress::is_in_app_data_dir(&m.path);
                                    let auto_loc_ok =
                                        eff.save_location != SaveLocation::Ask && !pasted_same;
                                    let should_auto_save =
                                        auto_loc_ok && (!is_larger || eff.save_larger_outputs);
                                    if !merge_requested && auto_loc_ok && is_larger && !eff.save_larger_outputs {
                                        larger_skipped += 1;
                                    }
                                    if !merge_requested {
                                        if should_auto_save {
                                            let (saved, replaced) = save_single_batch_output(
                                                m,
                                                &mut out,
                                                &domain,
                                                &presets_store,
                                                &preset_id,
                                                &item.document_config.preset_name,
                                                None,
                                            );
                                            if replaced {
                                                item.replaced_original = true;
                                            }
                                            if let Some(saved) = saved {
                                                app.batch.last_saved_folder =
                                                    saved.parent().map(PathBuf::from);
                                                out.saved_path = Some(saved);
                                            }
                                        }
                                        let saved = out.page_outputs.iter().filter(|p| p.saved_path.is_some()).count();
                                        if saved > 0 && saved < out.page_outputs.len() {
                                            crate::ui::toast::error(cx, super::document_screen::partial_save_message(
                                                saved, out.page_outputs.len() - saved,
                                            ));
                                        }
                                        let hid = format!("hist-{}-{now_ms}", m.id);
                                        item.history_id = Some(hid.clone());
                                        let entry = HistoryEntry {
                                            id: hid,
                                            completed_at: now_ms,
                                            media_type: "document".to_string(),
                                            source: "main".to_string(),
                                            watch_folder_name: None,
                                            group_id: None,
                                            folder_name: None,
                                            relative_dir: m.relative_dir.clone(),
                                            original_path: m.path.to_string_lossy().to_string(),
                                            original_size: Some(m.size_bytes),
                                            output_path: out
                                                .saved_path
                                                .as_ref()
                                                .map(|p| p.to_string_lossy().to_string()),
                                            output_size: Some(out.output_size_bytes),
                                            output_count: out.output_count(),
                                            preset_name: Some(item.document_config.preset_name.clone()),
                                            contract: Some(item.document_config.history_contract(
                                                m.document_info.as_ref().map_or(0, |info| info.page_count),
                                                &preset_id,
                                                &presets_store,
                                            )),
                                        };
                                        let _ = append_history(entry);
                                        clipboard_paths.extend(
                                            crate::core::video_compress::output_files_for_clipboard(&out),
                                        );
                                    }
                                    item.is_failed = false;
                                    item.progress = 100.0;
                                    item.output = Some(out);
                                }
                                Some(crate::core::domain::MediaCompressionResult::Image(ir)) => {
                                    let size = std::fs::metadata(&ir.file_path)
                                        .map(|meta| meta.len())
                                        .unwrap_or(0);
                                    let ext = PathBuf::from(&ir.file_path)
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .unwrap_or("png")
                                        .to_string();
                                    let missed_ts = item.image_config.mode == "targetSize"
                                        && size
                                            > (item.image_config.target_size_kb * 1_000.0) as u64;
                                    let mut out = CompressionOutput {
                                        temp_path: PathBuf::from(&ir.file_path),
                                        output_size_bytes: size,
                                        extension: ext,
                                        saved_path: None,
                                        clips: Vec::new(),
                                        page_outputs: Vec::new(),
                                        target_size_not_reached: missed_ts,
                                        output_options: Vec::new(),
                                        target_size_bytes: None,
                                        original_trashed: false,
                                        file_dates: file_dates.get(&m.id).copied(),
                                        preview_option: None,
                                    };
                                    let preset_id = &app.batch.image_preset_id;
                                    let eff = crate::core::video_compress::resolve_effective_save_config(
                                        &domain,
                                        &presets_store,
                                        preset_id,
                                    );
                                    let is_larger = out.output_size_bytes > m.size_bytes;
                                    let pasted_same = eff.save_location == SaveLocation::SameFolder
                                        && crate::core::video_compress::is_in_app_data_dir(&m.path);
                                    let auto_loc_ok =
                                        eff.save_location != SaveLocation::Ask && !pasted_same;
                                    let should_auto_save =
                                        auto_loc_ok && (!is_larger || eff.save_larger_outputs);
                                    if auto_loc_ok && is_larger && !eff.save_larger_outputs {
                                        larger_skipped += 1;
                                    }
                                    if should_auto_save {
                                        let (saved, replaced) = save_single_batch_output(
                                            m,
                                            &mut out,
                                            &domain,
                                            &presets_store,
                                            preset_id,
                                            &item.image_config.preset_name,
                                            None,
                                        );
                                        if replaced {
                                            item.replaced_original = true;
                                        }
                                        if let Some(saved) = saved {
                                            app.batch.last_saved_folder =
                                                saved.parent().map(PathBuf::from);
                                            out.saved_path = Some(saved);
                                        }
                                    }
                                    if out.saved_path.is_none() {
                                        any_unsaved = true;
                                    }
                                    let hid = format!("hist-{}-{now_ms}", m.id);
                                    item.history_id = Some(hid.clone());
                                    let entry = HistoryEntry {
                                        id: hid,
                                        completed_at: now_ms,
                                        media_type: "image".to_string(),
                                        source: "main".to_string(),
                                        watch_folder_name: None,
                                        group_id: None,
                                        folder_name: None,
                                        relative_dir: m.relative_dir.clone(),
                                        original_path: m.path.to_string_lossy().to_string(),
                                        original_size: Some(m.size_bytes),
                                        output_path: out
                                            .saved_path
                                            .as_ref()
                                            .map(|p| p.to_string_lossy().to_string()),
                                        output_size: Some(out.output_size_bytes),
                                        output_count: out.output_count(),
                                        preset_name: Some(item.image_config.preset_name.clone()),
                                        contract: Some(super::media_contract::media_contract(
                                            m.kind, Some(&m.extension), &item.video_config,
                                            &item.image_config, preset_id, &presets_store,
                                        )),
                                    };
                                    let _ = append_history(entry);
                                    clipboard_paths.extend(
                                        crate::core::video_compress::output_files_for_clipboard(&out),
                                    );
                                    item.is_failed = false;
                                    item.progress = 100.0;
                                    item.output = Some(out);
                                }
                                _ => {
                                    item.is_failed = true;
                                }
                            }
                        }

                        if let Some(Ok(output)) = merged {
                            app.batch.merge_sources = Some(media_list.into_iter().map(|m| {
                                let item = item_map.get(&m.id).cloned().unwrap_or_default();
                                (m, item)
                            }).collect());
                            app.finish_pdf_merge(output, &batch_id, &domain, &presets_store, now_ms, cx);
                            if let Some(out) = &app.compression_output {
                                clipboard_paths.extend(crate::core::video_compress::output_files_for_clipboard(out));
                            }
                            app.sync_document_viewer(cx);
                        }
                        let updated_hist = crate::core::history::load_history();
                        app.settings_state.update(cx, |s, cx| {
                            s.history_entries = Arc::new(updated_hist);
                            cx.notify();
                        });
                        any_unsaved = app.batch.has_unsaved_outputs();
                        if larger_skipped > 0 {
                            let msg = if larger_skipped == 1 {
                                crate::i18n::t_fmt(
                                    "save.largerSkipped_one",
                                    "{{count}} output was larger than the original, so it wasn't saved automatically.",
                                    &[("count", "1")],
                                )
                            } else {
                                let count_s = larger_skipped.to_string();
                                crate::i18n::t_fmt(
                                    "save.largerSkipped_other",
                                    "{{count}} outputs were larger than the originals, so they weren't saved automatically.",
                                    &[("count", &count_s)],
                                )
                            };
                            crate::ui::toast::info(cx, msg);
                        }
                        if domain.copy_output_to_clipboard && domain.copy_batch_output_to_clipboard {
                            Self::copy_paths_to_clipboard(&clipboard_paths, cx, false);
                        }
                        app.batch.all_saved = !any_unsaved
                            && app.batch.items.values().any(|it| it.output.is_some());
                        if domain.play_completion_sound {
                            crate::sys::sound::play_completion_sound();
                        }
                    }
                    Err(err) => {
                        let cancelled = err.to_lowercase().contains("cancel");
                        app.batch.is_cancelled = cancelled;
                        for item in app.batch.items.values_mut() {
                            item.is_compressing = false;
                        }
                        if merge_requested {
                            for item in app.batch.items.values_mut() {
                                item.output = None;
                                item.is_completed = false;
                                item.progress = 0.;
                            }
                            app.batch.is_process_completed = false;
                            if !cancelled {
                                crate::ui::toast::error(cx, t_or("compression.failed", "Something went wrong during compression."));
                            }
                            cx.notify();
                            return;
                        }
                        if app.batch.items.values().any(|it| it.output.is_some()) {
                            app.batch.is_process_completed = true;
                            // Tauri parity (CancelCompression.tsx): media
                            // finished before the cancellation auto-save
                            // like a completed batch when the output mode
                            // doesn't ask; unfinished media has no output
                            // and is skipped. The Ok branch above never
                            // runs on cancel, so do it (and history) here.
                            let mut domain = load_domain_settings();
                            // A cancelled batch can keep its finished outputs, but must preserve its inputs.
                            domain.replace_original_files = false;
                            let presets_store = app.settings_state.read(cx).presets_store.clone();
                            let now_ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as i64)
                                .unwrap_or(0);
                            let mut any_unsaved = false;
                            let mut larger_skipped: usize = 0;
                            let mut saved_folder: Option<PathBuf> = None;
                            let mut clipboard_paths: Vec<PathBuf> = Vec::new();
                            let vid_pid = app.batch.video_preset_id.clone();
                            let img_pid = app.batch.image_preset_id.clone();
                            let aud_pid = app.batch.audio_preset_id.clone();
                            for (id, item) in app.batch.items.iter_mut() {
                                let Some(m) =
                                    app.media.iter().find(|m| &m.id == id).cloned()
                                else {
                                    continue;
                                };
                                let doc_pid = app.batch.document_preset_id.clone();
                                let (preset_id, preset_name) = match m.kind {
                                    MediaKind::Image => (
                                        img_pid.as_str(),
                                        item.image_config.preset_name.clone(),
                                    ),
                                    MediaKind::Audio => (
                                        aud_pid.as_str(),
                                        item.video_config.preset_name.clone(),
                                    ),
                                    MediaKind::Document => (
                                        doc_pid.as_str(),
                                        item.document_config.preset_name.clone(),
                                    ),
                                    _ => (
                                        vid_pid.as_str(),
                                        item.video_config.preset_name.clone(),
                                    ),
                                };
                                let Some(out) = item.output.as_mut() else {
                                    continue;
                                };
                                if out.saved_path.is_none() {
                                    let eff = crate::core::video_compress::resolve_effective_save_config(
                                        &domain,
                                        &presets_store,
                                        preset_id,
                                    );
                                    let is_larger = out.output_size_bytes > m.size_bytes;
                                    let pasted_same = eff.save_location == SaveLocation::SameFolder
                                        && crate::core::video_compress::is_in_app_data_dir(&m.path);
                                    let auto_loc_ok =
                                        eff.save_location != SaveLocation::Ask && !pasted_same;
                                    let should_auto_save =
                                        auto_loc_ok && (!is_larger || eff.save_larger_outputs);
                                    if auto_loc_ok && is_larger && !eff.save_larger_outputs {
                                        larger_skipped += 1;
                                    }
                                    if should_auto_save {
                                        let (saved, replaced) = save_single_batch_output(
                                            &m,
                                            out,
                                            &domain,
                                            &presets_store,
                                            preset_id,
                                            &preset_name,
                                            None,
                                        );
                                        if replaced {
                                            item.replaced_original = true;
                                        }
                                        if let Some(saved) = saved {
                                            saved_folder = saved.parent().map(PathBuf::from);
                                            out.saved_path = Some(saved);
                                        }
                                    }
                                }
                                if out.saved_path.is_none() {
                                    any_unsaved = true;
                                }
                                let hid = format!("hist-{}-{now_ms}", m.id);
                                item.history_id = Some(hid.clone());
                                let entry = HistoryEntry {
                                    id: hid,
                                    completed_at: now_ms,
                                    media_type: match m.kind {
                                        MediaKind::Audio => "audio".to_string(),
                                        MediaKind::Image => "image".to_string(),
                                        MediaKind::Document => "document".to_string(),
                                        _ => "video".to_string(),
                                    },
                                    source: "main".to_string(),
                                    watch_folder_name: None,
                                    group_id: None,
                                    folder_name: None,
                                    relative_dir: m.relative_dir.clone(),
                                    original_path: m.path.to_string_lossy().to_string(),
                                    original_size: Some(m.size_bytes),
                                    output_path: out
                                        .saved_path
                                        .as_ref()
                                        .map(|p| p.to_string_lossy().to_string()),
                                    output_size: Some(out.output_size_bytes),
                                    output_count: out.output_count(),
                                    preset_name: Some(preset_name),
                                    contract: Some(if m.kind == MediaKind::Document {
                                        item.document_config.history_contract(
                                            m.document_info.as_ref().map_or(0, |info| info.page_count),
                                            preset_id,
                                            &presets_store,
                                        )
                                    } else {
                                        super::media_contract::media_contract(
                                            m.kind, Some(&m.extension), &item.video_config,
                                            &item.image_config, preset_id, &presets_store,
                                        )
                                    }),
                                };
                                let _ = append_history(entry);
                                clipboard_paths.extend(
                                    crate::core::video_compress::output_files_for_clipboard(out),
                                );
                            }
                            let updated_hist = crate::core::history::load_history();
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = Arc::new(updated_hist);
                                cx.notify();
                            });
                            if larger_skipped > 0 {
                                let msg = if larger_skipped == 1 {
                                    crate::i18n::t_fmt(
                                        "save.largerSkipped_one",
                                        "{{count}} output was larger than the original, so it wasn't saved automatically.",
                                        &[("count", "1")],
                                    )
                                } else {
                                    let count_s = larger_skipped.to_string();
                                    crate::i18n::t_fmt(
                                        "save.largerSkipped_other",
                                        "{{count}} outputs were larger than the originals, so they weren't saved automatically.",
                                        &[("count", &count_s)],
                                    )
                                };
                                crate::ui::toast::info(cx, msg);
                            }
                            if domain.copy_output_to_clipboard && domain.copy_batch_output_to_clipboard {
                                Self::copy_paths_to_clipboard(&clipboard_paths, cx, false);
                            }
                            if saved_folder.is_some() {
                                app.batch.last_saved_folder = saved_folder;
                            }
                            app.batch.all_saved = !any_unsaved
                                && app.batch.items.values().any(|it| it.output.is_some());
                        } else if !cancelled {
                            crate::ui::toast::error(cx, err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Manually save all unsaved batch outputs (when SaveLocation::Ask or larger output skipped).
    pub fn save_all_batch_outputs(&mut self, cx: &mut Context<Self>) {
        if self.batch.is_saving_all || self.batch.all_saved {
            return;
        }
        let domain = load_domain_settings();
        let ask_for_pdf = self.media.iter().any(|m| {
            m.kind == MediaKind::Document
                && self
                    .batch
                    .items
                    .get(&m.id)
                    .and_then(|it| it.output.as_ref())
                    .is_some_and(CompressoApp::compression_output_unsaved)
                && crate::core::video_compress::resolve_effective_save_config(
                    &domain,
                    &self.settings_state.read(cx).presets_store,
                    &self.batch.document_preset_id,
                )
                .save_location
                    == SaveLocation::Ask
        });
        if domain.save_location == SaveLocation::Ask || ask_for_pdf {
            let prompt = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(t_or("save.chooseDirectory", "Choose folder").into()),
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(paths))) = prompt.await {
                    if let Some(dir) = paths.into_iter().next() {
                        let _ = this.update(cx, |app, cx| {
                            app.perform_batch_save(Some(dir), cx);
                        });
                    }
                }
            })
            .detach();
        } else {
            self.perform_batch_save(None, cx);
        }
    }

    fn perform_batch_save(&mut self, chosen_dir: Option<PathBuf>, cx: &mut Context<Self>) {
        let domain = load_domain_settings();
        let presets_store = self.settings_state.read(cx).presets_store.clone();
        self.batch.is_saving_all = true;
        cx.notify();
        let mut any_unsaved = false;
        let mut any_hist_updated = false;
        let vid_pid = self.batch.video_preset_id.clone();
        let img_pid = self.batch.image_preset_id.clone();
        let aud_pid = self.batch.audio_preset_id.clone();
        let doc_pid = self.batch.document_preset_id.clone();
        for m in &self.media {
            let Some(item) = self.batch.items.get_mut(&m.id) else {
                continue;
            };
            let Some(out) = item.output.as_mut() else {
                continue;
            };
            if !CompressoApp::compression_output_unsaved(out) {
                continue;
            }
            let (preset_id, preset_name) = match m.kind {
                MediaKind::Image => (img_pid.as_str(), item.image_config.preset_name.clone()),
                MediaKind::Audio => (aud_pid.as_str(), item.video_config.preset_name.clone()),
                MediaKind::Document => (doc_pid.as_str(), item.document_config.preset_name.clone()),
                _ => (vid_pid.as_str(), item.video_config.preset_name.clone()),
            };
            let (saved, replaced) = save_single_batch_output(
                m,
                out,
                &domain,
                &presets_store,
                preset_id,
                &preset_name,
                chosen_dir.as_deref(),
            );
            if replaced {
                item.replaced_original = true;
            }
            if let Some(saved) = saved {
                self.batch.last_saved_folder = saved.parent().map(PathBuf::from);
                if let Some(hid) = item.history_id.clone() {
                    crate::core::history::set_history_output(
                        hid,
                        saved.to_string_lossy().to_string(),
                        Some(out.output_size_bytes),
                    );
                    any_hist_updated = true;
                }
                out.saved_path = Some(saved);
            } else {
                any_unsaved = true;
            }
        }
        if any_hist_updated {
            let updated_hist = crate::core::history::load_history();
            self.settings_state.update(cx, |s, cx| {
                s.history_entries = Arc::new(updated_hist);
                cx.notify();
            });
        }
        self.batch.is_saving_all = false;
        self.batch.all_saved = !any_unsaved;
        if any_unsaved {
            crate::ui::toast::error(
                cx,
                t_or("save.failed", "Could not save media to the given path."),
            );
        }
        cx.notify();
    }

    /// Render the full Batch Mode screen (left card grid + right Batch Settings panel).
    pub fn render_batch_screen(
        &mut self,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.batch.items.len() != self.media.len() {
            self.batch.sync_items(&self.media);
        }
        let (vp_w, vp_h) = viewport;
        let compact_panel = vp_w < 1050.0;
        let panel_w = if compact_panel { 280.0 } else { 330.0 };
        // Available grid width inside the left panel (screen padding,
        // panel, card padding/scrollbar allowance), then auto-fit columns.
        let avail_w = (vp_w - panel_w - 88.0).max(160.0);
        let cols = grid_columns(avail_w);
        let card_w =
            ((avail_w - 16.0 * (cols.saturating_sub(1) as f32)) / cols.max(1) as f32).max(160.0);
        let _ = vp_h;
        let thumb_h = (card_w * 9.0 / 16.0).clamp(140.0, 240.0);

        let present_tabs = BatchState::present_tabs(&self.media);
        let filtered_indices = self.batch.filtered_indices(&self.media);

        let left_panel = self.render_batch_left_panel(
            tokens,
            &present_tabs,
            &filtered_indices,
            cols,
            card_w,
            thumb_h,
            window,
            cx,
        );
        let right_panel =
            self.render_batch_right_panel(tokens, &present_tabs, panel_w, window, cx);

        let view_gen = self.batch.view_transition_gen;
        let root = div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .px(px(20.0))
            .pt(px(44.0))
            .pb(px(20.0))
            .flex()
            .flex_row()
            .gap(px(16.0))
            .child(left_panel)
            .child(right_panel);
        root.with_animation(
            SharedString::from(format!("batch-screen-in-{view_gen}")),
            anim(NORMAL_MS),
            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 8.0)),
        )
        .into_any_element()
    }

    fn render_batch_left_panel(
        &self,
        tokens: &ThemeTokens,
        present_tabs: &[BatchFilterTab],
        filtered_indices: &[usize],
        cols: usize,
        card_w: f32,
        thumb_h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_ent = cx.entity().clone();
        let show_exit = !self.is_compressing && !self.is_loading_media;
        let show_filter_tabs = present_tabs.len() > 1;

        let stagger_enabled = filtered_indices.len() <= 24;
        let filter_gen = self.batch.filter_transition_gen;
        let cols_safe = cols.max(1);
        let grid_scroll_el: AnyElement = if stagger_enabled {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (row_idx, chunk) in filtered_indices.chunks(cols_safe).enumerate() {
                let mut row = div().w_full().flex().flex_row().gap(px(16.0));
                for (col_idx, &idx) in chunk.iter().enumerate() {
                    let card = self.render_batch_card(idx, card_w, thumb_h, tokens, cx);
                    let order = (row_idx * cols_safe + col_idx).min(12) as f32;
                    let delay = (order * 0.035).min(0.42);
                    let anim_card = div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(card)
                        .with_animation(
                            SharedString::from(format!("batch-card-in-{filter_gen}-{idx}")),
                            anim(SMOOTH_MS),
                            move |el, delta| {
                                let local = ((delta - delay) / (1.0 - delay)).clamp(0.0, 1.0);
                                el.opacity(local).mt(px((1.0 - local) * 10.0))
                            },
                        );
                    row = row.child(anim_card);
                }
                for _ in chunk.len()..cols_safe {
                    row = row.child(div().flex_1().min_w(px(0.0)));
                }
                rows.push(row.into_any_element());
            }
            div()
                .id("batch-grid-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .pb(px(122.))
                .children(rows)
                .into_any_element()
        } else {
            // Virtualized Batch Grid (> 24 items, Tauri parity): only builds,
            // lays out, and decodes thumbnails for the ~4-5 visible rows so
            // 191+ files stay fast with low RAM and ~0% idle CPU.
            let row_count = (filtered_indices.len() + cols_safe - 1) / cols_safe;
            let indices_rc = std::rc::Rc::new(filtered_indices.to_vec());
            let app_virt = cx.entity().clone();
            let tokens_virt = tokens.clone();
            // UniformList excludes bottom padding from its visible range. A trailing
            // spacer lets cards scroll behind the island and clear it at the end.
            gpui_kit::uniform_list("batch-grid-virtual", row_count + 1, move |range, _window, cx| {
                app_virt.update(cx, |this, cx| {
                    let mut out: Vec<AnyElement> = Vec::with_capacity(range.len());
                    for row_idx in range {
                        if row_idx == row_count {
                            out.push(div().into_any_element());
                            continue;
                        }
                        let start = row_idx * cols_safe;
                        let end = (start + cols_safe).min(indices_rc.len());
                        let mut row = div()
                            .w_full()
                            .pb(px(16.0))
                            .flex()
                            .flex_row()
                            .gap(px(16.0));
                        for &idx in &indices_rc[start..end] {
                            row = row.child(this.render_batch_card(
                                idx,
                                card_w,
                                thumb_h,
                                &tokens_virt,
                                cx,
                            ));
                        }
                        for _ in (end - start)..cols_safe {
                            row = row.child(div().flex_1().min_w(px(0.0)));
                        }
                        out.push(row.into_any_element());
                    }
                    out
                })
            })
            .flex_1()
            .min_h(px(0.0))
            .track_scroll(&self.batch.grid_scroll_handle)
            .into_any_element()
        };

        let footer = self.render_batch_footer(filtered_indices, tokens, window, cx);

        let left_card = div()
            .relative()
            .w_full()
            .h_full()
            .rounded(px(12.0))
            .border_2()
            .border_color(tokens.border())
            .flex()
            .flex_col()
            .px(px(16.0))
            .pt(px(24.0))
            // Scrollable grid area (virtualized above 24 items)
            .child(grid_scroll_el)
            .child(
                div().absolute().bottom_0().left_0().right_0()
                    .rounded_b(px(10.)).overflow_hidden()
                    .border_t_1().border_color(tokens.border())
                    .child(crate::ui::BackdropBlur::new(tokens.surface(), footer)),
            );

        // Outer wrapper so floating Filter Tabs and Exit button paint ABOVE
        // the left_card border line (never cut through by the border).
        div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .child(left_card)
            // Top-center floating Media Filter tabs (compact size, only when >1 kind)
            .when(show_filter_tabs, |d| {
                let mut tab_items = vec![TabItem::new("all", t_or("mediaConfig.all", "All"))];
                for tab in present_tabs {
                    let label = match tab {
                        BatchFilterTab::Videos => t_or("batch.label_videos", "Videos"),
                        BatchFilterTab::Images => t_or("batch.label_images", "Images"),
                        BatchFilterTab::Audio => t_or("batch.label_audio", "Audio"),
                        BatchFilterTab::Documents => t_or("batch.label_documents", "Documents"),
                        BatchFilterTab::All => continue,
                    };
                    tab_items.push(TabItem::new(tab.key(), label));
                }
                let a = app_ent.clone();
                d.child(
                    div()
                        .absolute()
                        .top(px(-14.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .rounded(px(12.0))
                                .bg(tokens.surface())
                                .child(
                                    Tabs::new("batch-filter-tabs", tab_items)
                                        .tab_height(20.0)
                                        .font_size(11.0)
                                        .selected_key(self.batch.active_tab.key())
                                        .on_change(move |key, _w, cx| {
                                            let next = BatchFilterTab::from_key(key.as_ref());
                                            a.update(cx, |this, cx| {
                                                if this.batch.active_tab != next {
                                                    this.batch.active_tab = next;
                                                    this.batch.filter_transition_gen =
                                                        this.batch.filter_transition_gen.wrapping_add(1);
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                ),
                        ),
                )
            })
            // Top-left floating Exit button (opaque surface above the border line)
            .when(show_exit, |d| {
                let a = app_ent.clone();
                d.child(
                    div()
                        .id("batch-exit-btn")
                        .absolute()
                        .left(px(14.0))
                        .top(px(-14.0))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .bg(tokens.surface())
                        .border_1()
                        .border_color(tokens.border())
                        .shadow_xs()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(tokens.default_light_hover_bg()))
                        .on_click(move |_, _, cx| {
                            a.update(cx, |this, cx| this.exit_batch_media(cx));
                        })
                        .child(
                            CompressoIcon::new(CompressoIconName::Cross)
                                .size(14.0)
                                .color(tokens.muted_foreground()),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_batch_card(
        &self,
        media_index: usize,
        card_w: f32,
        thumb_h: f32,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(media) = self.media.get(media_index) else {
            return div().into_any_element();
        };
        let item = self.batch.items.get(&media.id);
        let is_dirty = item.is_some_and(|it| it.is_config_dirty);
        let is_item_comp = self.is_compressing && item.is_some_and(|it| it.is_compressing);
        let is_done = item.is_some_and(|it| it.is_completed);
        let is_failed = item.is_some_and(|it| it.is_failed);
        let age = item.and_then(|it| it.started_at).map_or(0., |t| t.elapsed().as_secs_f32());
        let progress = item.map_or(0., |it| (it.progress / 100.).clamp(0., 1.));
        let round = item.and_then(|it| it.target_size_round);
        let clips_count = item.map(|it| it.clips_count).unwrap_or(0);
        let output = item.and_then(|it| it.output.as_ref());
        let is_successful = is_done && !is_failed && output.is_some();

        let app_ent = cx.entity().clone();
        let primary = tokens.primary();
        let reveal = if is_successful {
            item.and_then(|it| it.finished_at).map_or(1., |t| ease((t.elapsed().as_secs_f32() - 0.1) / 0.48))
        } else { 0. };
        let border_col = tokens.border();

        // Never fall back to raw original `media.path`: GPUI decodes full RGBA
        // in RAM, so a gigapixel photo would spike RAM by 10+ GB.
        let thumb_path: Option<PathBuf> = media.thumbnail_path.clone();

        let office = crate::core::ooxml::is_ooxml_extension(&media.extension);
        let thumb_el: AnyElement = if office {
            div()
                .w_full()
                .h(px(thumb_h))
                .flex()
                .items_center()
                .justify_center()
                .child(super::document_screen::office_icon(&media.extension, 52., tokens))
                .into_any_element()
        } else if let Some(tp) = thumb_path {
            let iw = media.width.unwrap_or(16).max(1) as f32;
            let ih = media.height.unwrap_or(9).max(1) as f32;
            let cover_scale = (card_w / iw).max(thumb_h / ih);
            let draw_w = (iw * cover_scale).ceil();
            let draw_h = (ih * cover_scale).ceil();
            div()
                .relative()
                .w_full()
                .h(px(thumb_h))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Image::file(tp)
                        .w(draw_w)
                        .h(draw_h)
                        .object_fit(ImageFit::Fill)
                        .radius(ImageRadius::None),
                )
                .into_any_element()
        } else {
            let fallback_icon = match media.kind {
                MediaKind::Audio => CompressoIconName::Music,
                MediaKind::Image => CompressoIconName::Image,
                MediaKind::Document => CompressoIconName::Document,
                _ => CompressoIconName::Video,
            };
            div()
                .w_full()
                .h(px(thumb_h))
                .bg(if tokens.dark {
                    rgba(39, 39, 42, 0.8)
                } else {
                    rgba(228, 228, 231, 0.7)
                })
                .flex()
                .items_center()
                .justify_center()
                .child(
                    CompressoIcon::new(fallback_icon)
                        .size(52.0)
                        .color(primary),
                )
                .into_any_element()
        };

        let show_pre_actions =
            !self.is_compressing && !self.batch.is_process_completed && !self.is_loading_media;
        let show_waiting = self.is_compressing && !is_done && !is_item_comp;
        // Loading veil only for the actively compressing item — items
        // still waiting for their lane turn show no loader, just the
        // Waiting pill below.

        let thumb_area = div()
            .relative()
            .w_full()
            .h(px(thumb_h))
            .overflow_hidden()
            .child(thumb_el)
            // Pre-compression top-right Remove (X) button & bottom-left Pencil button
            .when(show_pre_actions, |d| {
                let a_rm = app_ent.clone();
                let a_ed = app_ent.clone();
                d.child(
                    div()
                        .id(SharedString::from(format!("batch-rm-{media_index}")))
                        .absolute()
                        .top(px(8.0))
                        .right(px(8.0))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .bg(rgba(39, 39, 42, 0.8))
                        .hover(|s| s.bg(rgb(39, 39, 42)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            a_rm.update(cx, |this, cx| this.remove_batch_media(media_index, cx));
                        })
                        .child(
                            CompressoIcon::new(CompressoIconName::Cross)
                                .size(18.0)
                                .color(rgb(255, 255, 255)),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("batch-edit-{media_index}")))
                        .absolute()
                        .bottom(px(8.0))
                        .left(px(8.0))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .bg(if is_dirty {
                            primary
                        } else {
                            rgba(39, 39, 42, 0.8)
                        })
                        .hover(|s| s.bg(if is_dirty { primary } else { rgb(39, 39, 42) }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            a_ed.update(cx, |this, cx| {
                                this.enter_customize_media(media_index, cx);
                            });
                        })
                        .child(
                            CompressoIcon::new(CompressoIconName::Pencil)
                                .size(18.0)
                                .color(rgb(255, 255, 255)),
                        ),
                )
            })
            // Completed top-left action pills: Copy, Preview, Show in folder
            .when(is_successful, |d| {
                let icon_color = rgba(255, 255, 255, 0.9);
                let output_action = |action: &str| {
                    div()
                        .id(SharedString::from(format!("batch-{action}-{media_index}")))
                        .size(px(28.0))
                        .rounded_full()
                        .bg(rgba(39, 39, 42, 0.8))
                        .hover(|s| s.bg(rgb(39, 39, 42)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                };
                let copy_paths = output
                    .map(crate::core::video_compress::output_files_for_clipboard)
                    .unwrap_or_default();
                let saved_path = output.and_then(|o| o.saved_path.clone());
                let a_cmp = app_ent.clone();
                d.child(
                    div()
                        .absolute()
                        .top(px(8.0))
                        .left(px(8.0))
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            Tooltip::new(
                                SharedString::from(format!("batch-copy-tt-{media_index}")),
                                t_or("batch.copyOutput", "Copy output"),
                                output_action("copy")
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        CompressoApp::copy_paths_to_clipboard(&copy_paths, cx, true);
                                    })
                                    .child(
                                        CompressoIcon::new(CompressoIconName::Copy)
                                            .size(16.0)
                                            .color(icon_color),
                                    ),
                            )
                            .placement(TooltipPlacement::Bottom),
                        )
                        .child(
                            Tooltip::new(
                                SharedString::from(format!("batch-cmp-tt-{media_index}")),
                                t_or("batch.previewOutput", "Preview"),
                                output_action("cmp")
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        a_cmp.update(cx, |this, cx| {
                                            this.enter_customize_media(media_index, cx);
                                        });
                                    })
                                    .child(
                                        CompressoIcon::new(if media.kind == MediaKind::Video {
                                            CompressoIconName::Play
                                        } else {
                                            CompressoIconName::Compare
                                        })
                                            .size(15.0)
                                            .color(icon_color),
                                    ),
                            )
                            .placement(TooltipPlacement::Bottom),
                        )
                        .when_some(saved_path, |row, sp| {
                            row.child(
                                Tooltip::new(
                                    SharedString::from(format!("batch-dir-tt-{media_index}")),
                                    t_or("common.showInFileManager", "Show in folder"),
                                    output_action("dir")
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            let _ = crate::core::paths::reveal_in_file_manager(&sp);
                                        })
                                        .child(
                                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                                .size(15.0)
                                                .color(icon_color),
                                        ),
                                )
                                .placement(TooltipPlacement::Bottom),
                            )
                        }),
                )
            })
            // Keep the dial mounted through the result reveal, including in virtual rows.
            .when(is_item_comp || (is_successful && reveal < 1.), |d| {
                let enter = if is_successful { 1. } else { ease(age / 0.24) };
                let measured = if is_successful {
                    Some(1.)
                } else if age < 0.38 || progress <= 0. {
                    None
                } else {
                    Some(progress)
                };
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(enter * (1. - reveal))
                        .bg(rgba(6, 8, 16, 0.62))
                        .child(CompressionProgress::new(
                            format!("batch-card-progress-{}", media.id),
                            measured,
                            self.batch.progress_generation,
                            thumb_h.min(180.) * (1.05 - 0.55 * reveal),
                            primary,
                        )),
                )
                .when_some(item.and_then(|it| it.encoder_mode).filter(|_| is_item_comp), |d, mode| {
                    d.child(super::encoder_status::badge(mode))
                })
                .when_some(round.filter(|_| is_item_comp), |d, r| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(8.0))
                            .left(px(8.0))
                            .rounded_full()
                            .bg(rgba(0, 0, 0, 0.6))
                            .px(px(8.0))
                            .py(px(2.0))
                            .text_size(px(11.0))
                            .text_color(rgb(255, 255, 255))
                            .child(crate::i18n::t_fmt("targetSize.round", "{{round}}", &[("round", &r.to_string())])),
                    )
                })
            })
            // Waiting stays visually distinct from a running spinner.
            .when(show_waiting, |d| {
                let label = if self.batch.is_paused { "batch.paused" } else { "queue.status.waiting" };
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center()
                        .bg(rgba(6, 8, 16, 0.18))
                        .child(div().rounded_full().px(px(10.)).py(px(4.))
                            .bg(rgba(5, 9, 20, 0.56))
                            .text_size(px(11.)).text_color(rgb(255, 255, 255))
                            .child(crate::i18n::t(label))),
                )
            })
            // Clips count pill
            .when(clips_count > 1, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(8.0))
                        .left(px(8.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.6))
                        .px(px(8.0))
                        .py(px(2.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(255, 255, 255))
                        .child(format!("{clips_count} clips")),
                )
            });

        // Bottom 40px stats row
        let stats_row: AnyElement = if is_successful {
            let out_bytes = output.map(|o| o.output_size_bytes).unwrap_or(0);
            let pct = if media.size_bytes > 0 && out_bytes < media.size_bytes {
                ((media.size_bytes - out_bytes) as f64 * 100.0) / media.size_bytes as f64
            } else {
                0.0
            };
            div()
                .w_full()
                .h(px(40.0))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .text_color(tokens.muted_foreground())
                .child(format_bytes(media.size_bytes))
                .child(div().opacity(reveal).child(format!("→ {}", format_bytes(out_bytes))))
                .when(
                    output.is_some_and(|o| o.target_size_not_reached),
                    |d| {
                        d.child(
                            Tooltip::new(
                                SharedString::from(format!("batch-missed-ts-{media_index}")),
                                t_or(
                                    "targetSize.notReached",
                                    "Could not reach the target size",
                                ),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            )
                            .placement(TooltipPlacement::Top),
                        )
                    },
                )
                .when(pct > 0., |d| {
                    d.child(div().flex_1()).child(
                        div().opacity(reveal)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.success_flat_text())
                            .child(crate::ui::components::compression_result::savings_label(pct as f32, out_bytes)),
                    )
                })
                .into_any_element()
        } else if is_done && is_failed {
            div()
                .w_full()
                .h(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(tokens.danger())
                .child(t_or("batch.failed", "Compression failed"))
                .into_any_element()
        } else {
            // Narrow cards: shrink stat text so all four columns fit.
            let compact = card_w < 300.0;
            let mut cols_el: Vec<AnyElement> = Vec::new();
            cols_el.push(stat_col(
                t_or("batch.inputSize", "Input Size"),
                format_bytes(media.size_bytes),
                tokens,
                compact,
            ));
            cols_el.push(stat_col(
                t_or("batch.extension", "Extension"),
                media.extension.clone(),
                tokens,
                compact,
            ));
            if matches!(media.kind, MediaKind::Video | MediaKind::Audio) {
                if let Some(dur) = media.duration_secs {
                    cols_el.push(stat_col(
                        t_or("mediaInfo.duration", "Duration"),
                        format_duration(dur),
                        tokens,
                        compact,
                    ));
                }
            }
            if matches!(media.kind, MediaKind::Video | MediaKind::Image) {
                if let (Some(w), Some(h)) = (media.width, media.height) {
                    cols_el.push(stat_col(
                        t_or("batch.dimensions", "Dimensions"),
                        format!("{w} x {h}"),
                        tokens,
                        compact,
                    ));
                }
            }
            if media.kind == MediaKind::Document {
                if let Some(info) = media.document_info.as_ref() {
                    cols_el.push(stat_col(
                        t_or("documentInfo.pages", "Pages"),
                        info.page_count.to_string(),
                        tokens,
                        compact,
                    ));
                }
            }
            let mut row = div()
                .w_full()
                .h(px(40.0))
                .flex()
                .flex_row()
                .items_center()
                .overflow_hidden();
            if media.kind == MediaKind::Video {
                row = row.justify_between().gap(px(8.0));
            } else {
                row = row.gap(px(16.0));
            }
            for (i, c) in cols_el.into_iter().enumerate() {
                if i > 0 {
                    row = row.child(div().w(px(1.0)).h(px(26.0)).bg(tokens.border()));
                }
                row = row.child(c);
            }
            row.into_any_element()
        };

        let kind_icon = match media.kind {
            MediaKind::Video => CompressoIconName::Video,
            MediaKind::Image => CompressoIconName::Image,
            MediaKind::Audio => CompressoIconName::Music,
            MediaKind::Document => CompressoIconName::Document,
        };
        let a_dbl = app_ent.clone();
        div()
            .id(SharedString::from(format!("batch-card-{media_index}")))
            .flex_1()
            .min_w(px(0.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(border_col)
            .bg(tokens.surface())
            .shadow_sm()
            .overflow_hidden()
            .cursor_pointer()
            .on_click(move |ev: &ClickEvent, _, cx| {
                if ev.click_count() == 2 {
                    a_dbl.update(cx, |this, cx| this.enter_customize_media(media_index, cx));
                }
            })
            .child(thumb_area)
            .child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.foreground())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(media.file_name.clone()),
                            )
                            .child(
                                div().flex_shrink_0().child(
                                    CompressoIcon::new(kind_icon)
                                        .size(16.0)
                                        .color(tokens.muted_foreground()),
                                ),
                            ),
                    )
                    .child(div().mt(px(8.0)).child(Divider::horizontal()))
                    .child(stats_row),
            )
            .into_any_element()
    }

    fn render_batch_footer(
        &self,
        indices: &[usize],
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total = indices.len();
        let mut input = 0;
        let mut completed_input = 0;
        let mut output = 0;
        let mut succeeded = 0;
        let mut failed = 0;
        let mut progress = 0.;
        let mut last_finish = None;
        for &idx in indices {
            let media = &self.media[idx];
            input += media.size_bytes;
            let Some(item) = self.batch.items.get(&media.id) else { continue };
            if item.is_failed && item.output.is_none() { failed += 1; }
            progress += if item.is_completed { 1. } else { (item.progress / 100.).clamp(0., 1.) };
            if let Some(result) = &item.output {
                succeeded += 1;
                completed_input += media.size_bytes;
                output += result.output_size_bytes;
                last_finish = last_finish.max(item.finished_at);
            }
        }
        let mut footer = div().w_full().py(px(10.)).flex_shrink_0()
            .flex().flex_col().items_center().justify_center();

        let no_results = self.batch.is_process_completed && succeeded == 0;
        let status = if self.batch.is_process_completed && succeeded < total {
            let missing = total - succeeded;
            let cancelled = if self.batch.is_cancelled { missing - failed } else { 0 };
            let mut labels = Vec::new();
            if cancelled > 0 {
                labels.push(crate::i18n::t_fmt("queue.summary.cancelled", "{{count}} cancelled", &[("count", &cancelled.to_string())]));
            }
            if missing > cancelled {
                labels.push(crate::i18n::t_fmt("queue.summary.failed", "{{count}} failed", &[("count", &(missing - cancelled).to_string())]));
            }
            Some(labels.join(" · "))
        } else {
            None
        };
        if total > 0 && !no_results && (self.is_compressing || self.batch.is_process_completed) {
            let done = self.batch.is_process_completed || succeeded == total;
            let elapsed = if done {
                last_finish.map_or(1., |t| t.elapsed().as_secs_f32())
            } else { -1. };
            if (!done && !self.batch.is_paused) || (done && elapsed < 1.) {
                window.request_animation_frame();
            }
            let target = if done { 1. } else { (progress / total as f32).min(0.9999) };
            let key = format!("batch-meter-{}-{}", self.batch.progress_generation, self.batch.active_tab.key());
            let meter = window.use_keyed_state(ElementId::Name(key.into()), cx, |_, _| EncoderProgress::new(target));
            let progress = meter.update(cx, |meter, _| meter.sample(Instant::now(), target));
            footer = footer.child(BatchProgress {
                count: total,
                completed: succeeded,
                input: if done { completed_input } else { input },
                output,
                progress,
                time: self.batch.progress_start.elapsed().as_secs_f32(),
                elapsed,
                paused: self.batch.is_paused && !done,
                status,
            }.render(tokens, window, cx));
        } else {
            let app_ent = cx.entity().clone();
            footer = footer.gap(px(10.))
                .when_some(status, |d, label| d.child(label))
                .when(!no_results, |d| d.child(
                    Button::new("batch-add-more")
                        .label(t_or("batch.addMore", "Add more"))
                        .variant(ButtonVariant::Flat)
                        .size(ButtonSize::Sm)
                        .disabled(self.is_loading_media)
                        .start_content(CompressoIcon::new(CompressoIconName::AddMedia).size(14.).color(tokens.foreground()))
                        .on_click(move |_, _, cx| {
                            app_ent.update(cx, |this, cx| this.pick_media(cx));
                        }),
                ))
                .child(div().flex().items_center().gap(px(9.)).text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("{}  {total}", crate::i18n::t("batch.label_media")))
                    .child(div().h(px(13.)).w(px(1.)).bg(tokens.border()))
                    .child(format_bytes(input)));
        }

        // Keep the footer anchored while the bar and both gaps expand or
        // collapse together. The same spring can reverse during another import.
        let loading = self.is_loading_media;
        let pending_total = self.total_loading_media_count;
        let load_pct = if !loading {
            // The loader resets its counters before the exit animation ends.
            100.
        } else if pending_total == 0 {
            0.
        } else {
            self.media.len() as f32 * 100. / pending_total as f32
        };
        let loading_line = div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .overflow_hidden()
            .with_spring(
                "batch-loading-reveal",
                spring_to(SPRING_GENTLE, if loading { 1. } else { 0. }).from(0.),
                move |el, value| {
                    let t = value.clamp(0., 1.);
                    let size = crate::ui::ProgressSize::Sm;
                    let height = 6. + size.height_px() + 4.;
                    el.h(px(height * t)).opacity(t).when(t > 0., |el| {
                        el.child(
                            div()
                                .w(px(120.))
                                .flex_shrink_0()
                                .pt(px(6. * t))
                                .child(
                                    crate::ui::Progress::new("batch-loading-line")
                                        .size(size)
                                        .value(load_pct)
                                        .indeterminate(loading && pending_total == 0),
                                ),
                        )
                    })
                },
            );
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(loading_line)
            .child(footer)
            .into_any_element()
    }

    fn render_batch_right_panel(
        &mut self,
        tokens: &ThemeTokens,
        present_tabs: &[BatchFilterTab],
        panel_w: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_ent = cx.entity().clone();
        let disabled =
            self.is_compressing || self.batch.is_process_completed || self.is_loading_media;

        let mut sections: Vec<(BatchAccordionKey, &'static str, &'static str, CompressoIconName)> =
            Vec::new();
        let tab = self.batch.active_tab;
        if (tab == BatchFilterTab::All || tab == BatchFilterTab::Videos)
            && present_tabs.contains(&BatchFilterTab::Videos)
        {
            sections.push((
                BatchAccordionKey::Video,
                "video",
                t_or("outputSettings.video", "Video Settings"),
                CompressoIconName::Video,
            ));
        }
        if (tab == BatchFilterTab::All || tab == BatchFilterTab::Images)
            && present_tabs.contains(&BatchFilterTab::Images)
        {
            sections.push((
                BatchAccordionKey::Image,
                "image",
                t_or("outputSettings.image", "Image Settings"),
                CompressoIconName::Image,
            ));
        }
        if (tab == BatchFilterTab::All || tab == BatchFilterTab::Audio)
            && present_tabs.contains(&BatchFilterTab::Audio)
        {
            sections.push((
                BatchAccordionKey::Audio,
                "audio",
                t_or("outputSettings.audio", "Audio Settings"),
                CompressoIconName::Music,
            ));
        }
        if (tab == BatchFilterTab::All || tab == BatchFilterTab::Documents)
            && present_tabs.contains(&BatchFilterTab::Documents)
        {
            sections.push((
                BatchAccordionKey::Document,
                "document",
                t_or("outputSettings.document", "Document Settings"),
                CompressoIconName::Document,
            ));
        }

        let body_el: AnyElement = if sections.len() == 1 {
            let key = sections[0].0;
            self.render_batch_section_body(key, disabled, tokens, window, cx)
        } else {
            let mut acc = Accordion::new("batch-settings-accordion").splitted(true);
            for (key, str_key, title, icon) in sections {
                let body = self.render_batch_section_body(key, disabled, tokens, window, cx);
                acc = acc.item(AccordionItem::new(str_key, title, body).icon(icon));
            }
            acc.into_any_element()
        };

        // Bottom CTA area
        let cta_bar: AnyElement = if self.is_compressing {
            let a_pause = app_ent.clone();
            let a_cancel = app_ent.clone();
            let paused = self.batch.is_paused;
            let confirm_cancel = self.cancel_confirm_pending;
            // Tauri PauseCompression: pause/play icons stacked, crossfading
            // (150ms) inside a flat icon-only button with a tooltip.
            let pause_stack = {
                let fg_ic = tokens.foreground();
                div()
                    .id("batch-pause-icons")
                    .relative()
                    .w(px(18.0))
                    .h(px(18.0))
                    .with_animation(
                        gpui_kit::ElementId::Name(
                            if paused {
                                "batch-pause-fade-out"
                            } else {
                                "batch-pause-fade-in"
                            }
                            .into(),
                        ),
                        gpui_kit::Animation::new(std::time::Duration::from_millis(150)),
                        move |el, delta| {
                            let (pause_op, play_op) = if paused {
                                (1.0 - delta, delta)
                            } else {
                                (delta, 1.0 - delta)
                            };
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(pause_op)
                                    .child(
                                        CompressoIcon::new(CompressoIconName::Pause)
                                            .size(18.0)
                                            .color(fg_ic),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(play_op)
                                    .child(
                                        CompressoIcon::new(CompressoIconName::Play)
                                            .size(18.0)
                                            .color(fg_ic),
                                    ),
                            )
                        },
                    )
            };
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div().flex_1().min_w(px(0.0)).child(
                    Button::new("batch-cancel-btn")
                        .label(if confirm_cancel {
                            t_or("compression.confirmCancel", "Confirm Cancel")
                        } else {
                            t_or("common.cancel", "Cancel")
                        })
                        .color(ButtonColor::Danger)
                        .variant(if confirm_cancel {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .size(ButtonSize::Md)
                        .full_width()
                        .on_click(move |_ev, _w, cx| {
                            a_cancel.update(cx, |this, cx| {
                                if this.is_cancelling {
                                    return;
                                }
                                if !this.cancel_confirm_pending {
                                    this.set_cancel_confirm(true, cx);
                                } else {
                                    this.confirm_cancel_compression(cx);
                                }
                            });
                        }),
                    ),
                )
                .when(self.media.len() >= 2, |d| {
                    // Tauri-exact: 40x40 flat icon-only button (same height
                    // as Cancel) with the Button Flat/Default glass paint.
                    let glass = crate::ui::glass::glass_surface(tokens.dark);
                    let glass_hover = crate::ui::glass::glass_surface_hover(tokens.dark);
                    d.child(Tooltip::new(
                        "batch-pause-tip",
                        if paused {
                            t_or("queue.resume", "Resume")
                        } else {
                            t_or("queue.pauseAfterCurrent", "Pause after current")
                        },
                        div()
                            .id("batch-pause-btn")
                            .w(px(40.0))
                            .h(px(40.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(RADIUS_MD))
                            .bg(glass.background)
                            .border_1()
                            .border_color(glass.border)
                            .shadow(glass.shadows)
                            .cursor_pointer()
                            .hover(move |s| {
                                s.bg(glass_hover.background.clone())
                                    .border_color(glass_hover.border)
                                    .shadow(glass_hover.shadows.clone())
                            })
                            .on_click(move |_ev, _w, cx| {
                                a_pause.update(cx, |this, cx| {
                                    this.toggle_batch_pause(cx);
                                });
                            })
                            .child(pause_stack),
                    ))
                })
                .into_any_element()
        } else if self.batch.is_process_completed {
            let a_save = app_ent.clone();
            let folder = self.batch.last_saved_folder.clone();
            let save_label: SharedString = if self.batch.is_saving_all {
                t_or("save.saving", "Saving...").into()
            } else if self.batch.all_saved {
                format!("{} ✓", t_or("save.saved", "Saved")).into()
            } else {
                t_or("save.saveMedia", "Save Media").into()
            };
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div().flex_1().child(
                        Button::new("batch-save-btn")
                            .label(save_label)
                            .color(ButtonColor::Primary)
                            .variant(ButtonVariant::Solid)
                            .size(ButtonSize::Md)
                            .full_width()
                            .disabled(self.batch.all_saved || self.batch.is_saving_all)
                            .on_click(move |_ev, _w, cx| {
                                a_save.update(cx, |this, cx| this.save_all_batch_outputs(cx));
                            }),
                    ),
                )
                .when_some(folder, |d, dir| {
                    d.child(
                        div()
                            .id("batch-open-saved-folder")
                            .w(px(40.0))
                            .h(px(40.0))
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(tokens.border())
                            .bg(tokens.surface())
                            .hover(|s| s.bg(tokens.default_light_hover_bg()))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(move |_, _, _| {
                                let _ = crate::core::paths::reveal_in_file_manager(&dir);
                            })
                            .child(
                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                    .size(18.0)
                                    .color(tokens.primary()),
                            ),
                    )
                })
                .into_any_element()
        } else {
            let a_go = app_ent.clone();
            Button::new("batch-process-btn")
                .label(t_or("compression.process", "Process"))
                .color(ButtonColor::Primary)
                .variant(ButtonVariant::Solid)
                .size(ButtonSize::Md)
                .full_width()
                .disabled(self.is_loading_media)
                .on_click(move |_ev, _w, cx| {
                    a_go.update(cx, |this, cx| this.start_batch_compression(cx));
                })
                .into_any_element()
        };

        div()
            .w(px(panel_w))
            .flex_shrink_0()
            .h_full()
            .rounded(px(12.0))
            .border_2()
            .border_color(tokens.border())
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            // Header
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tokens.foreground())
                            .child(t_or("mediaConfig.batchSettings", "Batch Settings")),
                    )
                    .when(!self.is_compressing, |d| {
                        let a_export_save = app_ent.clone();
                        let a_export_copy = app_ent.clone();
                        let a_redo = app_ent.clone();
                        d.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    Dropdown::new(
                                        "batch-export-dd",
                                        Tooltip::new(
                                            "batch-export-tip",
                                            t_or(
                                                "contract.exportTooltip",
                                                "Export JSON contract",
                                            ),
                                            Button::new("batch-export-btn")
                                                .size(ButtonSize::Sm)
                                                .variant(ButtonVariant::Light)
                                                .radius(ButtonRadius::Full)
                                                .icon_only()
                                                .icon(CompressoIconName::Terminal, 18.0),
                                        ),
                                    )
                                    .items(vec![
                                        DropdownItem::new(
                                            "save",
                                            t_or("contract.saveFile", "Save contract as .json"),
                                        )
                                        .icon(CompressoIconName::Download),
                                        DropdownItem::new(
                                            "copy",
                                            t_or("contract.copy", "Copy contract JSON"),
                                        )
                                        .icon(CompressoIconName::Copy),
                                    ])
                                    .on_action(move |key, _window, cx| {
                                        let is_save = key.as_ref() == "save";
                                        let app = if is_save {
                                            a_export_save.clone()
                                        } else {
                                            a_export_copy.clone()
                                        };
                                        app.update(cx, |this, cx| {
                                            if is_save {
                                                this.save_export_contract_json(cx);
                                            } else {
                                                this.copy_export_contract_json(cx);
                                            }
                                        });
                                    }),
                                )
                                .when(self.batch.is_process_completed, |row| {
                                    let any_replaced = self
                                        .batch
                                        .items
                                        .values()
                                        .any(|it| it.replaced_original);
                                    row.child(
                                        Tooltip::new(
                                            "batch-redo-tt",
                                            if any_replaced {
                                                t_or(
                                                    "compression.cannotReconfigureReplaced",
                                                    "Cannot reconfigure because original files were replaced.",
                                                )
                                            } else {
                                                t_or("compression.reconfigure", "Reconfigure")
                                            },
                                            div()
                                                .id("batch-redo-btn")
                                                .w(px(28.0))
                                                .h(px(28.0))
                                                .rounded(px(8.0))
                                                .when(!any_replaced, |d| {
                                                    d.hover(|s| s.bg(tokens.default_light_hover_bg()))
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            a_redo.update(cx, |this, cx| {
                                                                this.redo_batch_compression(cx);
                                                            });
                                                        })
                                                })
                                                .when(any_replaced, |d| d.opacity(0.4))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    CompressoIcon::new(CompressoIconName::Redo)
                                                        .size(16.0)
                                                        .color(tokens.foreground()),
                                                ),
                                        )
                                        .placement(TooltipPlacement::Bottom),
                                    )
                                }),
                        )
                    }),
            )
            // Scrollable settings body
            .child(
                div()
                    .id("batch-settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .pr(px(2.0))
                    .child(body_el),
            )
            // Bottom CTA
            .child(cta_bar)
            .into_any_element()
    }

    fn render_batch_section_body(
        &self,
        key: BatchAccordionKey,
        disabled: bool,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match key {
            BatchAccordionKey::Video => self.render_batch_video_settings(disabled, tokens, window, cx),
            BatchAccordionKey::Image => self.render_batch_image_settings(disabled, tokens, window, cx),
            BatchAccordionKey::Audio => self.render_batch_audio_settings(disabled, tokens, window, cx),
            BatchAccordionKey::Document => self.render_batch_document_settings(disabled, tokens, window, cx),
        }
    }

    fn render_batch_preset_row(
        &self,
        media_kind: &'static str,
        select: Select,
        preset_id: &str,
        diverged: bool,
        disabled: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().min_w(px(0.0)).child(select));
        if diverged && !disabled {
            let app = cx.entity().clone();
            if preset_id != "standard" {
                let a_upd = app.clone();
                let pid = preset_id.to_string();
                row = row.child(Tooltip::new(
                    ElementId::Name(format!("batch-preset-upd-tt-{media_kind}").into()),
                    t_or("presets.updatePreset", "Update preset"),
                    Button::new(ElementId::Name(format!("batch-preset-upd-{media_kind}").into()))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Solid)
                        .color(ButtonColor::Primary)
                        .icon_only()
                        .icon(CompressoIconName::Tick, 14.0)
                        .on_click(move |_ev, _w, cx| {
                            a_upd.update(cx, |this, cx| {
                                let settings = match media_kind {
                                    "image" => this.image_config.to_preset_settings(),
                                    "document" => this.document_config.to_preset_settings(),
                                    "audio" => CompressoApp::cfg_to_audio_preset_settings(
                                        &this.batch.common_audio_config,
                                    ),
                                    _ => CompressoApp::cfg_to_preset_settings(&this.video_config),
                                };
                                this.settings_state.update(cx, |s, cx| {
                                    if let Some(p) = s
                                        .presets_store
                                        .presets
                                        .iter_mut()
                                        .find(|p| p.id == pid)
                                    {
                                        p.settings = settings;
                                        p.revision = Some(p.revision.unwrap_or(1) + 1);
                                        s.persist_presets();
                                        cx.notify();
                                    }
                                });
                                match media_kind {
                                    "image" => {
                                        this.batch.image_preset_snapshot =
                                            Some(format!("{:?}", this.image_config));
                                    }
                                    "document" => {
                                        this.batch.document_preset_snapshot =
                                            Some(this.document_config.snapshot());
                                    }
                                    "audio" => {
                                        this.batch.audio_preset_snapshot =
                                            Some(format!("{:?}", this.batch.common_audio_config));
                                    }
                                    _ => {
                                        this.batch.video_preset_snapshot =
                                            Some(format!("{:?}", this.video_config));
                                    }
                                }
                                let name = crate::core::presets::get_name_by_id(
                                    &this.settings_state.read(cx).presets_store,
                                    &pid,
                                ).unwrap_or_default();
                                crate::ui::toast::success(
                                    cx,
                                    crate::i18n::t_fmt("presets.updated", "Updated {{name}}", &[("name", &name)]),
                                );
                                cx.notify();
                            });
                        }),
                ));
            }
            let a_save = app.clone();
            row = row.child(Tooltip::new(
                ElementId::Name(format!("batch-preset-new-tt-{media_kind}").into()),
                t_or("presets.saveAsNew", "Save as New Preset"),
                Button::new(ElementId::Name(format!("batch-preset-new-{media_kind}").into()))
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .icon_only()
                    .icon(CompressoIconName::Plus, 14.0)
                    .on_click(move |_ev, window, cx| {
                        a_save.update(cx, |this, cx| this.open_save_preset(media_kind, window, cx));
                    }),
            ));
            let a_rev = app;
            let pid_rev = preset_id.to_string();
            row = row.child(Tooltip::new(
                ElementId::Name(format!("batch-preset-rev-tt-{media_kind}").into()),
                t_or("presets.revert", "Revert changes"),
                Button::new(ElementId::Name(format!("batch-preset-rev-{media_kind}").into()))
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Redo, 14.0)
                    .on_click(move |_ev, _w, cx| {
                        a_rev.update(cx, |this, cx| {
                            let store = this.settings_state.read(cx).presets_store.clone();
                            match media_kind {
                                "image" => {
                                    if pid_rev == "standard" {
                                        this.image_config = ImageUiConfig::default();
                                    } else if let Some(p) =
                                        store.presets.iter().find(|p| p.id == pid_rev)
                                    {
                                        this.image_config
                                            .apply_preset_settings(&p.settings, None, "");
                                        this.image_config.preset_name = p.name.clone();
                                    }
                                    this.batch.image_preset_snapshot =
                                        Some(format!("{:?}", this.image_config));
                                    this.sync_batch_common_from_live();
                                }
                                "document" => {
                                    if pid_rev == "standard" {
                                        this.document_config = DocumentUiConfig::default();
                                    } else if let Some(p) =
                                        store.presets.iter().find(|p| p.id == pid_rev)
                                    {
                                        this.document_config
                                            .apply_preset_settings(&p.settings);
                                        this.document_config.preset_name = p.name.clone();
                                    }
                                    this.batch.document_preset_snapshot =
                                        Some(this.document_config.snapshot());
                                    this.sync_batch_common_from_live();
                                }
                                "audio" => {
                                    if pid_rev == "standard" {
                                        this.batch.common_audio_config = VideoUiConfig::default();
                                    } else if let Some(p) =
                                        store.presets.iter().find(|p| p.id == pid_rev)
                                    {
                                        this.batch
                                            .common_audio_config
                                            .apply_preset_settings(&p.settings, None);
                                        this.batch.common_audio_config.preset_name = p.name.clone();
                                    }
                                    this.batch.audio_preset_snapshot =
                                        Some(format!("{:?}", this.batch.common_audio_config));
                                    this.batch.normalize_to_non_dirty(&this.media);
                                }
                                _ => {
                                    this.batch.batch_video_resolution = "original".to_string();
                                    if pid_rev == "standard" {
                                        this.video_config = VideoUiConfig::default();
                                    } else if let Some(p) =
                                        store.presets.iter().find(|p| p.id == pid_rev)
                                    {
                                        this.video_config
                                            .apply_preset_settings(&p.settings, None);
                                        this.video_config.preset_name = p.name.clone();
                                    }
                                    this.batch.video_preset_snapshot =
                                        Some(format!("{:?}", this.video_config));
                                    this.sync_batch_common_from_live();
                                }
                            }
                            cx.notify();
                        });
                    }),
            ));
        }
        let _ = tokens;
        row.into_any_element()
    }

    fn render_batch_video_settings(
        &self,
        disabled: bool,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(rep_media) = self.media.iter().find(|m| m.kind == MediaKind::Video) else {
            return div().into_any_element();
        };
        let app_ent = cx.entity().clone();
        let cfg = &self.video_config;
        let is_audio_out = cfg.is_audio_output();
        let active_tab = self.batch.video_tab.clone();

        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new(
                "standard",
                t_or("presets.standard", "Standard"),
            )];
            for p in self
                .settings_state
                .read(cx)
                .presets_store
                .presets
                .iter()
                .filter(|p| p.media_type == "video")
            {
                opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
            }
            opts
        };
        let vid_baseline = self
            .batch
            .video_preset_snapshot
            .as_deref()
            .unwrap_or("");
        let vid_cur = format!("{:?}", self.video_config);
        let vid_diverged = if vid_baseline.is_empty() {
            vid_cur != format!("{:?}", VideoUiConfig::default())
        } else {
            vid_cur != vid_baseline
        };

        let a_preset = app_ent.clone();
        let a_tab = app_ent.clone();
        let tab_body: AnyElement = match active_tab.as_ref() {
            "audio" => self.render_video_audio_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx),
            "others" => self.render_video_others_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx),
            _ => self.render_video_main_tab(cfg, rep_media, is_audio_out, tokens, app_ent.clone(), window, cx),
        };

        let preset_select = Select::new("batch-vid-preset", preset_options)
            .trigger_prefix(t_or("presets.label", "Preset:"))
            .selected_value(self.batch.video_preset_id.clone())
            .disabled(disabled)
            .on_change(move |val, _w, cx| {
                a_preset.update(cx, |this, cx| {
                    this.batch.video_preset_id = val.to_string();
                    this.batch.batch_video_resolution = "original".to_string();
                    if val.as_ref() == "standard" {
                        this.video_config = VideoUiConfig::default();
                    } else if let Some(preset) = this
                        .settings_state
                        .read(cx)
                        .presets_store
                        .presets
                        .iter()
                        .find(|p| p.id == val.as_ref())
                        .cloned()
                    {
                        this.video_config.apply_preset_settings(&preset.settings, None);
                        this.video_config.preset_name = preset.name;
                    }
                    this.batch.video_preset_snapshot = Some(format!("{:?}", this.video_config));
                    this.sync_batch_common_from_live();
                    cx.notify();
                });
            });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_batch_preset_row(
                "video",
                preset_select,
                &self.batch.video_preset_id,
                vid_diverged,
                disabled,
                tokens,
                cx,
            ))
            .child(
                Tabs::new(
                    "batch-vid-tabs",
                    vec![
                        TabItem::new("video", t_or("outputSettings.tabs.video", "Video")),
                        TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(active_tab)
                .on_change(move |k, _w, cx| {
                    a_tab.update(cx, |this, cx| {
                        this.batch.video_tab = k;
                        cx.notify();
                    });
                }),
            )
            .child(tab_body)
            .into_any_element()
    }

    fn render_batch_image_settings(
        &self,
        disabled: bool,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(rep_media) = self.media.iter().find(|m| m.kind == MediaKind::Image) else {
            return div().into_any_element();
        };
        let app_ent = cx.entity().clone();
        let cfg = &self.image_config;
        let active_tab = self.batch.image_tab.clone();

        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new(
                "standard",
                t_or("presets.standard", "Standard"),
            )];
            for p in self
                .settings_state
                .read(cx)
                .presets_store
                .presets
                .iter()
                .filter(|p| p.media_type == "image")
            {
                opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
            }
            opts
        };
        let img_baseline = self
            .batch
            .image_preset_snapshot
            .as_deref()
            .unwrap_or("");
        let img_cur = format!("{:?}", self.image_config);
        let img_diverged = if img_baseline.is_empty() {
            img_cur != format!("{:?}", ImageUiConfig::default())
        } else {
            img_cur != img_baseline
        };

        let a_preset = app_ent.clone();
        let a_tab = app_ent.clone();
        let tab_body: AnyElement = if active_tab.as_ref() == "others" {
            self.render_image_others_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx)
        } else {
            self.render_image_main_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx)
        };

        let preset_select = Select::new("batch-img-preset", preset_options)
            .trigger_prefix(t_or("presets.label", "Preset:"))
            .selected_value(self.batch.image_preset_id.clone())
            .disabled(disabled)
            .on_change(move |val, _w, cx| {
                a_preset.update(cx, |this, cx| {
                    this.batch.image_preset_id = val.to_string();
                    if val.as_ref() == "standard" {
                        this.image_config = ImageUiConfig::default();
                    } else if let Some(preset) = this
                        .settings_state
                        .read(cx)
                        .presets_store
                        .presets
                        .iter()
                        .find(|p| p.id == val.as_ref())
                        .cloned()
                    {
                        this.image_config.apply_preset_settings(&preset.settings, None, "");
                        this.image_config.preset_name = preset.name;
                    }
                    this.batch.image_preset_snapshot = Some(format!("{:?}", this.image_config));
                    this.sync_batch_common_from_live();
                    cx.notify();
                });
            });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_batch_preset_row(
                "image",
                preset_select,
                &self.batch.image_preset_id,
                img_diverged,
                disabled,
                tokens,
                cx,
            ))
            .child(
                Tabs::new(
                    "batch-img-tabs",
                    vec![
                        TabItem::new("image", t_or("outputSettings.tabs.image", "Image")),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(active_tab)
                .on_change(move |k, _w, cx| {
                    a_tab.update(cx, |this, cx| {
                        this.batch.image_tab = k;
                        cx.notify();
                    });
                }),
            )
            .child(tab_body)
            .into_any_element()
    }

    fn render_batch_document_settings(
        &self,
        disabled: bool,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Prefer a PDF to expose bookmark controls in mixed batches.
        let Some(rep_media) = self.media.iter()
            .filter(|m| m.kind == MediaKind::Document)
            .max_by_key(|m| m.extension.eq_ignore_ascii_case("pdf")) else {
            return div().into_any_element();
        };
        let app_ent = cx.entity().clone();
        let cfg = &self.document_config;
        let active_tab = self.batch.document_tab.clone();
        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new(
                "standard",
                t_or("presets.standard", "Standard"),
            )];
            for p in self
                .settings_state
                .read(cx)
                .presets_store
                .presets
                .iter()
                .filter(|p| p.media_type == "document")
            {
                opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
            }
            opts
        };
        let doc_baseline = self
            .batch
            .document_preset_snapshot
            .as_deref()
            .unwrap_or("");
        let doc_cur = self.document_config.snapshot();
        let doc_diverged = if doc_baseline.is_empty() {
            doc_cur != DocumentUiConfig::default().snapshot()
        } else {
            doc_cur != doc_baseline
        };
        let a_preset = app_ent.clone();
        let a_tab = app_ent.clone();
        let tab_body = self.render_document_settings_body(
            active_tab.as_ref(),
            cfg,
            rep_media,
            tokens,
            &app_ent,
            window,
            cx,
        );
        let preset_select = Select::new("batch-doc-preset", preset_options)
            .trigger_prefix(t_or("presets.label", "Preset:"))
            .selected_value(self.batch.document_preset_id.clone())
            .disabled(disabled)
            .on_change(move |val, _w, cx| {
                a_preset.update(cx, |this, cx| {
                    this.batch.document_preset_id = val.to_string();
                    if val.as_ref() == "standard" {
                        this.document_config = DocumentUiConfig::default();
                    } else if let Some(preset) = this
                        .settings_state
                        .read(cx)
                        .presets_store
                        .presets
                        .iter()
                        .find(|p| p.id == val.as_ref())
                        .cloned()
                    {
                        this.document_config.apply_preset_settings(&preset.settings);
                        this.document_config.preset_name = preset.name;
                    }
                    this.batch.document_preset_snapshot =
                        Some(this.document_config.snapshot());
                    this.sync_batch_common_from_live();
                    cx.notify();
                });
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_batch_preset_row(
                "document",
                preset_select,
                &self.batch.document_preset_id,
                doc_diverged,
                disabled,
                tokens,
                cx,
            ))
            .child(
                Tabs::new(
                    "batch-doc-tabs",
                    vec![
                        TabItem::new(
                            "document",
                            t_or("outputSettings.tabs.document", "Document"),
                        ),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(active_tab)
                .on_change(move |k, _w, cx| {
                    a_tab.update(cx, |this, cx| {
                        this.batch.document_tab = k;
                        cx.notify();
                    });
                }),
            )
            .child(tab_body)
            .into_any_element()
    }

    fn render_batch_audio_settings(
        &self,
        disabled: bool,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(rep_media) = self.media.iter().find(|m| m.kind == MediaKind::Audio) else {
            return div().into_any_element();
        };
        let app_ent = cx.entity().clone();
        let cfg = &self.batch.common_audio_config;
        let active_tab = self.batch.audio_tab.clone();

        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new(
                "standard",
                t_or("presets.standard", "Standard"),
            )];
            for p in self
                .settings_state
                .read(cx)
                .presets_store
                .presets
                .iter()
                .filter(|p| p.media_type == "audio")
            {
                opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
            }
            opts
        };
        let aud_baseline = self
            .batch
            .audio_preset_snapshot
            .as_deref()
            .unwrap_or("");
        let aud_cur = format!("{:?}", self.batch.common_audio_config);
        let aud_diverged = if aud_baseline.is_empty() {
            aud_cur != format!("{:?}", VideoUiConfig::default())
        } else {
            aud_cur != aud_baseline
        };

        let a_preset = app_ent.clone();
        let a_tab = app_ent.clone();
        let tab_body: AnyElement = if active_tab.as_ref() == "others" {
            self.render_video_others_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx)
        } else {
            self.render_audio_file_tab(cfg, rep_media, tokens, app_ent.clone(), window, cx)
        };

        let preset_select = Select::new("batch-aud-preset", preset_options)
            .trigger_prefix(t_or("presets.label", "Preset:"))
            .selected_value(self.batch.audio_preset_id.clone())
            .disabled(disabled)
            .on_change(move |val, _w, cx| {
                a_preset.update(cx, |this, cx| {
                    this.batch.audio_preset_id = val.to_string();
                    if val.as_ref() == "standard" {
                        this.batch.common_audio_config = VideoUiConfig::default();
                    } else if let Some(preset) = this
                        .settings_state
                        .read(cx)
                        .presets_store
                        .presets
                        .iter()
                        .find(|p| p.id == val.as_ref())
                        .cloned()
                    {
                        this.batch
                            .common_audio_config
                            .apply_preset_settings(&preset.settings, None);
                        this.batch.common_audio_config.preset_name = preset.name;
                    }
                    this.batch.audio_preset_snapshot =
                        Some(format!("{:?}", this.batch.common_audio_config));
                    this.batch.normalize_to_non_dirty(&this.media);
                    cx.notify();
                });
            });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_batch_preset_row(
                "audio",
                preset_select,
                &self.batch.audio_preset_id,
                aud_diverged,
                disabled,
                tokens,
                cx,
            ))
            .child(
                Tabs::new(
                    "batch-aud-tabs",
                    vec![
                        TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(active_tab)
                .on_change(move |k, _w, cx| {
                    a_tab.update(cx, |this, cx| {
                        this.batch.audio_tab = k;
                        cx.notify();
                    });
                }),
            )
            .child(tab_body)
            .into_any_element()
    }
}

fn scale_longer_side((w, h): (u32, u32), longer: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (longer, longer);
    }
    let even = |n: u32| (n.max(2) / 2) * 2;
    if w >= h {
        let nh = ((h as f64) * (longer as f64) / (w as f64)).round() as u32;
        (even(longer), even(nh))
    } else {
        let nw = ((w as f64) * (longer as f64) / (h as f64)).round() as u32;
        (even(nw), even(longer))
    }
}


fn stat_col(
    label: impl Into<SharedString>,
    value: String,
    tokens: &ThemeTokens,
    compact: bool,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(
            div()
                .text_size(if compact { px(10.0) } else { px(11.0) })
                .text_color(rgb(113, 113, 122))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label.into()),
        )
        .child(
            div()
                .text_size(if compact { px(11.0) } else { px(12.0) })
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.foreground())
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(value),
        )
        .into_any_element()
}

fn save_single_batch_output(
    media: &ProbedMedia,
    out: &mut CompressionOutput,
    domain: &crate::core::settings::DomainSettings,
    presets_store: &crate::core::presets::PresetsStoreData,
    preset_id: &str,
    preset_name: &str,
    chosen_dir: Option<&std::path::Path>,
) -> (Option<PathBuf>, bool) {
    let eff = crate::core::video_compress::resolve_effective_save_config(
        domain,
        presets_store,
        preset_id,
    );
    let Some(base_dir) = (if let Some(d) = chosen_dir {
        Some(d.to_path_buf())
    } else {
        match eff.save_location {
            SaveLocation::FixedFolder => eff
                .save_folder
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.is_dir()),
            _ => media.path.parent().map(PathBuf::from),
        }
    }) else {
        return (None, false);
    };
    let mirror_rel = domain.preserve_folder_structure
        && (chosen_dir.is_some() || eff.save_location == SaveLocation::FixedFolder);
    let target_dir = if mirror_rel {
        if let Some(rel) = &media.relative_dir {
            let joined = base_dir.join(rel);
            let _ = std::fs::create_dir_all(&joined);
            joined
        } else {
            base_dir
        }
    } else {
        base_dir
    };
    let stem = render_output_stem(&media.path, &eff.file_name_template, preset_name);
    if !out.page_outputs.is_empty() {
        let (saved, failed, first, _) = super::document_screen::save_document_pages_to_dir(
            out,
            &target_dir,
            &eff.file_name_template,
            preset_name,
        );
        if failed == 0 && saved > 0 {
            out.finish_group(media.trash_source(eff.replace_original));
            return (first, out.original_trashed);
        }
        return (None, false);
    }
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
            let dest = available_output_path(&target_dir, &clip_stem, &out.extension);
            if move_output_file(&clip.temp_path, &dest, out.file_dates).is_ok() {
                if first_saved.is_none() {
                    first_saved = Some(dest.clone());
                }
                clip.saved_path = Some(dest);
            }
        }
        if out.clips.iter().all(|c| c.saved_path.is_some()) {
            out.finish_group(media.trash_source(eff.replace_original));
            (first_saved, out.original_trashed)
        } else {
            (None, false)
        }
    } else {
        let replace_orig = media.trash_source(eff.replace_original);
        let dest = if replace_orig.is_some()
            && target_dir == media.path.parent().unwrap_or_else(|| std::path::Path::new(""))
            && media.path.file_stem().and_then(|s| s.to_str()) == Some(stem.as_str())
            && media
                .path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case(&out.extension))
                .unwrap_or(false)
        {
            media.path.clone()
        } else {
            available_output_path(&target_dir, &stem, &out.extension)
        };
        if let Ok(trashed) = crate::core::video_compress::move_output_file_with_replace(
            &out.temp_path,
            &dest,
            replace_orig,
            out.file_dates,
        ) {
            out.original_trashed = trashed;
            (Some(dest), trashed)
        } else {
            (None, false)
        }
    }
}

#[cfg(test)]
mod compression_regression {
    use super::*;

    #[test]
    fn expanding_a_single_file_keeps_edits_on_the_original_card() {
        let mut card = BatchItemState::default();
        let mut image = ImageUiConfig {
            enable_dimensions: true,
            dimensions: Some((640, 480)),
            enable_transform: true,
            rotate_deg: 90,
            ..Default::default()
        };
        card.retain_image_edits(&mut image);
        assert!(card.is_config_dirty);
        assert_eq!(card.image_config.dimensions, Some((640, 480)));
        assert_eq!(card.image_config.rotate_deg, 90);
        assert!(!image.enable_dimensions && !image.enable_transform);
        assert_eq!(image.dimensions, None);
        assert_eq!(image.rotate_deg, 0);

        let mut card = BatchItemState::default();
        let mut document = DocumentUiConfig {
            should_select_pages: true,
            selected_pages: Some(vec![2]),
            strip_file_dates: false,
            ..Default::default()
        };
        document.metadata.title = Some("Only this PDF".into());
        card.retain_document_edits(&mut document);
        assert!(card.is_config_dirty);
        assert_eq!(card.document_config.selected_pages, Some(vec![2]));
        assert_eq!(card.document_config.metadata.title.as_deref(), Some("Only this PDF"));
        assert!(document.metadata.title.is_none() && document.selected_pages.is_none());
        assert!(!document.should_select_pages && !document.strip_file_dates);
    }

    #[test]
    fn mixed_batch_uses_final_panel_edits_and_preserves_customized_cards() {
        let media = ["a.wav", "a.png", "a.pdf", "custom.png", "custom.pdf", "custom.wav"]
            .map(|id| {
                let mut media = ProbedMedia::output_stub(id.into(), 0, MediaKind::Video);
                media.id = id.into();
                media
            });
        let mut batch = BatchState::default();
        batch.sync_items(&media);
        for m in &media[3..] {
            batch.items.get_mut(&m.id).unwrap().is_config_dirty = true;
        }
        batch.common_audio_config.enable_speed = true;
        batch.common_audio_config.speed = 2.02;
        batch.common_audio_config.keep_metadata = true;
        batch.common_audio_config.strip_file_dates = false;
        let mut image = ImageUiConfig {
            lossless: true,
            strip_metadata: false,
            strip_file_dates: false,
            ..Default::default()
        };
        let mut document = DocumentUiConfig::default();
        let video = VideoUiConfig::default();
        batch.sync_panels(&media, &video, &image, &document);
        document.strip_file_dates = false;
        batch.sync_panels(&media, &video, &image, &document);
        let audio = &batch.items["a.wav"].video_config;
        assert!(audio.enable_speed && audio.keep_metadata && !audio.strip_file_dates);
        assert_eq!(audio.speed, 2.02);
        let png = &batch.items["a.png"].image_config;
        assert!(png.lossless && !png.strip_metadata && !png.strip_file_dates);
        assert!(!batch.items["a.pdf"].document_config.strip_file_dates);
        assert!(batch.items["custom.pdf"].document_config.strip_file_dates);
        assert!(!batch.items["custom.png"].image_config.lossless);
        assert!(!batch.items["custom.wav"].video_config.enable_speed);

        image.lossless = false;
        batch.selected_media_index = Some(3);
        batch.sync_panels(&media, &video, &image, &document);
        assert!(batch.items["a.png"].image_config.lossless);
        batch.selected_media_index = None;
        batch.is_process_completed = true;
        batch.sync_panels(&media, &video, &image, &document);
        assert!(batch.items["a.png"].image_config.lossless);
        batch.is_process_completed = false;
        batch.sync_panels(&media, &video, &image, &document);
        assert!(!batch.items["a.png"].image_config.lossless);
    }

    #[test]
    fn batch_panel_target_reaches_existing_cards_except_customized_items() {
        let media = ["first", "second", "custom"].map(|id| {
            let mut m = ProbedMedia::output_stub(format!("{id}.mov").into(), 0, MediaKind::Video);
            m.id = id.into();
            m
        });
        let mut batch = BatchState::default();
        batch.sync_items(&media);
        let custom = batch.items.get_mut("custom").unwrap();
        custom.is_config_dirty = true;
        custom.video_config.quality = 91;
        let mut panel = VideoUiConfig {
            mode: "targetSize".into(),
            target_size_mb: 2.0,
            quality: 9,
            ..Default::default()
        };
        batch.sync_panels(&media, &panel, &ImageUiConfig::default(), &DocumentUiConfig::default());
        for id in ["first", "second"] {
            let cfg = &batch.items[id].video_config;
            assert_eq!(cfg.mode, "targetSize");
            assert_eq!(cfg.target_size_mb, 2.0);
        }
        assert_eq!(batch.items["custom"].video_config.mode, "quality");
        assert_eq!(batch.items["custom"].video_config.quality, 91);
        panel.mode = "quality".into();
        batch.sync_panels(&media, &panel, &ImageUiConfig::default(), &DocumentUiConfig::default());
        assert_eq!(batch.items["first"].video_config.mode, "quality");
        assert_eq!(batch.items["first"].video_config.quality, 9);
    }
}

#[cfg(test)]
mod history_safety_tests {
    use super::*;

    #[test]
    fn batch_checks_each_clip_even_if_the_group_has_a_saved_path() {
        let mut batch = BatchState::default();
        batch.all_saved = true;
        let clip = |index, saved_path| crate::core::video_compress::ClipOutput {
            index, saved_path, temp_path: PathBuf::new(), output_size_bytes: 1,
            duration_secs: 1., start_seconds: 0., end_seconds: 1.,
        };
        let mut item = BatchItemState::default();
        item.output = Some(CompressionOutput {
            temp_path: PathBuf::new(), output_size_bytes: 2, extension: "mp4".into(),
            saved_path: Some("saved.mp4".into()),
            clips: vec![clip(1, Some("one.mp4".into())), clip(2, None)],
            page_outputs: vec![], target_size_not_reached: false, output_options: vec![],
            target_size_bytes: None, original_trashed: false, file_dates: None, preview_option: None,
        });
        batch.items.insert("video".into(), item);
        assert!(batch.has_unsaved_outputs());
        let out = batch.items.get_mut("video").unwrap().output.as_mut().unwrap();
        out.clips[1].saved_path = Some("two.mp4".into());
        out.saved_path = None;
        assert!(!batch.has_unsaved_outputs());
    }
}

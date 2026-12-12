//! Production native GPUI CompressO desktop application root (`CompressoApp`).
//!
//! Replaces the old skeleton spike as the default entry point (`./target/debug/compresso`).
//! Keeps `--gallery` permanently available for component parity inspection.

mod video_screen;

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
    actions, div, point, px, size, AnyElement, AppContext, Bounds, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent,
    Menu,
    MenuItem, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement,
    Styled, TaskExt, TitlebarOptions, Window, WindowAppearance, WindowBackgroundAppearance,
    WindowBounds, WindowOptions,
};

use crate::core::history::{append_history, HistoryEntry};
use crate::core::paths::format_bytes;
use crate::core::probe::{collect_media_paths, format_duration, probe_media, MediaKind, ProbedMedia};
use crate::core::settings::{load_domain_settings, SaveLocation};
use crate::core::video_compress::{
    available_output_path, compress_video, move_output_file, render_output_stem, CompressionOutput,
    VideoCompressConfig,
};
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

pub struct CompressoApp {
    pub settings_state: Entity<SettingsState>,
    pub timeline_state: Entity<TimelineModel>,
    pub video_player: Option<VideoPlayerEngine>,
    pub media: Vec<ProbedMedia>,
    pub is_loading_media: bool,
    pub is_dragging_files: bool,
    pub video_config: VideoCompressConfig,
    pub video_settings_tab: SharedString,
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
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub show_full_info: bool,
    /// Measured (w, h) of the video preview flex area, updated by a
    /// canvas measurer during paint; drives the player box size so the
    /// video fills the available space (like the Tauri preview).
    pub preview_area_cell: Rc<Cell<(f32, f32)>>,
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
    pub fn new(initial_paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        cx.observe(&timeline_state, |this, _tl, cx| {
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
            video_config: VideoCompressConfig::default(),
            video_settings_tab: "video".into(),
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
            cancel_flag: None,
            show_full_info: false,
            preview_area_cell: Rc::new(Cell::new((0.0, 0.0))),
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
        };
        if !initial_paths.is_empty() {
            app.import_paths(initial_paths, cx);
        }
        app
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
        self.show_full_info = false;
        self.reset_info_state();
        self.reset_waveform_state();
        self.video_config = VideoCompressConfig::default();
        self.video_settings_tab = "video".into();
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
        if !self.focus_handle.is_focused(window) {
            return;
        }
        let ks = &ev.keystroke;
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
        let Some(media) = self.media.first().cloned() else {
            return;
        };
        let path = media.path.to_string_lossy().to_string();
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
        let Some(media) = self.media.first().cloned() else {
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

    pub fn start_video_compression(&mut self, cx: &mut Context<Self>) {
        if let Some(ref player) = self.video_player {
            player.stop();
        }
        self.timeline_state.update(cx, |tl, cx| {
            tl.is_playing = false;
            cx.notify();
        });
        let Some(media) = self.media.first().cloned() else {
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

        let bg = cx.background_executor().clone();
        let prog_write = progress_bits.clone();
        cx.spawn(async move |this, cx| {
            let media_bg = media.clone();
            let cfg_bg = cfg.clone();
            let domain_bg = domain.clone();
            let res = bg
                .spawn(async move {
                    compress_video(&media_bg, &cfg_bg, &domain_bg, cancel, move |p| {
                        prog_write.store(p.to_bits(), Ordering::Relaxed);
                    })
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.is_compressing = false;
                app.cancel_flag = None;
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
                            media_type: "video".to_string(),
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
                            contract: None,
                        };
                        if let Ok(updated) = append_history(entry) {
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = updated;
                                cx.notify();
                            });
                        }

                        app.compression_output = Some(out);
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
                                            app.video_player = Some(VideoPlayerEngine::new(
                                                out_path.clone(),
                                                w,
                                                h,
                                                p.duration_secs.unwrap_or(0.1),
                                                p.fps.unwrap_or(30.0),
                                                p.audio_codec.is_some(),
                                            ));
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

    pub fn save_current_output(&mut self, cx: &mut Context<Self>) {
        let (Some(media), Some(out)) = (self.media.first().cloned(), self.compression_output.clone())
        else {
            return;
        };
        let domain = load_domain_settings();
        let default_dir = media
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = render_output_stem(
            &media.path,
            &domain.output_file_name_template,
            &self.video_config.preset_name,
        );
        let suggested = format!("{stem}.{}", out.extension);
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let temp_path = out.temp_path.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let res = move_output_file(&temp_path, &dest);
                let _ = this.update(cx, |app, cx| match res {
                    Ok(()) => {
                        if let Some(ref mut cur) = app.compression_output {
                            cur.saved_path = Some(dest);
                        }
                        crate::ui::toast::success(cx, "Saved compressed video");
                        cx.notify();
                    }
                    Err(err) => {
                        crate::ui::toast::error(cx, err);
                    }
                });
            }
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

    fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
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
                    for (path, rel) in collected {
                        if let Ok(item) = probe_media(path, rel) {
                            results.push(item);
                        }
                    }
                    results
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.is_loading_media = false;
                if probed.is_empty() {
                    crate::ui::toast::error(cx, t_or("media.invalidFiles", "No supported media files found"));
                } else {
                    for item in probed {
                        if !app.media.iter().any(|m| m.path == item.path) {
                            app.media.push(item);
                        }
                    }
                    if let Some(first) = app.media.first().cloned() {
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

    fn render_home(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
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
                    .px(px(80.0))
                    .py(px(64.0))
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
                            .size(60.0)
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
            self.render_home(&tokens, cx)
        } else if self.media.len() == 1 && self.media[0].kind == MediaKind::Video {
            let media = self.media[0].clone();
            let vp = window.viewport_size();
            self.render_video_screen(
                &media,
                &tokens,
                (f32::from(vp.width), f32::from(vp.height)),
                window,
                cx,
            )
        } else {
            self.render_probed_media(&tokens, cx)
        };

        let mut root = div()
            .id("compresso-main-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.handle_transport_key(ev, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _w, cx| {
                this.settings_state.update(cx, |s, cx| {
                    s.is_open = !s.is_open;
                    cx.notify();
                });
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseSettings, _w, cx| {
                if this.settings_state.read(cx).is_open {
                    this.settings_state.update(cx, |s, cx| {
                        s.is_open = false;
                        cx.notify();
                    });
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|_this, _: &QuitApp, _w, cx| {
                cx.quit();
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _w, cx| {
                this.import_paths(paths.paths().to_vec(), cx);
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
            let window_options = WindowOptions {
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

            let initial_paths: Vec<PathBuf> = std::env::args()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();

            cx.activate(true);
            gpui_kit::open_window(window_options, cx, move |window, cx| {
                let view = cx.new(|cx| CompressoApp::new(initial_paths, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

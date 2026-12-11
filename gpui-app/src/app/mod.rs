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
    pub compression_output: Option<CompressionOutput>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub show_full_info: bool,
    /// Measured (w, h) of the video preview flex area, updated by a
    /// canvas measurer during paint; drives the player box size so the
    /// video fills the available space (like the Tauri preview).
    pub preview_area_cell: Rc<Cell<(f32, f32)>>,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub focus_handle: FocusHandle,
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
        cx.observe(&timeline_state, |_, _, cx| cx.notify()).detach();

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
            compression_output: None,
            cancel_flag: None,
            show_full_info: false,
            preview_area_cell: Rc::new(Cell::new((0.0, 0.0))),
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
        self.compression_output = None;
        self.cancel_flag = None;
        self.show_full_info = false;
        self.video_config = VideoCompressConfig::default();
        self.video_settings_tab = "video".into();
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
            cx.background_executor()
                .timer(Duration::from_millis(33))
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
                        tl.ensure_playhead_visible();
                        cx.notify();
                    });
                    if stop_eof {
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

    pub fn seek_video(&mut self, time_secs: f64, cx: &mut Context<Self>) {
        let Some(player) = self.video_player.clone() else {
            return;
        };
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
        self.compression_progress = 0.0;
        self.compression_output = None;
        self.cancel_flag = Some(cancel.clone());
        cx.notify();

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
                        if (app.compression_progress - p).abs() > 0.002 {
                            app.compression_progress = p;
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

                        let saved_msg = if out.saved_path.is_some() {
                            format!(
                                "Compressed & saved ({} → {})",
                                format_bytes(media.size_bytes),
                                format_bytes(out.output_size_bytes)
                            )
                        } else {
                            format!(
                                "Compressed ({} → {}) — click Save",
                                format_bytes(media.size_bytes),
                                format_bytes(out.output_size_bytes)
                            )
                        };
                        app.compression_output = Some(out);
                        if load_domain_settings().play_completion_sound {
                            crate::sys::sound::play_completion_sound();
                        }
                        crate::ui::toast::success(cx, saved_msg);
                    }
                    Err(err) => {
                        app.compression_progress = 0.0;
                        if err.contains("cancelled") {
                            crate::ui::toast::info(cx, "Compression cancelled");
                        } else {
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
                        if first.kind == MediaKind::Video {
                            app.video_player = Some(VideoPlayerEngine::new(
                                first.path.clone(),
                                first.width.unwrap_or(1280),
                                first.height.unwrap_or(720),
                                dur,
                                first.fps.unwrap_or(30.0),
                                first.audio_codec.is_some(),
                            ));
                        } else {
                            app.video_player = None;
                        }
                        app.timeline_state.update(cx, |tl, cx| {
                            *tl = TimelineModel::new(dur);
                            tl.show_trim_track = trim_on;
                            tl.has_audio = first.audio_codec.is_some();
                            cx.notify();
                        });
                        // Extract real audio waveform via bundled FFmpeg if enabled in Settings
                        if load_domain_settings().enable_audio_waveforms {
                            let tl_ent = app.timeline_state.clone();
                            let path_str = first.path.to_string_lossy().to_string();
                            let host_app = crate::core::host::AppHandle::new();
                            let chunk_secs = dur.min(3600.0).max(1.0);
                            cx.spawn(async move |_this, cx| {
                                let res = crate::core::host::spawn(async move {
                                    crate::core::waveform::get_audio_waveform(
                                        host_app,
                                        path_str,
                                        0,
                                        0,
                                        chunk_secs,
                                        "main-timeline-wf".to_string(),
                                    )
                                    .await
                                })
                                .await
                                .ok()
                                .and_then(|r| r.ok());
                                if let Some(bytes) = res {
                                    let peaks = crate::ui::timeline_model::decode_waveform_peaks(&bytes);
                                    if !peaks.is_empty() {
                                        let _ = cx.update(|cx| {
                                            tl_ent.update(cx, |tl, cx| {
                                                tl.waveform_peaks = peaks;
                                                cx.notify();
                                            });
                                        });
                                    }
                                }
                            })
                            .detach();
                        }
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

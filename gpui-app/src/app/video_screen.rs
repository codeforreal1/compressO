//! Single-video compression screen (`PreviewSingleMedia` + `VideoSettings` + `StartCompression`/`Save`).
//!
//! Matched 1:1 to `before-real-video.png` (`MediaConfig.tsx` + `video-settings/-index.tsx`).
//! Timeline player is intentionally omitted for now and will be built separately.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use gpui_kit::{
    canvas, div, px, AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};

use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::{format_duration, ProbedMedia};
use crate::core::video_compress::VideoCompressConfig;
use crate::i18n::t_or;
use crate::ui::tokens::{rgb, ThemeTokens, WHITE1, ZINC_200, ZINC_800};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Divider,
    GlidingToggle, GlidingToggleOption, Image, ImageFit, ImageRadius, Modal, ModalBody,
    ModalHeader, ModalMotion, Progress, ProgressColor, Select, SelectOption, Slider,
    SlidingPanels, StepperInput, Switch, TabItem, Tabs, Tooltip,
};

use super::CompressoApp;

fn setting_toggle_row(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    tokens: &ThemeTokens,
    on_toggle: impl Fn(bool, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    body: AnyElement,
) -> AnyElement {
    let fg = tokens.foreground();
    let mut col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(Switch::new(id).checked(enabled).on_change(on_toggle))
                .child(div().text_size(px(13.0)).text_color(fg).child(label)),
        );
    if enabled {
        col = col.child(div().w_full().pl(px(4.0)).child(body));
    }
    col.into_any_element()
}

impl CompressoApp {
    pub fn render_video_screen(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let success_fg = tokens.success_flat_text();
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let app: Entity<CompressoApp> = cx.entity();
        let cfg = &self.video_config;
        let is_compressing = self.is_compressing;
        let is_audio_out = cfg.is_audio_output();
        let reveal_path = media.path.clone();

        // Compact media details, shown inline in the header row (minor
        // details up top in otherwise-empty space; frees the strip
        // below the timeline so the preview gets the height).
        let size_text = if let Some(ref out) = self.compression_output {
            let pct = if media.size_bytes > 0 {
                let diff = media.size_bytes as f64 - out.output_size_bytes as f64;
                let p = (diff / media.size_bytes as f64) * 100.0;
                if p >= 0.0 {
                    format!(" (-{p:.0}%)")
                } else {
                    format!(" (+{:.0}%)", -p)
                }
            } else {
                String::new()
            };
            format!(
                "{} → {}{}",
                format_bytes(media.size_bytes),
                format_bytes(out.output_size_bytes),
                pct
            )
        } else {
            format_bytes(media.size_bytes)
        };
        let size_col = self.compression_output.as_ref().map(|out| {
            if out.output_size_bytes <= media.size_bytes {
                success_fg
            } else {
                tokens.danger_flat_text()
            }
        });
        let dims_text = match (media.width, media.height) {
            (Some(w), Some(h)) => format!("{w} × {h}"),
            _ => "—".to_string(),
        };
        let dur_text = media
            .duration_secs
            .map(format_duration)
            .unwrap_or_else(|| "—".to_string());
        let fps_text = media
            .fps
            .map(|f| format!("{f:.0}"))
            .unwrap_or_else(|| "—".to_string());

        // Single-line details: filename | size | ext | duration |
        // dimensions | fps | folder button | View Full Info — values
        // only on one baseline (self-evident units), no stacked labels.
        // Every detail value gets a hover tooltip identifying it
        // ("Size: 81.7 MB", …) — values alone are ambiguous.
        let meta_value = |tip_id: &'static str,
                          label: &'static str,
                          value: String,
                          value_color: Option<gpui_kit::Hsla>| {
            Tooltip::new(
                tip_id,
                format!("{label}: {value}"),
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(value_color.unwrap_or(fg))
                    .child(value),
            )
        };
        let fps_value = if fps_text == "—" {
            fps_text
        } else {
            format!("{fps_text} fps")
        };
        let header_meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .ml(px(2.0))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            .child(meta_value("vid-meta-size-tip", "Size", size_text, size_col))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            .child(meta_value(
                "vid-meta-ext-tip",
                "Extension",
                media.extension.clone(),
                None,
            ))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            .child(meta_value("vid-meta-duration-tip", "Duration", dur_text, None))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            .child(meta_value(
                "vid-meta-dimensions-tip",
                "Dimensions",
                dims_text,
                None,
            ))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            .child(meta_value("vid-meta-fps-tip", "FPS", fps_value, None))
            .child(div().h(px(16.0)).child(Divider::vertical()))
            // Folder + info icon buttons grouped tight (small gap).
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Tooltip::new(
                            "vid-reveal-tip",
                            "Reveal in File Manager",
                            Button::new("vid-reveal-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(16.0)
                                        .color(muted),
                                )
                                .on_click(move |_ev, _w, cx| {
                                    if let Err(err) = reveal_in_file_manager(&reveal_path) {
                                        crate::ui::toast::error(cx, err);
                                    }
                                }),
                        ),
                    )
                    .child(
                        Tooltip::new(
                            "vid-full-info-tip",
                            "View Full Info",
                            Button::new("vid-full-info-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::Info)
                                        .size(16.0)
                                        .color(muted),
                                )
                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.show_full_info = true;
                                    cx.notify();
                                })),
                        ),
                    ),
            );

        // -------------------------------------------------------------------
        // LEFT PANEL: Header (with details) + Video Frame Preview + Timeline
        // -------------------------------------------------------------------
        let left_header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .child(
                        Tooltip::new(
                            "vid-exit-tip",
                            "Close",
                            Button::new("vid-exit-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .disabled(is_compressing)
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::Cross)
                                        .size(16.0)
                                        .color(fg),
                                )
                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.clear_selection(cx);
                                })),
                        ),
                    )
                    .child(
                        Tooltip::new(
                            "vid-filename-tip",
                            format!("File Name: {}", media.file_name),
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .max_w(px(260.0))
                                .overflow_hidden()
                                .child(media.file_name.clone()),
                        ),
                    )
                    .child(header_meta),
            )
            .child(
                Button::new("vid-add-more-btn")
                    .variant(ButtonVariant::Flat)
                    .disabled(is_compressing)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::AddMedia)
                            .size(16.0)
                            .color(fg),
                    )
                    .label("Add more")
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.pick_media(cx);
                    })),
            );

        // Centered preview frame (aspect-fitted)
        let (src_w, src_h) = (
            media.width.unwrap_or(1280) as f32,
            media.height.unwrap_or(720) as f32,
        );
        let aspect = (src_w / src_h.max(1.0)).clamp(0.4, 2.4);
        // Fill the measured preview area (like the Tauri preview, which
        // takes all available space) while preserving aspect. Before
        // the measurer has reported (first frame, paused), estimate
        // from the viewport minus layout chrome: PAD_OUTER*2 + layout
        // px*2 + panel gap + 330px right panel + left-panel px*2
        // horizontally; PAD_OUTER*2 + layout pt/pb + left-panel py*2 +
        // header + gaps + timeline (incl. trim track) vertically (the
        // metadata strip moved into the header, so it is no longer
        // part of the vertical chrome). The measurer refines this.
        let (area_w, area_h) = self.preview_area_cell.get();
        let (max_w, max_h) = if area_w > 1.0 && area_h > 1.0 {
            (area_w, area_h)
        } else {
            (
                (viewport.0 - 466.0).max(200.0),
                (viewport.1 - 366.0).max(200.0),
            )
        };
        let (box_w, box_h) = if max_w / aspect <= max_h {
            (max_w, max_w / aspect)
        } else {
            (max_h * aspect, max_h)
        };

        let app_for_player = cx.entity().clone();
        let preview_box: AnyElement = if let Some(ref engine) = self.video_player {
            super::VideoPlayer::new("app-video-player", engine.clone(), box_w, box_h)
                .poster(media.thumbnail_path.clone())
                .on_play_toggle(move |playing, _w, cx| {
                    app_for_player.update(cx, |this, cx| {
                        this.set_video_playing(playing, cx);
                    });
                })
                .into_any_element()
        } else if let Some(ref thumb) = media.thumbnail_path {
            div()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .border_color(panel_border)
                .child(
                    Image::file(thumb.clone())
                        .w(box_w)
                        .h(box_h)
                        .object_fit(ImageFit::Contain)
                        .radius(ImageRadius::Md),
                )
                .into_any_element()
        } else {
            div()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .border_1()
                .border_color(panel_border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    CompressoIcon::new(CompressoIconName::Video)
                        .size(48.0)
                        .color(primary),
                )
                .into_any_element()
        };

        let app_for_tl_play = cx.entity().clone();
        let app_for_tl_seek = cx.entity().clone();
        let app_for_tl_mute = cx.entity().clone();
        let timeline_el = super::VideoTimeline::new("app-video-timeline", self.timeline_state.clone())
            .on_seek(move |t, _w, cx| {
                app_for_tl_seek.update(cx, |this, cx| {
                    this.seek_video(t, cx);
                });
            })
            .on_mute_toggle(move |muted, _w, cx| {
                app_for_tl_mute.update(cx, |this, cx| {
                    if let Some(ref player) = this.video_player {
                        player.set_muted(muted);
                    }
                    cx.notify();
                });
            })
            .on_play_toggle(move |playing, _w, cx| {
                app_for_tl_play.update(cx, |this, cx| {
                    this.set_video_playing(playing, cx);
                });
            });

        // Measure the preview flex area during paint (same canvas
        // pattern as the timeline track bounds) so the player box can
        // fill it on the next frame; refresh only on real size changes.
        let preview_cell = self.preview_area_cell.clone();
        let app_for_measure = cx.entity().clone();
        let preview_measurer = canvas(
            move |b, _w, cx| {
                let (pw, ph) = preview_cell.get();
                let nw = f32::from(b.size.width);
                let nh = f32::from(b.size.height);
                if (nw - pw).abs() > 0.5 || (nh - ph).abs() > 0.5 {
                    preview_cell.set((nw, nh));
                    // window.refresh() alone does not re-run this view's
                    // render while paused; notify so the box resizes.
                    app_for_measure.update(cx, |_this, cx| cx.notify());
                }
                b
            },
            |_b, _pre, _w, _cx| {},
        )
        .absolute()
        .inset_0()
        .w_full()
        .h_full();

        let left_panel = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .px(px(16.0))
            .py(px(18.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .child(left_header)
            .child(
                div()
                    .id("vid-preview-area")
                    .relative()
                    .flex_1()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(preview_measurer)
                    .child(preview_box),
            )
            .child(timeline_el);

        // -------------------------------------------------------------------
        // RIGHT PANEL: Output Settings + Tabs + Pinned Bottom Action Bar
        // -------------------------------------------------------------------
        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new("Standard", "Standard")];
            let store = &self.settings_state.read(cx).presets_store;
            for p in &store.presets {
                if p.media_type == "video" {
                    opts.push(SelectOption::new(p.name.clone(), p.name.clone()));
                }
            }
            opts
        };

        let a_preset = app.clone();
        let a_tabs = app.clone();
        let right_header = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(fg)
                            .child(t_or("mediaConfig.outputSettings", "Output Settings")),
                    ),
            )
            .child(
                Select::new("vid-preset-select", preset_options)
                    .label("Preset:")
                    .selected_value(cfg.preset_name.clone())
                    .on_change(move |v: SharedString, _w, cx| {
                        a_preset.update(cx, |this, cx| {
                            this.video_config.preset_name = v.to_string();
                            cx.notify();
                        });
                    }),
            )
            .child(
                Tabs::new(
                    "vid-settings-tabs",
                    vec![
                        TabItem::new("video", t_or("outputSettings.tabs.video", "Video")),
                        TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(self.video_settings_tab.clone())
                .on_change(move |k: SharedString, _w, cx| {
                    a_tabs.update(cx, |this, cx| {
                        this.video_settings_tab = k;
                        cx.notify();
                    });
                }),
            );

        let settings_body = match self.video_settings_tab.as_ref() {
            "audio" => self.render_video_audio_tab(cfg, tokens, app.clone()),
            "others" => self.render_video_others_tab(cfg, tokens, app.clone()),
            _ => self.render_video_main_tab(cfg, media, is_audio_out, tokens, app.clone(), cx),
        };

        let bottom_actions = self.render_bottom_action_bar(tokens, cx);

        let right_panel = div()
            .w(px(330.0))
            .flex_shrink_0()
            .h_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(right_header)
            .child(
                div()
                    .id("vid-settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .pr(px(2.0))
                    .child(settings_body),
            )
            .child(bottom_actions);

        let mut layout = div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .pt(px(34.0))
            .px(px(20.0))
            .pb(px(20.0))
            .flex()
            .flex_row()
            .gap(px(16.0))
            .child(left_panel)
            .child(right_panel);

        if self.show_full_info {
            layout = layout.child(self.render_full_info_modal(media, tokens, app));
        }

        layout.into_any_element()
    }

    fn render_video_main_tab(
        &self,
        cfg: &VideoCompressConfig,
        media: &ProbedMedia,
        is_audio_out: bool,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();

        let a_mode = app.clone();
        let a_lossless = app.clone();
        let a_qual = app.clone();
        let a_target = app.clone();

        let quality_panel = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("vid-lossless")
                            .checked(cfg.lossless)
                            .on_change(move |v, _w, cx| {
                                a_lossless.update(cx, |this, cx| {
                                    this.video_config.lossless = v;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child("Lossless Compression"),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .opacity(if cfg.lossless { 0.45 } else { 1.0 })
                    .child(
                        Slider::new("vid-quality-slider")
                            .label("Quality")
                            .min(0.0)
                            .max(100.0)
                            .step(5.0)
                            .value(cfg.quality)
                            .value_text(format!("{:.0}%", cfg.quality))
                            .value_color(tokens.primary())
                            .on_change(move |v, _w, cx| {
                                a_qual.update(cx, |this, cx| {
                                    if !this.video_config.lossless {
                                        this.video_config.quality = v;
                                        cx.notify();
                                    }
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child("Low")
                    .child("Medium")
                    .child("High"),
            )
            .into_any_element();

        let target_panel = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                StepperInput::new("vid-target-mb", cfg.target_size_mb)
                    .label("Target Size (MB)")
                    .min_value(0.5)
                    .max_value(4000.0)
                    .step(1.0)
                    .on_change(move |v, _w, cx| {
                        a_target.update(cx, |this, cx| {
                            this.video_config.target_size_mb = v;
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child("Automatically budgets video bitrate to fit under target size."),
            )
            .into_any_element();

        let mode_idx = if cfg.mode == "targetSize" { 1 } else { 0 };
        let quality_card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div().w_full().flex().justify_center().child(
                    GlidingToggle::new(
                        "vid-mode-toggle",
                        vec![
                            GlidingToggleOption::text("quality", "Quality"),
                            GlidingToggleOption::text("targetSize", "Target Size"),
                        ],
                    )
                    .value(cfg.mode.clone())
                    .on_change(move |v, _w, cx| {
                        a_mode.update(cx, |this, cx| {
                            this.video_config.mode = v.to_string();
                            cx.notify();
                        });
                    }),
                ),
            )
            .child(SlidingPanels::new(
                "vid-mode-panels",
                mode_idx,
                vec![quality_panel, target_panel],
            ));

        let video_only_opacity = if is_audio_out { 0.45 } else { 1.0 };

        let a_c1 = app.clone();
        let a_c2 = app.clone();
        let codec_section = setting_toggle_row(
            "vid-sec-codec",
            "Codec",
            cfg.enable_codec,
            tokens,
            move |v, _w, cx| {
                a_c1.update(cx, |this, cx| {
                    this.video_config.enable_codec = v;
                    cx.notify();
                });
            },
            Select::new(
                "vid-codec-sel",
                vec![
                    SelectOption::new("h264", "H.264 (AVC)"),
                    SelectOption::new("h265", "H.265 (HEVC)"),
                    SelectOption::new("vp9", "VP9"),
                    SelectOption::new("av1", "AV1"),
                ],
            )
            .selected_value(cfg.codec.clone())
            .on_change(move |v, _w, cx| {
                a_c2.update(cx, |this, cx| {
                    this.video_config.codec = v.to_string();
                    cx.notify();
                });
            })
            .into_any_element(),
        );

        let a_r1 = app.clone();
        let a_r2 = app.clone();
        let res_section = setting_toggle_row(
            "vid-sec-res",
            "Resolution",
            cfg.enable_resolution,
            tokens,
            move |v, _w, cx| {
                a_r1.update(cx, |this, cx| {
                    this.video_config.enable_resolution = v;
                    cx.notify();
                });
            },
            Select::new(
                "vid-res-sel",
                vec![
                    SelectOption::new("2160", "2160p (4K)"),
                    SelectOption::new("1440", "1440p (2K)"),
                    SelectOption::new("1080", "1080p (Full HD)"),
                    SelectOption::new("720", "720p (HD)"),
                    SelectOption::new("480", "480p (SD)"),
                    SelectOption::new("360", "360p"),
                ],
            )
            .selected_value(cfg.resolution.to_string())
            .on_change(move |v, _w, cx| {
                if let Ok(n) = v.parse::<u32>() {
                    a_r2.update(cx, |this, cx| {
                        this.video_config.resolution = n;
                        cx.notify();
                    });
                }
            })
            .into_any_element(),
        );

        let a_tr = app.clone();
        let transform_section = setting_toggle_row(
            "vid-sec-transform",
            "Transform",
            cfg.enable_transform,
            tokens,
            move |v, _w, cx| {
                a_tr.update(cx, |this, cx| {
                    this.video_config.enable_transform = v;
                    cx.notify();
                });
            },
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    Button::new("vid-rot-90")
                        .variant(if cfg.rotate_deg > 0 {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .color(if cfg.rotate_deg > 0 {
                            ButtonColor::Primary
                        } else {
                            ButtonColor::Default
                        })
                        .label(format!("{}°", cfg.rotate_deg))
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.video_config.rotate_deg =
                                (this.video_config.rotate_deg + 90) % 360;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("vid-flip-h")
                        .variant(if cfg.flip_h {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .color(if cfg.flip_h {
                            ButtonColor::Primary
                        } else {
                            ButtonColor::Default
                        })
                        .label("Flip H")
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.video_config.flip_h = !this.video_config.flip_h;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("vid-flip-v")
                        .variant(if cfg.flip_v {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .color(if cfg.flip_v {
                            ButtonColor::Primary
                        } else {
                            ButtonColor::Default
                        })
                        .label("Flip V")
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.video_config.flip_v = !this.video_config.flip_v;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        );

        let max_dur = media.duration_secs.unwrap_or(60.0).max(1.0);
        let a_tm1 = app.clone();
        let a_tm2 = app.clone();
        let a_tm3 = app.clone();
        let trim_section = setting_toggle_row(
            "vid-sec-trim",
            "Trim",
            cfg.enable_trim,
            tokens,
            move |v, _w, cx| {
                a_tm1.update(cx, |this, cx| {
                    this.video_config.enable_trim = v;
                    if v && this.video_config.trim_end_secs <= 0.0 {
                        this.video_config.trim_end_secs = max_dur;
                    }
                    this.timeline_state.update(cx, |tl, cx| {
                        tl.show_trim_track = v;
                        cx.notify();
                    });
                    cx.notify();
                });
            },
            div()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(
                    div().flex_1().child(
                        StepperInput::new("vid-trim-start", cfg.trim_start_secs)
                            .label("Start (s)")
                            .min_value(0.0)
                            .max_value(max_dur)
                            .step(0.5)
                            .on_change(move |v, _w, cx| {
                                a_tm2.update(cx, |this, cx| {
                                    this.video_config.trim_start_secs = v;
                                    cx.notify();
                                });
                            }),
                    ),
                )
                .child(
                    div().flex_1().child(
                        StepperInput::new("vid-trim-end", cfg.trim_end_secs)
                            .label("End (s)")
                            .min_value(0.0)
                            .max_value(max_dur)
                            .step(0.5)
                            .on_change(move |v, _w, cx| {
                                a_tm3.update(cx, |this, cx| {
                                    this.video_config.trim_end_secs = v;
                                    cx.notify();
                                });
                            }),
                    ),
                )
                .into_any_element(),
        );

        let a_sp1 = app.clone();
        let a_sp2 = app.clone();
        let speed_section = setting_toggle_row(
            "vid-sec-speed",
            "Speed",
            cfg.enable_speed,
            tokens,
            move |v, _w, cx| {
                a_sp1.update(cx, |this, cx| {
                    this.video_config.enable_speed = v;
                    cx.notify();
                });
            },
            Slider::new("vid-speed-slider")
                .label("Speed")
                .min(0.25)
                .max(4.0)
                .step(0.25)
                .value(cfg.speed)
                .value_text(format!("{:.2}x", cfg.speed))
                .on_change(move |v, _w, cx| {
                    a_sp2.update(cx, |this, cx| {
                        this.video_config.speed = v;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        let a_f1 = app.clone();
        let a_f2 = app.clone();
        let fps_section = setting_toggle_row(
            "vid-sec-fps",
            "FPS",
            cfg.enable_fps,
            tokens,
            move |v, _w, cx| {
                a_f1.update(cx, |this, cx| {
                    this.video_config.enable_fps = v;
                    cx.notify();
                });
            },
            Select::new(
                "vid-fps-sel",
                vec![
                    SelectOption::new("60", "60 fps"),
                    SelectOption::new("30", "30 fps"),
                    SelectOption::new("24", "24 fps"),
                    SelectOption::new("15", "15 fps"),
                ],
            )
            .selected_value(cfg.fps.to_string())
            .on_change(move |v, _w, cx| {
                if let Ok(n) = v.parse::<u32>() {
                    a_f2.update(cx, |this, cx| {
                        this.video_config.fps = n;
                        cx.notify();
                    });
                }
            })
            .into_any_element(),
        );

        let a_ext = app;
        let ext_select = Select::new(
            "vid-ext-sel",
            vec![
                SelectOption::new("same", format!("Same as input ({})", media.extension)),
                SelectOption::new("mp4", "mp4"),
                SelectOption::new("mov", "mov"),
                SelectOption::new("mkv", "mkv"),
                SelectOption::new("webm", "webm"),
                SelectOption::new("mp3", "mp3 (Audio only)"),
                SelectOption::new("m4a", "m4a (Audio only)"),
            ],
        )
        .label("Extension:")
        .selected_value(cfg.extension.clone())
        .on_change(move |v, _w, cx| {
            a_ext.update(cx, |this, cx| {
                this.video_config.extension = v.to_string();
                cx.notify();
            });
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(quality_card)
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(codec_section))
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(res_section))
            .child(Divider::horizontal())
            .child(
                div()
                    .w_full()
                    .opacity(video_only_opacity)
                    .child(transform_section),
            )
            .child(Divider::horizontal())
            .child(trim_section)
            .child(Divider::horizontal())
            .child(speed_section)
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(fps_section))
            .child(Divider::horizontal())
            .child(div().pt(px(4.0)).child(ext_select))
            .into_any_element()
    }

    fn render_video_audio_tab(
        &self,
        cfg: &VideoCompressConfig,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let a_rm = app.clone();
        let a_v1 = app.clone();
        let a_v2 = app.clone();
        let a_ac1 = app.clone();
        let a_ac2 = app.clone();
        let a_ch1 = app.clone();
        let a_ch2 = app.clone();
        let a_br1 = app.clone();
        let a_br2 = app;

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.0)).text_color(fg).child("Remove audio"))
                    .child(
                        Switch::new("vid-remove-audio")
                            .checked(cfg.remove_audio)
                            .on_change(move |v, _w, cx| {
                                a_rm.update(cx, |this, cx| {
                                    this.video_config.remove_audio = v;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .child(Divider::horizontal())
            .child(setting_toggle_row(
                "vid-sec-vol",
                "Volume",
                cfg.enable_volume,
                tokens,
                move |v, _w, cx| {
                    a_v1.update(cx, |this, cx| {
                        this.video_config.enable_volume = v;
                        cx.notify();
                    });
                },
                Slider::new("vid-vol-slider")
                    .label("Volume")
                    .min(0.0)
                    .max(200.0)
                    .step(5.0)
                    .value(cfg.volume_pct)
                    .value_text(format!("{:.0}%", cfg.volume_pct))
                    .on_change(move |v, _w, cx| {
                        a_v2.update(cx, |this, cx| {
                            this.video_config.volume_pct = v;
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            ))
            .child(Divider::horizontal())
            .child(setting_toggle_row(
                "vid-sec-acodec",
                "Audio Codec",
                cfg.enable_audio_codec,
                tokens,
                move |v, _w, cx| {
                    a_ac1.update(cx, |this, cx| {
                        this.video_config.enable_audio_codec = v;
                        cx.notify();
                    });
                },
                Select::new(
                    "vid-acodec-sel",
                    vec![
                        SelectOption::new("aac", "AAC"),
                        SelectOption::new("opus", "Opus"),
                        SelectOption::new("mp3", "MP3"),
                        SelectOption::new("flac", "FLAC"),
                        SelectOption::new("copy", "Copy (no re-encode)"),
                    ],
                )
                .selected_value(cfg.audio_codec.clone())
                .on_change(move |v, _w, cx| {
                    a_ac2.update(cx, |this, cx| {
                        this.video_config.audio_codec = v.to_string();
                        cx.notify();
                    });
                })
                .into_any_element(),
            ))
            .child(Divider::horizontal())
            .child(setting_toggle_row(
                "vid-sec-ach",
                "Audio Channels",
                cfg.enable_audio_channels,
                tokens,
                move |v, _w, cx| {
                    a_ch1.update(cx, |this, cx| {
                        this.video_config.enable_audio_channels = v;
                        cx.notify();
                    });
                },
                Select::new(
                    "vid-ach-sel",
                    vec![
                        SelectOption::new("2", "Stereo (2 ch)"),
                        SelectOption::new("1", "Mono (1 ch)"),
                    ],
                )
                .selected_value(cfg.audio_channels.to_string())
                .on_change(move |v, _w, cx| {
                    if let Ok(n) = v.parse::<u8>() {
                        a_ch2.update(cx, |this, cx| {
                            this.video_config.audio_channels = n;
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            ))
            .child(Divider::horizontal())
            .child(setting_toggle_row(
                "vid-sec-abr",
                "Audio Bitrate",
                cfg.enable_audio_bitrate,
                tokens,
                move |v, _w, cx| {
                    a_br1.update(cx, |this, cx| {
                        this.video_config.enable_audio_bitrate = v;
                        cx.notify();
                    });
                },
                Select::new(
                    "vid-abr-sel",
                    vec![
                        SelectOption::new("64", "64 kbps"),
                        SelectOption::new("96", "96 kbps"),
                        SelectOption::new("128", "128 kbps"),
                        SelectOption::new("192", "192 kbps"),
                        SelectOption::new("256", "256 kbps"),
                        SelectOption::new("320", "320 kbps"),
                    ],
                )
                .selected_value(cfg.audio_bitrate_kbps.to_string())
                .on_change(move |v, _w, cx| {
                    if let Ok(n) = v.parse::<u32>() {
                        a_br2.update(cx, |this, cx| {
                            this.video_config.audio_bitrate_kbps = n;
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            ))
            .into_any_element()
    }

    fn render_video_others_tab(
        &self,
        cfg: &VideoCompressConfig,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(13.0)).text_color(fg).child("Keep metadata"))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(muted)
                                    .child("Preserve creation date, camera tags, and file metadata."),
                            ),
                    )
                    .child(
                        Switch::new("vid-keep-meta")
                            .checked(cfg.keep_metadata)
                            .on_change(move |v, _w, cx| {
                                app.update(cx, |this, cx| {
                                    this.video_config.keep_metadata = v;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_bottom_action_bar(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        if self.is_compressing {
            let pct = (self.compression_progress * 100.0).clamp(0.0, 100.0);
            let cancel_flag = self.cancel_flag.clone();
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("Compressing…")
                        .child(format!("{pct:.0}%")),
                )
                .child(
                    Progress::new("vid-comp-progress")
                        .value(pct)
                        .color(ProgressColor::Primary),
                )
                .child(
                    Button::new("vid-cancel-btn")
                        .size(ButtonSize::Md)
                        .variant(ButtonVariant::Flat)
                        .color(ButtonColor::Danger)
                        .full_width()
                        .label("Cancel")
                        .on_click(move |_ev, _w, cx| {
                            if let Some(ref flag) = cancel_flag {
                                flag.store(true, Ordering::SeqCst);
                            }
                            crate::ui::toast::info(cx, "Cancelling compression…");
                        }),
                )
                .into_any_element();
        }

        if let Some(ref out) = self.compression_output {
            let saved_path: Option<PathBuf> = out.saved_path.clone();
            let primary_action: AnyElement = if let Some(dest) = saved_path {
                Button::new("vid-reveal-saved")
                    .size(ButtonSize::Md)
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Success)
                    .full_width()
                    .start_content(
                        CompressoIcon::new(CompressoIconName::FileExplorer)
                            .size(16.0)
                            .color(rgb(WHITE1.0, WHITE1.1, WHITE1.2)),
                    )
                    .label("Show Saved File")
                    .on_click(move |_ev, _w, cx| {
                        if let Err(err) = reveal_in_file_manager(&dest) {
                            crate::ui::toast::error(cx, err);
                        }
                    })
                    .into_any_element()
            } else {
                Button::new("vid-save-btn")
                    .size(ButtonSize::Md)
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Primary)
                    .full_width()
                    .start_content(
                        CompressoIcon::new(CompressoIconName::Download)
                            .size(16.0)
                            .color(rgb(WHITE1.0, WHITE1.1, WHITE1.2)),
                    )
                    .label("Save")
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.save_current_output(cx);
                    }))
                    .into_any_element()
            };

            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(primary_action)
                .child(
                    Button::new("vid-recompress-btn")
                        .variant(ButtonVariant::Flat)
                        .full_width()
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Redo)
                                .size(15.0)
                                .color(fg),
                        )
                        .label("Compress Again")
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.compression_output = None;
                            this.compression_progress = 0.0;
                            cx.notify();
                        })),
                )
                .into_any_element();
        }

        Button::new("vid-process-btn")
            .size(ButtonSize::Md)
            .variant(ButtonVariant::Solid)
            .color(ButtonColor::Primary)
            .full_width()
            .label("Process")
            .on_click(cx.listener(|this, _ev, _w, cx| {
                this.start_video_compression(cx);
            }))
            .into_any_element()
    }

    fn render_full_info_modal(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        let info_row = |k: &'static str, v: String| {
            div()
                .w_full()
                .py(px(6.0))
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(12.0))
                .child(div().text_size(px(12.5)).text_color(muted).child(k))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(v),
                )
        };

        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .child(info_row("File name", media.file_name.clone()))
            .child(Divider::horizontal())
            .child(info_row("Path", media.path.to_string_lossy().to_string()))
            .child(Divider::horizontal())
            .child(info_row("Size", format_bytes(media.size_bytes)))
            .child(Divider::horizontal())
            .child(info_row(
                "Dimensions",
                match (media.width, media.height) {
                    (Some(w), Some(h)) => format!("{w} × {h}"),
                    _ => "Unknown".to_string(),
                },
            ))
            .child(Divider::horizontal())
            .child(info_row(
                "Duration",
                media
                    .duration_secs
                    .map(format_duration)
                    .unwrap_or_else(|| "Unknown".to_string()),
            ))
            .child(Divider::horizontal())
            .child(info_row(
                "Frame rate",
                media
                    .fps
                    .map(|f| format!("{f:.2} fps"))
                    .unwrap_or_else(|| "Unknown".to_string()),
            ))
            .child(Divider::horizontal())
            .child(info_row(
                "Video codec",
                media
                    .video_codec
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ))
            .child(Divider::horizontal())
            .child(info_row(
                "Audio codec",
                media
                    .audio_codec
                    .clone()
                    .unwrap_or_else(|| "None".to_string()),
            ))
            .child(Divider::horizontal())
            .child(info_row(
                "Bitrate",
                media
                    .bitrate_bps
                    .map(|b| format!("{} kbps", b / 1000))
                    .unwrap_or_else(|| "Unknown".to_string()),
            ));

        Modal::new("vid-full-info-modal", true)
            .max_width(480.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                app.update(cx, |this, cx| {
                    this.show_full_info = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(ModalHeader::new().child("Media Info"))
                    .child(ModalBody::new().child(body)),
            )
            .into_any_element()
    }
}

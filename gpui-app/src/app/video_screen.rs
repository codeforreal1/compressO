//! Single-video compression screen (`PreviewSingleMedia` + `VideoSettings` + `StartCompression`/`Save`).
//!
//! Matched 1:1 to `before-real-video.png` (`MediaConfig.tsx` + `video-settings/-index.tsx`).
//! Timeline player is intentionally omitted for now and will be built separately.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, px, relative, AnimationExt, AnyElement, Context, ElementId, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window,
};

use gpui_kit::prelude::FluentBuilder;

use crate::ui::motion::{anim, PANEL_MS};

use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::{format_duration, ProbedMedia};
use crate::core::video_compress::VideoCompressConfig;
use crate::i18n::{t_fmt, t_or};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_800};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Divider,
    GlidingToggle, GlidingToggleOption, Image, ImageFit, ImageRadius, Modal, ModalBody,
    ModalHeader, ModalMotion, Select, SelectOption, Slider,
    SlidingPanels, Spinner, SpinnerSize, StepperInput, Switch, TabItem, Tabs, Tooltip,
};

use super::CompressoApp;

/// Middle-truncate a filename to at most `max_chars` chars, keeping
/// the head and the tail (incl. extension) visible:
/// `very-long-file-name-…video.mp4`. Full name stays in the tooltip.
fn middle_truncate(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars {
        return name.to_string();
    }
    let ext_len = name
        .rfind('.')
        .map(|i| name[i..].chars().count())
        .unwrap_or(0);
    let tail_len = (max_chars / 2).max(ext_len + 2).min(max_chars - 4);
    let head_len = max_chars - tail_len - 1;
    format!(
        "{}…{}",
        chars[..head_len].iter().collect::<String>(),
        chars[chars.len() - tail_len..].iter().collect::<String>()
    )
}

/// Media Info modal height-animation state (SlidingPanels pattern):
/// per-tab measured heights + generation bumped on tab switch.
struct InfoAnimState {
    last_idx: usize,
    from_h: f32,
    gen: usize,
    heights: Vec<Rc<Cell<f32>>>,
}

/// Collapse/expand animation state for the header and timeline bars.
/// Heights are stepped by a short task (not `with_animation`, which
/// freezes when the window is inactive and gets no display-link
/// frames), so the preview area (flex_1) grows/shrinks smoothly.
#[derive(Clone, Copy)]
struct BarsAnimState {
    header_visible: bool,
    header_gen: usize,
    header_h: f32,
    header_animating: bool,
    timeline_visible: bool,
    timeline_gen: usize,
    timeline_h: f32,
    timeline_animating: bool,
}

/// Steps a bar's displayed height from `from` to `to` over ~380ms,
/// updating `BarsAnimState` each tick (forcing redraws even when the
/// window is inactive and gets no display-link frames). Aborts if a
/// newer flip superseded this generation.
fn spawn_bar_height_animator(
    bars_state: Entity<BarsAnimState>,
    is_header: bool,
    gen: usize,
    from: f32,
    to: f32,
    cx: &mut Context<CompressoApp>,
) {
    cx.spawn(async move |this, cx| {
        let mut step: u32 = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            step += 1;
            let t = ((step * 16) as f32 / 380.0).min(1.0);
            let ease = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
            let h = if t >= 1.0 { to } else { from + (to - from) * ease };
            let done = t >= 1.0;
            let alive = this
                .update(cx, |_app, cx| {
                    bars_state.update(cx, |s, cx| {
                        let cur_gen = if is_header { s.header_gen } else { s.timeline_gen };
                        if cur_gen != gen {
                            return false;
                        }
                        if is_header {
                            s.header_h = h;
                            if done {
                                s.header_animating = false;
                            }
                        } else {
                            s.timeline_h = h;
                            if done {
                                s.timeline_animating = false;
                            }
                        }
                        cx.notify();
                        true
                    })
                })
                .unwrap_or(false);
            if done || !alive {
                break;
            }
        }
    })
    .detach();
}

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
        window: &mut Window,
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
        // Small screens: hide filename + details entirely — only the
        // close (✕), folder and info icons remain on the left (the
        // right-side buttons are unaffected). The header needs
        // ~1150px of window width to fit filename + all details.
        let show_details = viewport.0 >= 1150.0;
        let header_meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .ml(px(2.0))
            .when(show_details, |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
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
            })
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
                                    this.open_full_info(cx);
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
                    .when(show_details, |d| {
                        d.child(
                            Tooltip::new(
                                "vid-filename-tip",
                                format!("File Name: {}", media.file_name),
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .max_w(px(260.0))
                                    .overflow_hidden()
                                    .child(middle_truncate(&media.file_name, 32)),
                            ),
                        )
                    })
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

        // Centered preview frame (aspect-fitted). After compression the
        // box refits to the probed output dimensions.
        let (src_w, src_h) = match self.output_dims {
            Some((w, h)) => (w as f32, h as f32),
            None => (
                media.width.unwrap_or(1280) as f32,
                media.height.unwrap_or(720) as f32,
            ),
        };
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
        let preview_box: AnyElement = if self.is_compressing {
            // Compression treatment, in place of the player (no decode
            // while the encoder owns the CPU): lazily extracted frames
            // crossfade at the timestamp being encoded, over a dimmed
            // frame, with a giant % whose glyphs fill bottom-to-top in
            // the primary color as progress advances.
            let pct = self.display_progress.clamp(0.0, 1.0);
            let comp_duration = media.duration_secs.unwrap_or(10.0).max(1.0);
            let step = if self.comp_frame_times.len() > 1 {
                (self.comp_frame_times[1] - self.comp_frame_times[0]).max(0.1)
            } else {
                comp_duration
            };
            let want = if self.comp_frame_times.is_empty() {
                0
            } else {
                self.comp_frame_times
                    .iter()
                    .rposition(|ft| *ft <= f64::from(pct) * comp_duration + step * 0.5)
                    .unwrap_or(0)
            };
            let avail = self.comp_frames.iter().rposition(|f| f.is_some());
            let shown = avail.map(|a| a.min(want)).unwrap_or(0);
            let frame_at = |i: usize| -> Option<PathBuf> {
                self.comp_frames.get(i).and_then(|f| f.clone())
            };
            let poster = media.thumbnail_path.clone();
            let base_path = if shown > 0 {
                frame_at(shown - 1).or_else(|| poster.clone())
            } else {
                frame_at(0).or_else(|| poster.clone())
            };
            let top_path = if shown > 0 { frame_at(shown) } else { None };
            let full_img = |path: &PathBuf| {
                Image::file(path.clone())
                    .w(box_w)
                    .h(box_h)
                    .object_fit(ImageFit::Cover)
                    .radius(ImageRadius::Md)
            };
            let mut comp_box = div()
                .relative()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(10, 10, 12));
            if let Some(ref base) = base_path {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(full_img(base)),
                );
            }
            if let Some(ref top) = top_path {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .with_animation(
                            ElementId::Name(format!("comp-fade-{shown}").into()),
                            anim(600),
                            |el, delta| el.opacity(delta),
                        )
                        .child(full_img(top)),
                );
            }
            // Dim the whole frame so the white/primary % stays readable.
            comp_box = comp_box.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0, 0, 0, 0.42)),
            );
            // Status chip: COMPRESSING · codec · resolution · extension
            let cfg = &self.video_config;
            let mut chip = "COMPRESSING".to_string();
            if cfg.enable_codec {
                let label = match cfg.codec.as_str() {
                    "h264" => "H.264",
                    "h265" => "H.265",
                    "vp9" => "VP9",
                    "av1" => "AV1",
                    other => other,
                };
                chip.push_str(&format!(" · {label}"));
            }
            if cfg.enable_resolution {
                chip.push_str(&format!(" · {}p", cfg.resolution));
            }
            chip.push_str(&format!(
                " · {}",
                cfg.resolved_extension(&media.extension).to_uppercase()
            ));
            comp_box = comp_box.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(14.0))
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(999.0))
                    .bg(rgba(0, 0, 0, 0.5))
                    .border_1()
                    .border_color(rgba(255, 255, 255, 0.18))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(255, 255, 255, 0.92))
                    .child(chip),
            );
            // Big % in the middle: bottom layer white, top layer primary
            // clipped to the bottom `pct` of the box (liquid fill).
            let pct_font = (box_h * 0.28).clamp(56.0, 120.0);
            let pct_num = format!("{}%", (pct * 100.0).round() as u32);
            // Single text run for number+% at one size: the fill then
            // crosses every glyph at the same height (a smaller baseline
            // % caught the fill early and looked displaced).
            let make_pct = |color: gpui_kit::Hsla| -> AnyElement {
                div()
                    .font_family("Poppins")
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(pct_font))
                    .text_color(color)
                    .child(pct_num.clone())
                    .into_any_element()
            };
            // Fill is relative to the text wrapper, whose height is the
            // Poppins cap height (0.72em) so glyph bottoms sit at the
            // wrapper bottom: fill % maps 1:1 onto glyph height (at 64%
            // the bottom ~64% of every glyph is primary).
            comp_box = comp_box.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .h(px(pct_font * 0.72))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .child(make_pct(rgb(255, 255, 255)))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .bottom_0()
                                            .h(relative(pct))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .absolute()
                                                    .left_0()
                                                    .right_0()
                                                    .bottom_0()
                                                    .h(px(pct_font * 0.72))
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(make_pct(primary)),
                                            ),
                                    ),
                            ),
                    ),
            );
            comp_box.into_any_element()
        } else if let Some(ref engine) = self.video_player {
            {
                let pv: AnyElement = super::VideoPlayer::new(
                    "app-video-player",
                    engine.clone(),
                    box_w,
                    box_h,
                )
                .poster(media.thumbnail_path.clone())
                .on_play_toggle(move |playing, _w, cx| {
                    app_for_player.update(cx, |this, cx| {
                        this.set_video_playing(playing, cx);
                    });
                })
                .into_any_element();
                // Fade the compressed output in over the compression
                // treatment's rectangle when it first appears.
                if let Some(ref out) = self.compression_output {
                    div()
                        .child(pv)
                        .with_animation(
                            ElementId::Name(
                                format!("out-fade-{}", out.temp_path.display()).into(),
                            ),
                            anim(450),
                            |el, delta| el.opacity(delta),
                        )
                        .into_any_element()
                } else {
                    pv
                }
            }
        } else if let Some(ref thumb) = media.thumbnail_path {
            // No container border here either: the Image's own rounded
            // clip is the single arc (a border inset arc doubles it).
            div()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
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

        let mut left_panel = div()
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
            .gap(px(12.0));
        // Animated bar collapse: header and timeline tween their
        // wrapper heights (measured natural heights) so the preview
        // area grows/shrinks smoothly instead of jumping. The header
        // belongs to the original file only (hidden during compression
        // and while the output is previewed); the timeline hides only
        // during compression and returns with the output preview.
        let header_h_cell = window
            .use_keyed_state(
                ElementId::Name("vid-header-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(36.0f32)),
            )
            .read(cx)
            .clone();
        let timeline_h_cell = window
            .use_keyed_state(
                ElementId::Name("vid-timeline-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(90.0f32)),
            )
            .read(cx)
            .clone();
        let bars_state = window.use_keyed_state(
            ElementId::Name("vid-bars-anim".into()),
            cx,
            |_w, _cx| BarsAnimState {
                header_visible: true,
                header_gen: 0,
                header_h: 36.0,
                header_animating: false,
                timeline_visible: true,
                timeline_gen: 0,
                timeline_h: 90.0,
                timeline_animating: false,
            },
        );
        let bs = *bars_state.read(cx);
        let want_header = !self.is_compressing && self.compression_output.is_none();
        let want_timeline = !self.is_compressing;
        let header_h_nat = header_h_cell.get().max(1.0);
        let timeline_h_nat = timeline_h_cell.get().max(1.0);
        let cur_header_h = if bs.header_animating {
            bs.header_h
        } else if bs.header_visible {
            header_h_nat
        } else {
            0.0
        };
        let cur_timeline_h = if bs.timeline_animating {
            bs.timeline_h
        } else if bs.timeline_visible {
            timeline_h_nat
        } else {
            0.0
        };
        let header_flipped = bs.header_visible != want_header;
        let timeline_flipped = bs.timeline_visible != want_timeline;
        let header_gen = if header_flipped {
            bs.header_gen + 1
        } else {
            bs.header_gen
        };
        let timeline_gen = if timeline_flipped {
            bs.timeline_gen + 1
        } else {
            bs.timeline_gen
        };
        if header_flipped || timeline_flipped {
            bars_state.update(cx, |s, _cx| {
                if header_flipped {
                    s.header_visible = want_header;
                    s.header_gen = header_gen;
                    s.header_h = cur_header_h;
                    s.header_animating = true;
                }
                if timeline_flipped {
                    s.timeline_visible = want_timeline;
                    s.timeline_gen = timeline_gen;
                    s.timeline_h = cur_timeline_h;
                    s.timeline_animating = true;
                }
            });
            if header_flipped {
                spawn_bar_height_animator(
                    bars_state.clone(),
                    true,
                    header_gen,
                    cur_header_h,
                    if want_header { header_h_nat } else { 0.0 },
                    cx,
                );
            }
            if timeline_flipped {
                spawn_bar_height_animator(
                    bars_state.clone(),
                    false,
                    timeline_gen,
                    cur_timeline_h,
                    if want_timeline { timeline_h_nat } else { 0.0 },
                    cx,
                );
            }
        }
        let header_disp_h = if header_flipped {
            cur_header_h
        } else if bs.header_animating {
            bs.header_h
        } else if want_header {
            header_h_nat
        } else {
            0.0
        };
        let timeline_disp_h = if timeline_flipped {
            cur_timeline_h
        } else if bs.timeline_animating {
            bs.timeline_h
        } else if want_timeline {
            timeline_h_nat
        } else {
            0.0
        };
        // Measurers only learn the natural height while the bar is
        // fully shown and idle (never a partial mid-animation height).
        let make_bar_measurer = |cell: Rc<Cell<f32>>, active: bool| -> AnyElement {
            let app_ent = app.clone();
            canvas(
                move |b, _w, cx| {
                    let h = f32::from(b.size.height);
                    if active && h > 1.0 && (cell.get() - h).abs() > 0.5 {
                        cell.set(h);
                        app_ent.update(cx, |_this, cx| cx.notify());
                    }
                    b
                },
                |_b, _p, _w, _cx| {},
            )
            .absolute()
            .inset_0()
            .into_any_element()
        };
        // Unmount once fully collapsed (mount again on expand): a bar
        // kept mounted at height 0 can stay unpainted after the clip
        // reopens (gpui-fast paint culling keyed by element path).
        let mount_header = want_header || bs.header_animating || header_flipped;
        let mut header_wrapped = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .h(px(header_disp_h.max(0.0)))
            .overflow_hidden();
        if mount_header {
            header_wrapped = header_wrapped
                .child(left_header)
                .child(make_bar_measurer(
                    header_h_cell.clone(),
                    want_header && !bs.header_animating && !header_flipped,
                ));
        }
        left_panel = left_panel.child(header_wrapped);
        left_panel = left_panel.child(
            div()
                .id("vid-preview-area")
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(preview_measurer)
                .child(preview_box),
        );
        let mount_timeline = want_timeline || bs.timeline_animating || timeline_flipped;
        let mut timeline_wrapped = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .h(px(timeline_disp_h.max(0.0)))
            .overflow_hidden();
        if mount_timeline {
            timeline_wrapped = timeline_wrapped
                .child(timeline_el)
                .child(make_bar_measurer(
                    timeline_h_cell.clone(),
                    want_timeline && !bs.timeline_animating && !timeline_flipped,
                ));
        }
        left_panel = left_panel.child(timeline_wrapped);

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
            layout = layout.child(self.render_full_info_modal(media, tokens, app, window, cx));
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
            // Progress lives in the preview box now (slideshow + big
            // filled %); the bottom bar keeps only Cancel, two-step
            // like Tauri: first click arms "Confirm Cancel" (solid,
            // auto-reverts after 5s), second click cancels and the
            // button shows a disabled "Cancelling…" while it lands.
            let (btn_label, btn_variant) = if self.is_cancelling {
                (
                    t_or("compression.cancelling", "Cancelling..."),
                    ButtonVariant::Solid,
                )
            } else if self.cancel_confirm_pending {
                (
                    t_or("compression.confirmCancel", "Confirm Cancel"),
                    ButtonVariant::Solid,
                )
            } else {
                (t_or("common.cancel", "Cancel"), ButtonVariant::Flat)
            };
            return div()
                .w_full()
                .opacity(self.cancel_btn_opacity)
                .child(
                    Button::new("vid-cancel-btn")
                        .size(ButtonSize::Md)
                        .variant(btn_variant)
                        .color(ButtonColor::Danger)
                        .full_width()
                        .label(btn_label)
                        .loading(self.is_cancelling)
                        .disabled(self.is_cancelling)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            if this.is_cancelling {
                                return;
                            }
                            if !this.cancel_confirm_pending {
                                this.set_cancel_confirm(true, cx);
                            } else {
                                this.confirm_cancel_compression(cx);
                            }
                        })),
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
                            this.display_progress = 0.0;
                            this.output_dims = None;
                            if let Some(ref src) = this.source_player {
                                this.video_player = Some(src.clone());
                            }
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

    /// One tab's content column (sections joined with spacing), built
    /// from already-fetched ffprobe data. Mirrors Tauri's per-tab
    /// displays in VideoInfo.tsx (Container/Video/Audio/Subtitles/
    /// Chapters/Metadata), field order included.
    fn info_tab_content(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        tab: &str,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();

        let info_row = |k: &str, v: String| {
            div()
                .w_full()
                .py(px(9.0))
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(12.0))
                .child(div().text_size(px(12.5)).text_color(muted).child(k.to_string()))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .max_w(px(340.0))
                        .overflow_hidden()
                        .child(v),
                )
        };

        let rows_col = |items: Vec<(String, String)>| {
            let mut col = div().w_full().flex().flex_col();
            for (i, (k, v)) in items.into_iter().enumerate() {
                if i > 0 {
                    col = col.child(Divider::horizontal());
                }
                col = col.child(info_row(&k, v));
            }
            col.into_any_element()
        };

        let start_case = |k: &str| -> String {
            k.split(|c| c == '_' || c == '-')
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let mut cs = w.chars();
                    match cs.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        };

        let empty_state = |text: String| {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(div().text_size(px(12.5)).text_color(muted).child(text))
                .into_any_element()
        };
        let heading = |text: String| {
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(primary)
                .child(text)
                .into_any_element()
        };

        let mut sections: Vec<AnyElement> = Vec::new();
        match tab {
            "video" => {
                if self.info_video_streams.is_empty() {
                    sections.push(empty_state("No video streams found".to_string()));
                }
                let n = self.info_video_streams.len();
                for (i, s) in self.info_video_streams.iter().enumerate() {
                    sections.push(heading(format!(
                        "{}{}",
                        t_or("mediaInfo.videoStream", "Video Stream"),
                        if n > 1 { format!(" {}", i + 1) } else { String::new() }
                    )));
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!(
                            "{} ({})",
                            s.codec,
                            if s.codec_long_name.is_empty() {
                                "Not Available"
                            } else {
                                &s.codec_long_name
                            }
                        ),
                    ));
                    if !s.profile.is_empty() {
                        items.push(("Profile".to_string(), s.profile.clone()));
                    }
                    items.push((
                        "Width".to_string(),
                        if s.width > 0 { format!("{}px", s.width) } else { "—".to_string() },
                    ));
                    items.push((
                        "Height".to_string(),
                        if s.height > 0 { format!("{}px", s.height) } else { "—".to_string() },
                    ));
                    if s.coded_width > 0
                        && s.coded_height > 0
                        && (s.coded_width != s.width || s.coded_height != s.height)
                    {
                        items.push(("Coded Width".to_string(), format!("{}px", s.coded_width)));
                        items.push(("Coded Height".to_string(), format!("{}px", s.coded_height)));
                    }
                    if !s.r_frame_rate.is_empty() {
                        items.push(("Frame Rate".to_string(), s.r_frame_rate.clone()));
                    }
                    if !s.avg_frame_rate.is_empty() {
                        items.push(("Avg Frame Rate".to_string(), s.avg_frame_rate.clone()));
                    }
                    if !s.pix_fmt.is_empty() {
                        items.push(("Pixel Format".to_string(), s.pix_fmt.clone()));
                    }
                    if let Some(v) = &s.color_space {
                        items.push(("Color Space".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_range {
                        items.push(("Color Range".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_primaries {
                        items.push(("Color Primaries".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_transfer {
                        items.push(("Color Transfer".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.chroma_location {
                        items.push(("Chroma Location".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.bit_rate {
                        items.push(("Bitrate".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.duration {
                        let shown = v
                            .parse::<f64>()
                            .map(format_duration)
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Duration".to_string(), shown));
                    }
                    if let Some(v) = &s.nb_frames {
                        items.push(("Total Frames".to_string(), v.clone()));
                    }
                    if let Some(v) = s.refs {
                        items.push(("Reference Frames".to_string(), v.to_string()));
                    }
                    if let Some(v) = s.gop_size {
                        items.push(("GOP Size".to_string(), v.to_string()));
                    }
                    if let Some(v) = s.level {
                        items.push(("Codec Level".to_string(), v.to_string()));
                    }
                    if !s.field_order.is_empty() && s.field_order != "progressive" {
                        items.push(("Field Order".to_string(), s.field_order.clone()));
                    }
                    if !s.time_base.is_empty() && s.time_base != "0/0" {
                        items.push(("Time Base".to_string(), s.time_base.clone()));
                    }
                    if let Some(r) = s.rotation {
                        if r != 0.0 {
                            items.push(("Rotation".to_string(), format!("{r}°")));
                        }
                    }
                    sections.push(rows_col(items));
                }
            }
            "audio" => {
                if self.info_audio_streams.is_empty() {
                    sections.push(empty_state("No audio streams found".to_string()));
                }
                let n = self.info_audio_streams.len();
                for (i, s) in self.info_audio_streams.iter().enumerate() {
                    sections.push(heading(format!(
                        "{}{}",
                        t_or("mediaInfo.audioStream", "Audio Stream"),
                        if n > 1 { format!(" {}", i + 1) } else { String::new() }
                    )));
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!(
                            "{} / {}",
                            if s.codec.is_empty() {
                                "Not Available".to_string()
                            } else {
                                s.codec.to_uppercase()
                            },
                            if s.codec_long_name.is_empty() {
                                "Not Available"
                            } else {
                                &s.codec_long_name
                            }
                        ),
                    ));
                    if let Some(v) = &s.profile {
                        items.push(("Profile".to_string(), v.clone()));
                    }
                    items.push((
                        "Channels".to_string(),
                        if s.channels.is_empty() { "—".to_string() } else { s.channels.clone() },
                    ));
                    if !s.channel_layout.is_empty() {
                        items.push(("Channel Layout".to_string(), s.channel_layout.clone()));
                    }
                    if !s.sample_rate.is_empty() {
                        items.push(("Sample Rate".to_string(), format!("{} Hz", s.sample_rate)));
                    }
                    if let Some(v) = &s.sample_fmt {
                        items.push(("Sample Format".to_string(), v.clone()));
                    }
                    if let Some(v) = s.bits_per_sample {
                        items.push(("Bits Per Sample".to_string(), v.to_string()));
                    }
                    if let Some(v) = &s.bit_rate {
                        let shown = v
                            .parse::<u64>()
                            .map(|b| format!("{} kbps", b / 1000))
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Bitrate".to_string(), shown));
                    }
                    if let Some(v) = &s.duration {
                        let shown = v
                            .parse::<f64>()
                            .map(format_duration)
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Duration".to_string(), shown));
                    }
                    if let Some(v) = &s.language {
                        items.push(("Language".to_string(), v.clone()));
                    }
                    if let Some(tags) = &s.tags {
                        if !tags.is_empty() {
                            items.push(("Metadata Tags".to_string(), " ".to_string()));
                            for (k, v) in tags {
                                items.push((start_case(k), v.clone()));
                            }
                        }
                    }
                    sections.push(rows_col(items));
                }
            }
            "subtitles" => {
                if self.info_subtitle_streams.is_empty() {
                    sections.push(empty_state("No subtitle streams found".to_string()));
                }
                for (i, s) in self.info_subtitle_streams.iter().enumerate() {
                    // Tauri always interpolates the number (the locale
                    // string is "Subtitle Stream {{number}}").
                    let num = (i + 1).to_string();
                    sections.push(heading(t_fmt(
                        "mediaInfo.subtitleStream",
                        "Subtitle Stream {{number}}",
                        &[("number", num.as_str())],
                    )));
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!("{} ({})", s.codec, s.codec_long_name),
                    ));
                    if let Some(v) = &s.language {
                        items.push(("Language".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.title {
                        items.push(("Title".to_string(), v.clone()));
                    }
                    let d = &s.disposition;
                    let mut flags: Vec<&str> = Vec::new();
                    if d.default {
                        flags.push("Default");
                    }
                    if d.forced {
                        flags.push("Forced");
                    }
                    if d.attached_pic {
                        flags.push("Attached Picture");
                    }
                    if d.comment {
                        flags.push("Comment");
                    }
                    if d.karaoke {
                        flags.push("Karaoke");
                    }
                    if d.lyrics {
                        flags.push("Lyrics");
                    }
                    if !flags.is_empty() {
                        items.push(("Disposition".to_string(), flags.join(", ")));
                    }
                    sections.push(rows_col(items));
                }
            }
            "chapters" => {
                if self.info_chapters.is_empty() {
                    sections.push(empty_state("No chapters found".to_string()));
                }
                for (i, ch) in self.info_chapters.iter().enumerate() {
                    let mut head = div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(12.0))
                        .child(heading(format!(
                            "{}{}",
                            t_fmt(
                                "mediaInfo.chapter",
                                "Chapter {{number}}",
                                &[("number", (i + 1).to_string().as_str())],
                            ),
                            if ch.id != 0 {
                                format!(" (#{})", ch.id)
                            } else {
                                String::new()
                            }
                        )));
                    if let Some(title) = &ch.title {
                        head = head.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(muted)
                                .max_w(px(260.0))
                                .overflow_hidden()
                                .child(title.clone()),
                        );
                    }
                    sections.push(head.into_any_element());
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push(("Start".to_string(), format!("{:.2}s", ch.start)));
                    items.push(("End".to_string(), format!("{:.2}s", ch.end)));
                    items.push((
                        "Duration".to_string(),
                        format_duration(ch.end - ch.start),
                    ));
                    if !ch.time_base.is_empty() && ch.time_base != "0/0" {
                        items.push(("Time Base".to_string(), ch.time_base.clone()));
                    }
                    sections.push(rows_col(items));
                }
            }
            "metadata" => {
                let tags: Vec<(String, String)> = self
                    .info_container
                    .as_ref()
                    .and_then(|c| c.tags.clone())
                    .unwrap_or_default();
                if tags.is_empty() {
                    sections.push(empty_state("No metadata found".to_string()));
                } else {
                    let items: Vec<(String, String)> = tags
                        .into_iter()
                        .map(|(k, v)| (start_case(&k), v))
                        .collect();
                    sections.push(rows_col(items));
                }
            }
            _ => {
                // Container tab (default). Falls back to the probed
                // basics until/if container ffprobe data is unavailable.
                if let Some(info) = &self.info_container {
                    let mut items: Vec<(String, String)> = Vec::new();
                    if !info.filename.is_empty() {
                        items.push(("Full Path".to_string(), info.filename.clone()));
                    }
                    if !info.format_name.is_empty() {
                        items.push(("Format Name".to_string(), info.format_name.clone()));
                    }
                    if !info.format_long_name.is_empty() {
                        items.push(("Format".to_string(), info.format_long_name.clone()));
                    }
                    if let Some(d) = info.duration {
                        items.push(("Duration".to_string(), format_duration(d)));
                    }
                    if info.size > 0 {
                        items.push(("Size".to_string(), format_bytes(info.size)));
                    }
                    if let Some(br) = info.bit_rate {
                        items.push(("Bitrate".to_string(), format!("{} kbps", br / 1000)));
                    }
                    if info.nb_streams > 0 {
                        items.push(("Total Streams".to_string(), info.nb_streams.to_string()));
                    }
                    sections.push(rows_col(items));
                } else {
                    sections.push(rows_col(vec![
                        ("File name".to_string(), media.file_name.clone()),
                        (
                            "Path".to_string(),
                            media.path.to_string_lossy().to_string(),
                        ),
                        ("Size".to_string(), format_bytes(media.size_bytes)),
                        (
                            "Dimensions".to_string(),
                            match (media.width, media.height) {
                                (Some(w), Some(h)) => format!("{w} × {h}"),
                                _ => "Unknown".to_string(),
                            },
                        ),
                        (
                            "Duration".to_string(),
                            media
                                .duration_secs
                                .map(format_duration)
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                        (
                            "Frame rate".to_string(),
                            media
                                .fps
                                .map(|f| format!("{f:.2} fps"))
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                        (
                            "Video codec".to_string(),
                            media
                                .video_codec
                                .clone()
                                .unwrap_or_else(|| "None".to_string()),
                        ),
                        (
                            "Audio codec".to_string(),
                            media
                                .audio_codec
                                .clone()
                                .unwrap_or_else(|| "None".to_string()),
                        ),
                        (
                            "Bitrate".to_string(),
                            media
                                .bitrate_bps
                                .map(|b| format!("{} kbps", b / 1000))
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                    ]));
                }
            }
        }

        let mut col = div().w_full().flex().flex_col().gap(px(18.0));
        for section in sections {
            col = col.child(section);
        }
        col.into_any_element()
    }

    fn render_full_info_modal(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        const INFO_TABS: [&str; 6] =
            ["container", "video", "audio", "subtitles", "chapters", "metadata"];
        let tab = self.info_tab.to_string();
        let idx = INFO_TABS.iter().position(|t| *t == tab).unwrap_or(0);

        // Height-animation state (SlidingPanels pattern): per-tab
        // measured heights + a generation counter bumped on tab switch
        // so the body height tweens instead of jumping.
        let state_id = ElementId::NamedChild(
            Arc::new(ElementId::Name("vid-full-info-modal".into())),
            "info-anim-state".into(),
        );
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| InfoAnimState {
            last_idx: idx,
            from_h: 0.0,
            gen: 0,
            heights: (0..INFO_TABS.len()).map(|_| Rc::new(Cell::new(0.0))).collect(),
        });
        let (from_h, gen, heights) = state.update(cx, |st, _cx| {
            while st.heights.len() < INFO_TABS.len() {
                st.heights.push(Rc::new(Cell::new(0.0)));
            }
            if st.last_idx != idx {
                st.from_h = st.heights.get(st.last_idx).map(|c| c.get()).unwrap_or(0.0);
                st.last_idx = idx;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.from_h, st.gen, st.heights.clone())
        });

        // Wrap a panel with a canvas measurer recording its height.
        let measured = |panel: AnyElement, panel_idx: usize| {
            let h_cell = heights[panel_idx].clone();
            div()
                .relative()
                .w_full()
                .child(panel)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let h = f32::from(bounds.size.height);
                            if h > 1.0 {
                                h_cell.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        };

        let active_content: AnyElement = if self.info_loading {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(Spinner::new("vid-info-spinner").size(SpinnerSize::Sm))
                .into_any_element()
        } else if let Some(err) = &self.info_error {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(muted)
                        .child(err.clone()),
                )
                .into_any_element()
        } else {
            self.info_tab_content(media, tokens, &tab)
        };
        let active_el = measured(active_content, idx);

        // Pre-measure ALL inactive tabs off-canvas so their heights
        // are known before the first switch (SlidingPanels pattern);
        // unfetched tabs re-measure automatically once their
        // prefetched data lands and this view re-renders.
        let mut hidden_measurers: Vec<AnyElement> = Vec::new();
        for (i, t) in INFO_TABS.iter().enumerate() {
            if i == idx {
                continue;
            }
            hidden_measurers.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(10000.0))
                    .w_full()
                    .opacity(0.0)
                    .child(measured(self.info_tab_content(media, tokens, t), i))
                    .into_any_element(),
            );
        }

        let animated_body: AnyElement = if gen > 0 {
            let h_target_cell = heights[idx].clone();
            let fade_child = div()
                .w_full()
                .child(active_el)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("vid-full-info-modal".into())),
                        format!("info-panel-x-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| el.opacity(delta),
                );
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(fade_child)
                .children(hidden_measurers)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("vid-full-info-modal".into())),
                        format!("info-panel-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| {
                        // Hold at from_h until the target panel has
                        // been measured (first switch to a tab whose
                        // pre-measure raced its data arrival) instead
                        // of jumping to natural height for a frame.
                        let measured = h_target_cell.get();
                        let live_to = if measured > 1.0 {
                            measured.min(420.0)
                        } else {
                            from_h
                        };
                        if from_h > 1.0 && delta < 0.999 {
                            let h = from_h + (live_to - from_h) * delta;
                            el.h(px(h))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(active_el)
                .children(hidden_measurers)
                .into_any_element()
        };

        let body: AnyElement = div()
            .id("vid-info-scroll")
            .w_full()
            .max_h(px(420.0))
            .overflow_y_scroll()
            .child(animated_body)
            .into_any_element();

        let app_for_info_tabs = cx.entity().clone();
        let tabs = Tabs::new(
            "vid-info-tabs",
            vec![
                TabItem::new("container", t_or("mediaInfo.tabs.container", "Container")),
                TabItem::new("video", t_or("mediaInfo.tabs.video", "Video")),
                TabItem::new("audio", t_or("mediaInfo.tabs.audio", "Audio")),
                TabItem::new(
                    "subtitles",
                    t_or("mediaInfo.tabs.subtitles", "Subtitles"),
                ),
                TabItem::new("chapters", t_or("mediaInfo.tabs.chapters", "Chapters")),
                TabItem::new("metadata", t_or("mediaInfo.tabs.metadata", "Metadata")),
            ],
        )
        .selected_key(self.info_tab.clone())
        .on_change(move |key: SharedString, _w, cx| {
            app_for_info_tabs.update(cx, |this, cx| {
                this.info_tab = key;
                this.fetch_info_tab(cx);
            });
        });

        Modal::new("vid-full-info-modal", true)
            .max_width(560.0)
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
                    .px(px(6.0))
                    .py(px(4.0))
                    .flex()
                    .flex_col()
                    .child(ModalHeader::new().child("Media Info"))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .mt(px(14.0))
                            .child(tabs),
                    )
                    .child(ModalBody::new().child(body)),
            )
            .into_any_element()
    }
}

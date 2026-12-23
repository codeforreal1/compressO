//! Interactive Video Timeline Gallery page — demonstrates playback scrubbing,
//! waveform rendering, multi-segment trimming, dynamic watermark ranges, clip markers,
//! cursor-anchored zoom, magnetic snapping, and undo/redo.

use std::time::Duration;

use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Styled, Window,
};

use crate::ui::tokens::ThemeTokens;
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, OverlayRange, Switch, TimelineModel,
    VideoTimeline,
};

use super::section_card;

fn synthetic_waveform(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| {
            let t = i as f32 / samples as f32;
            let env = (t * std::f32::consts::PI * 3.0).sin().abs() * 0.65 + 0.25;
            let detail = ((i as f32 * 0.43).sin().abs() * 0.55 + (i as f32 * 1.17).cos().abs() * 0.45);
            (env * detail).clamp(0.08, 0.98)
        })
        .collect()
}

pub fn render_timeline_section(
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();

    let tl_state = window.use_keyed_state(
        ElementId::Name("gallery-video-timeline-model".into()),
        cx,
        |_w, _cx| {
            let mut m = TimelineModel::new(45.0);
            m.waveform_chunk_secs = 45.0;
            m.set_waveform_chunk(0, 240.0 / 45.0, synthetic_waveform(240));
            m.clip_markers = vec![15.0, 30.0];
            m.show_trim_track = true;
            m.show_overlay_track = true;
            m.overlays = vec![
                OverlayRange {
                    id: "ov-logo".to_string(),
                    label: "Logo Watermark".to_string(),
                    start: 3.0,
                    end: 18.0,
                    color_rgb: Some((168, 85, 247)),
                },
                OverlayRange {
                    id: "ov-cta".to_string(),
                    label: "Subscribe Banner".to_string(),
                    start: 25.0,
                    end: 40.0,
                    color_rgb: Some((14, 165, 233)),
                },
            ];
            m
        },
    );

    let snap = tl_state.read(cx).clone();
    let st_trim = tl_state.clone();
    let st_ov = tl_state.clone();
    let st_markers = tl_state.clone();
    let st_add_wm = tl_state.clone();
    let st_play_loop = tl_state.clone();

    let controls_bar = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Switch::new("gal-tl-trim-sw")
                                .checked(snap.show_trim_track)
                                .on_change(move |v, _w, cx| {
                                    st_trim.update(cx, |m, cx| {
                                        m.show_trim_track = v;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(div().text_size(px(12.0)).text_color(fg).child("Trim Track")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Switch::new("gal-tl-ov-sw")
                                .checked(snap.show_overlay_track)
                                .on_change(move |v, _w, cx| {
                                    st_ov.update(cx, |m, cx| {
                                        m.show_overlay_track = v;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(fg)
                                .child("Dynamic Watermark Track"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Switch::new("gal-tl-mk-sw")
                                .checked(!snap.clip_markers.is_empty())
                                .on_change(move |v, _w, cx| {
                                    st_markers.update(cx, |m, cx| {
                                        m.clip_markers = if v { vec![15.0, 30.0] } else { vec![] };
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(div().text_size(px(12.0)).text_color(fg).child("Clip Markers")),
                ),
        )
        .child(
            Button::new("gal-tl-add-wm")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .color(ButtonColor::Primary)
                .label("+ Add Watermark Range")
                .on_click(move |_ev, _w, cx| {
                    st_add_wm.update(cx, |m, cx| {
                        let start = m.current_time;
                        let end = (start + 8.0).min(m.duration);
                        let n = m.overlays.len() + 1;
                        m.add_overlay(format!("Watermark #{n}"), start, end);
                        cx.notify();
                    });
                }),
        );

    let timeline = VideoTimeline::new("gallery-video-timeline", tl_state.clone()).on_play_toggle(
        move |playing, _w, cx| {
            if !playing {
                return;
            }
            let st_tick = st_play_loop.clone();
            cx.spawn(async move |cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let keep_going = cx.update(|cx| {
                    st_tick.update(cx, |m, cx| {
                        if !m.is_playing {
                            return false;
                        }
                        let ended = m.tick(0.033, true);
                        cx.notify();
                        !ended
                    })
                });
                if !keep_going {
                    break;
                }
            })
            .detach();
        },
    );

    let segments_summary: String = snap
        .trim_segments
        .iter()
        .enumerate()
        .map(|(i, s)| format!("#{} [{:.1}s → {:.1}s]", i + 1, s.start, s.end))
        .collect::<Vec<_>>()
        .join("   •   ");

    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child("Video Timeline"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("Multi-track GPU timeline: waveform, multi-segment trim, dynamic watermark ranges, zoom/pan, magnetic snapping, and undo/redo."),
                ),
        )
        .child(
            section_card(tokens, "Interactive Multi-Track Timeline").child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(controls_bar)
                    .child(timeline)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(muted)
                                    .child("Tips: Drag ruler to scrub • Double-click a trim segment (or click Split) to cut • Drag handles or segment bodies (hold ⌥ to bypass snap) • ⌘+Scroll to zoom • Two-finger swipe to pan."),
                            )
                            .child(
                                div()
                                    .font_family("Menlo")
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(format!("Kept segments: {segments_summary}")),
                            ),
                    ),
            ),
        )
        .into_any_element()
}

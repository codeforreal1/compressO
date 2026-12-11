//! CompressO `VideoTimeline` — native GPUI multi-track timeline for playback scrubbing,
//! multi-segment trimming, audio waveform visualization, clip split markers, and dynamic
//! watermark / timed overlay ranges.
//!
//! Upgrades over Tauri's `@xzdarcy/react-timeline-editor`:
//! - Cursor-anchored zoom (`1x`–`20x`) + two-finger horizontal pan + Fit-to-View.
//! - Window-level drag capture so dragging playhead, trim handles, or watermark ranges
//!   never drops when the pointer leaves the track.
//! - Magnetic snapping to playhead, segment edges, overlay edges, and clip markers with a
//!   live snap guide line and floating timecode pill while dragging.
//! - Multi-track architecture: Waveform/Boundary lane + Trim lane + Dynamic Overlay/Watermark lane.
//! - Full undo/redo (`Cmd+Z` / `Cmd+Shift+Z`) and keyboard shortcuts (`Space`, `S`, `I`, `O`, `←/→`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    bounds, canvas, div, fill, point, px, size, AnyElement, Bounds, ElementId, Entity, FontWeight,
    Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::button::{Button, ButtonColor, ButtonSize, ButtonVariant};
use super::glass::glass_border;
use super::icons::CompressoIconName;
use super::popover::Popover;
use super::shortcut_hint::ShortcutHint;
use super::timeline_model::{
    format_timecode, TimelineDrag, TimelineModel, TimelineSelection,
};
use super::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_700, ZINC_800, ZINC_900};
use super::tooltip::Tooltip;

const RULER_H: f32 = 24.0;
const WAVEFORM_H: f32 = 34.0;
const TRIM_H: f32 = 36.0;
const OVERLAY_H: f32 = 32.0;
const HANDLE_HIT_W: f32 = 10.0;
const SNAP_THRESHOLD_PX: f32 = 7.0;

#[derive(IntoElement)]
pub struct VideoTimeline {
    id: ElementId,
    state: Entity<TimelineModel>,
    on_seek: Option<Rc<dyn Fn(f64, &mut Window, &mut gpui_kit::App)>>,
    on_play_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
    on_mute_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
    on_change: Option<Rc<dyn Fn(&TimelineModel, &mut Window, &mut gpui_kit::App)>>,
}

impl VideoTimeline {
    pub fn new(id: impl Into<ElementId>, state: Entity<TimelineModel>) -> Self {
        Self {
            id: id.into(),
            state,
            on_seek: None,
            on_play_toggle: None,
            on_mute_toggle: None,
            on_change: None,
        }
    }

    pub fn on_seek(mut self, f: impl Fn(f64, &mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(f));
        self
    }

    pub fn on_play_toggle(
        mut self,
        f: impl Fn(bool, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_play_toggle = Some(Rc::new(f));
        self
    }

    pub fn on_mute_toggle(
        mut self,
        f: impl Fn(bool, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_mute_toggle = Some(Rc::new(f));
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn(&TimelineModel, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for VideoTimeline {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let border = glass_border(tokens.dark);
        let surface_bg = if tokens.dark {
            rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, 0.72)
        } else {
            rgba(WHITE1.0, WHITE1.1, WHITE1.2, 0.85)
        };
        let track_bg = if tokens.dark {
            rgba(14, 14, 17, 0.82)
        } else {
            rgba(244, 244, 245, 0.9)
        };

        let model = self.state.read(cx).clone();
        let track_bounds_cell = window
            .use_keyed_state(
                ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "track-bounds".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(Bounds::<Pixels>::default())),
            )
            .read(cx)
            .clone();

        // Register window-level mouse move & mouse up listeners for rock-solid drag capture.
        let is_dragging = model.drag != TimelineDrag::None;
        if is_dragging {
            let st_move = self.state.clone();
            let bounds_move = track_bounds_cell.clone();
            let cb_seek_move = self.on_seek.clone();
            let cb_change_move = self.on_change.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, w, cx| {
                let tb = bounds_move.get();
                let track_w = f32::from(tb.size.width);
                if track_w <= 1.0 {
                    return;
                }
                let local_x = f32::from(ev.position.x - tb.origin.x);
                let alt_held = ev.modifiers.alt;

                let mut seek_out: Option<f64> = None;
                let mut changed = false;
                st_move.update(cx, |m, cx| {
                    let raw_t = m.x_to_time(local_x, track_w);
                    match m.drag.clone() {
                        TimelineDrag::None => return,
                        TimelineDrag::Playhead => {
                            let (t, snapped) = if alt_held {
                                (raw_t, false)
                            } else {
                                m.snap_time(raw_t, track_w, SNAP_THRESHOLD_PX, None)
                            };
                            m.current_time = t.clamp(0.0, m.duration);
                            m.active_snap_time = snapped.then_some(t);
                            seek_out = Some(m.current_time);
                        }
                        TimelineDrag::TrimStart { id } => {
                            let (t, snapped) = if alt_held {
                                (raw_t, false)
                            } else {
                                m.snap_time(raw_t, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.set_trim_start(&id, t);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                        TimelineDrag::TrimEnd { id } => {
                            let (t, snapped) = if alt_held {
                                (raw_t, false)
                            } else {
                                m.snap_time(raw_t, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.set_trim_end(&id, t);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                        TimelineDrag::TrimBody {
                            id,
                            grab_offset_s,
                            span_s,
                        } => {
                            let candidate_start = raw_t - grab_offset_s;
                            let (t, snapped) = if alt_held {
                                (candidate_start, false)
                            } else {
                                m.snap_time(candidate_start, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.move_trim_body(&id, t, span_s);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                        TimelineDrag::OverlayStart { id } => {
                            let (t, snapped) = if alt_held {
                                (raw_t, false)
                            } else {
                                m.snap_time(raw_t, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.set_overlay_start(&id, t);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                        TimelineDrag::OverlayEnd { id } => {
                            let (t, snapped) = if alt_held {
                                (raw_t, false)
                            } else {
                                m.snap_time(raw_t, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.set_overlay_end(&id, t);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                        TimelineDrag::OverlayBody {
                            id,
                            grab_offset_s,
                            span_s,
                        } => {
                            let candidate_start = raw_t - grab_offset_s;
                            let (t, snapped) = if alt_held {
                                (candidate_start, false)
                            } else {
                                m.snap_time(candidate_start, track_w, SNAP_THRESHOLD_PX, Some(&id))
                            };
                            m.move_overlay_body(&id, t, span_s);
                            m.active_snap_time = snapped.then_some(t);
                            changed = true;
                        }
                    }
                    cx.notify();
                });

                if let Some(t) = seek_out {
                    if let Some(ref cb) = cb_seek_move {
                        cb(t, w, cx);
                    }
                }
                if changed {
                    if let Some(ref cb) = cb_change_move {
                        let snap = st_move.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            });

            let st_up = self.state.clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                st_up.update(cx, |m, cx| {
                    if m.drag != TimelineDrag::None {
                        m.drag = TimelineDrag::None;
                        m.active_snap_time = None;
                        cx.notify();
                    }
                });
            });
        }

        // -------------------------------------------------------------------
        // Toolbar (Transport + Trim tools + Zoom + Shortcuts popover)
        // -------------------------------------------------------------------
        let st_play = self.state.clone();
        let cb_play = self.on_play_toggle.clone();
        let play_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-play-tip".into()),
            if model.is_playing { "Pause" } else { "Play" },
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-play".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(
                if model.is_playing {
                    CompressoIconName::Pause
                } else {
                    CompressoIconName::Play
                },
                14.0,
            )
            .on_click(move |_ev, w, cx| {
                let next_playing = st_play.update(cx, |m, cx| {
                    if !m.is_playing && m.current_time >= m.duration - 0.02 {
                        m.current_time = 0.0;
                    }
                    m.is_playing = !m.is_playing;
                    cx.notify();
                    m.is_playing
                });
                if let Some(ref cb) = cb_play {
                    cb(next_playing, w, cx);
                }
            }),
        );

        // Mute/unmute lives here in the timeline toolbar (the only place
        // for transport controls) — not on the player, not in the header.
        let st_mute = self.state.clone();
        let cb_mute = self.on_mute_toggle.clone();
        let has_audio = model.has_audio;
        let is_muted = model.is_muted;
        let mute_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-mute-tip".into()),
            if !has_audio {
                "No audio track"
            } else if is_muted {
                "Unmute"
            } else {
                "Mute"
            },
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-mute".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(
                if is_muted || !has_audio {
                    CompressoIconName::AudioMuted
                } else {
                    CompressoIconName::Audio
                },
                14.0,
            )
            .disabled(!has_audio)
            .on_click(move |_ev, w, cx| {
                let next = st_mute.update(cx, |m, cx| {
                    m.is_muted = !m.is_muted;
                    cx.notify();
                    m.is_muted
                });
                if let Some(ref cb) = cb_mute {
                    cb(next, w, cx);
                }
            }),
        );

        let time_readout = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .font_family("Menlo")
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format_timecode(model.current_time, true)),
            )
            .child(div().text_size(px(11.0)).text_color(muted).child("/"))
            .child(
                div()
                    .font_family("Menlo")
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(format_timecode(model.duration, true)),
            );

        let kept_badge: Option<AnyElement> = if model.is_trimmed() {
            Some(
                div()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(999.0))
                    .bg(primary.opacity(0.16))
                    .border_1()
                    .border_color(primary.opacity(0.35))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(primary)
                    .child(format!("Kept {}", format_timecode(model.kept_duration(), true)))
                    .into_any_element(),
            )
        } else {
            None
        };

        let st_split = self.state.clone();
        let cb_split = self.on_change.clone();
        let split_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-split-tip".into()),
            "Split at playhead (S)",
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-split".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(CompressoIconName::Scissors, 13.0)
            .on_click(move |_ev, w, cx| {
                let did = st_split.update(cx, |m, cx| {
                    let ok = m.split_trim_at(m.current_time);
                    if ok {
                        cx.notify();
                    }
                    ok
                });
                if did {
                    if let Some(ref cb) = cb_split {
                        let snap = st_split.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            }),
        );

        let can_delete = match &model.selection {
            TimelineSelection::Trim(_) => model.trim_segments.len() > 1,
            TimelineSelection::Overlay(_) => true,
            TimelineSelection::None => false,
        };
        let st_del = self.state.clone();
        let cb_del = self.on_change.clone();
        let del_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-del-tip".into()),
            "Delete selected",
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-del".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .color(ButtonColor::Danger)
            .icon_only()
            .icon(CompressoIconName::Trash, 13.0)
            .disabled(!can_delete)
            .on_click(move |_ev, w, cx| {
                let did = st_del.update(cx, |m, cx| {
                    let ok = m.delete_selected();
                    if ok {
                        cx.notify();
                    }
                    ok
                });
                if did {
                    if let Some(ref cb) = cb_del {
                        let snap = st_del.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            }),
        );

        let st_undo = self.state.clone();
        let cb_undo = self.on_change.clone();
        let undo_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-undo-tip".into()),
            "Undo (⌘Z)",
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-undo".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(CompressoIconName::Undo, 13.0)
            .disabled(!model.can_undo())
            .on_click(move |_ev, w, cx| {
                let did = st_undo.update(cx, |m, cx| {
                    let ok = m.undo();
                    if ok {
                        cx.notify();
                    }
                    ok
                });
                if did {
                    if let Some(ref cb) = cb_undo {
                        let snap = st_undo.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            }),
        );

        let st_redo = self.state.clone();
        let cb_redo = self.on_change.clone();
        let redo_btn = Tooltip::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-redo-tip".into()),
            "Redo (⇧⌘Z)",
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-redo".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(CompressoIconName::Redo, 13.0)
            .disabled(!model.can_redo())
            .on_click(move |_ev, w, cx| {
                let did = st_redo.update(cx, |m, cx| {
                    let ok = m.redo();
                    if ok {
                        cx.notify();
                    }
                    ok
                });
                if did {
                    if let Some(ref cb) = cb_redo {
                        let snap = st_redo.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            }),
        );

        let st_zout = self.state.clone();
        let st_zfit = self.state.clone();
        let st_zin = self.state.clone();
        let zoom_bg = if tokens.dark {
            rgba(255, 255, 255, 0.05)
        } else {
            rgba(0, 0, 0, 0.04)
        };
        let zoom_hover = if tokens.dark {
            rgba(255, 255, 255, 0.10)
        } else {
            rgba(0, 0, 0, 0.08)
        };
        let zoom_div_color = border;
        let can_zout = model.zoom > 1.01;
        let can_zin = model.zoom < 19.9;

        let zoom_controls = div()
            .h(px(24.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(border)
            .bg(zoom_bg)
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_center()
            .child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "tl-zout".into(),
                    ))
                    .w(px(24.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if can_zout { fg } else { muted.opacity(0.4) })
                    .when(can_zout, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(zoom_hover))
                            .on_click(move |_ev, _w, cx| {
                                st_zout.update(cx, |m, cx| {
                                    let next = (m.zoom / 1.5).max(1.0);
                                    m.set_zoom_anchored(next, 0.5);
                                    cx.notify();
                                });
                            })
                    })
                    .child("−"),
            )
            .child(div().w(px(1.0)).h(px(14.0)).bg(zoom_div_color))
            .child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "tl-zfit".into(),
                    ))
                    .px(px(7.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(zoom_hover))
                    .font_family("Menlo")
                    .text_size(px(10.5))
                    .text_color(fg)
                    .on_click(move |_ev, _w, cx| {
                        st_zfit.update(cx, |m, cx| {
                            m.fit_to_view();
                            cx.notify();
                        });
                    })
                    .child(format!("{:.1}x", model.zoom)),
            )
            .child(div().w(px(1.0)).h(px(14.0)).bg(zoom_div_color))
            .child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "tl-zin".into(),
                    ))
                    .w(px(24.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if can_zin { fg } else { muted.opacity(0.4) })
                    .when(can_zin, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(zoom_hover))
                            .on_click(move |_ev, _w, cx| {
                                st_zin.update(cx, |m, cx| {
                                    let next = (m.zoom * 1.5).min(20.0);
                                    m.set_zoom_anchored(next, 0.5);
                                    cx.notify();
                                });
                            })
                    })
                    .child("+"),
            );

        let show_edit_help = model.show_trim_track;
        let shortcuts_popover = Popover::new(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tl-help".into()),
            Button::new(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-help-btn".into(),
            ))
            .size(ButtonSize::Xs)
            .variant(ButtonVariant::Light)
            .icon_only()
            .icon(CompressoIconName::Info, 13.0),
            div()
                .w(px(230.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child("Timeline Shortcuts"),
                )
                .child(shortcut_row("Play / Pause", "Space", muted))
                .child(shortcut_row("Mute / Unmute", "M", muted))
                .child(shortcut_row("Seek -3s / +3s", "← / →", muted))
                .when(show_edit_help, |el| {
                    el.child(shortcut_row("Split segment", "S", muted))
                        .child(shortcut_row("Set In / Out", "I / O", muted))
                        .child(shortcut_row("Disable snap", "⌥", muted))
                })
                .child(shortcut_row("Zoom", "⌘ Scroll", muted))
                .when(show_edit_help, |el| {
                    el.child(shortcut_row("Undo / Redo", "⌘ Z", muted))
                }),
        )
        .width(248.0);

        // Play + mute grouped tight (small gap between the pair);
        // the group keeps the standard 10px gap to the time readout.
        let transport_group = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(play_btn)
            .child(mute_btn);
        let mut left_toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(transport_group)
            .child(time_readout);
        if let Some(badge) = kept_badge {
            left_toolbar = left_toolbar.child(badge);
        }

        let mut right_toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0));
        // Editing tools (split / delete / undo / redo / reset) only exist in the trim timeline;
        // plain playback stays read-only with just play, time, zoom and help.
        if model.show_trim_track {
            right_toolbar = right_toolbar
                .child(split_btn)
                .child(del_btn)
                .child(undo_btn)
                .child(redo_btn);
            if model.is_trimmed() {
                let st_reset = self.state.clone();
                let cb_reset = self.on_change.clone();
                right_toolbar = right_toolbar.child(Tooltip::new(
                    ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "tl-reset-tip".into(),
                    ),
                    "Reset trim",
                    Button::new(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "tl-reset".into(),
                    ))
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::RotateLeft, 13.0)
                    .on_click(move |_ev, w, cx| {
                        st_reset.update(cx, |m, cx| {
                            m.reset_trim();
                            cx.notify();
                        });
                        if let Some(ref cb) = cb_reset {
                            let snap = st_reset.read(cx).clone();
                            cb(&snap, w, cx);
                        }
                    }),
                ));
            }
        }
        right_toolbar = right_toolbar.child(zoom_controls).child(shortcuts_popover);

        let toolbar = div()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .border_b_1()
            .border_color(border)
            .child(left_toolbar)
            .child(right_toolbar);

        // -------------------------------------------------------------------
        // Track Stack (Ruler + Waveform + Trim + Optional Dynamic Overlay)
        // -------------------------------------------------------------------
        let track_h = RULER_H
            + WAVEFORM_H
            + if model.show_trim_track { TRIM_H } else { 0.0 }
            + if model.show_overlay_track {
                OVERLAY_H
            } else {
                0.0
            };

        let tb_for_paint = track_bounds_cell.clone();
        let model_for_paint = model.clone();
        let dark = tokens.dark;
        let track_canvas = canvas(
            move |b, w, _cx| {
                let prev = tb_for_paint.get();
                if (f32::from(b.size.width) - f32::from(prev.size.width)).abs() > 0.5
                    || (f32::from(b.origin.x) - f32::from(prev.origin.x)).abs() > 0.5
                {
                    tb_for_paint.set(b);
                    w.refresh();
                } else {
                    tb_for_paint.set(b);
                }
                b
            },
            move |b, _pre, window, _cx| {
                paint_timeline_canvas(window, b, &model_for_paint, dark, primary, muted);
            },
        )
        .w_full()
        .h(px(track_h));

        // Ruler labels overlay (only rendered once real track width is known so labels align 1:1 with canvas ticks)
        let tb_now = track_bounds_cell.get();
        let track_w = f32::from(tb_now.size.width);
        let mut ruler_labels = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(RULER_H));
        if track_w > 1.0 {
            let step = model.ruler_step_seconds(track_w);
            let vis_end = (model.scroll_start + model.visible_duration()).min(model.duration);
            let first_tick = (model.scroll_start / step).ceil() * step;
            let mut t = first_tick;
            let mut guard_count = 0;
            while t <= vis_end + 1e-6 && guard_count < 64 {
                let x = model.time_to_x(t, track_w);
                if x >= 2.0 && x <= track_w - 36.0 {
                    ruler_labels = ruler_labels.child(
                        div()
                            .absolute()
                            .left(px(x + 4.0))
                            .top(px(4.0))
                            .font_family("Menlo")
                            .text_size(px(10.0))
                            .text_color(muted)
                            .child(format_timecode(t, step < 1.0)),
                    );
                }
                t += step;
                guard_count += 1;
            }
        }

        // No duration pill on the waveform track: the toolbar time
        // readout above already shows current / total time.

        // Segment & Overlay text labels + cursor hit-zones (only for visible handles!)
        let mut labels_layer = div().absolute().inset_0();
        if track_w > 1.0 && model.show_trim_track {
            let trim_top = RULER_H + WAVEFORM_H;
            for seg in &model.trim_segments {
                let raw_x0 = model.time_to_x(seg.start, track_w);
                let raw_x1 = model.time_to_x(seg.end, track_w);
                if raw_x1 < 0.0 || raw_x0 > track_w {
                    continue;
                }
                let x0 = raw_x0.clamp(0.0, track_w);
                let x1 = raw_x1.clamp(0.0, track_w);
                let left_vis = raw_x0 >= -2.0 && raw_x0 <= track_w + 2.0;
                let right_vis = raw_x1 >= -2.0 && raw_x1 <= track_w + 2.0;
                let w = x1 - x0;
                if w > 8.0 {
                    let body_x = x0 + if left_vis { HANDLE_HIT_W } else { 0.0 };
                    let body_right = x1 - if right_vis { HANDLE_HIT_W } else { 0.0 };
                    let body_w = (body_right - body_x).max(0.0);
                    if body_w > 4.0 {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px(body_x))
                                .top(px(trim_top + 4.0))
                                .w(px(body_w))
                                .h(px(TRIM_H - 8.0))
                                .cursor_grab()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(body_w > 34.0, |el| {
                                    el.font_family("Menlo")
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(format!("{:.1}s", seg.duration()))
                                }),
                        );
                    }
                    if left_vis {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px((raw_x0 - HANDLE_HIT_W * 0.5).max(0.0)))
                                .top(px(trim_top + 4.0))
                                .w(px(HANDLE_HIT_W * 1.4))
                                .h(px(TRIM_H - 8.0))
                                .cursor_col_resize(),
                        );
                    }
                    if right_vis {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px((raw_x1 - HANDLE_HIT_W * 0.9).max(0.0)))
                                .top(px(trim_top + 4.0))
                                .w(px(HANDLE_HIT_W * 1.4))
                                .h(px(TRIM_H - 8.0))
                                .cursor_col_resize(),
                        );
                    }
                }
            }
        }
        if track_w > 1.0 && model.show_overlay_track {
            let ov_top = RULER_H + WAVEFORM_H + if model.show_trim_track { TRIM_H } else { 0.0 };
            for ov in &model.overlays {
                let raw_x0 = model.time_to_x(ov.start, track_w);
                let raw_x1 = model.time_to_x(ov.end, track_w);
                if raw_x1 < 0.0 || raw_x0 > track_w {
                    continue;
                }
                let x0 = raw_x0.clamp(0.0, track_w);
                let x1 = raw_x1.clamp(0.0, track_w);
                let left_vis = raw_x0 >= -2.0 && raw_x0 <= track_w + 2.0;
                let right_vis = raw_x1 >= -2.0 && raw_x1 <= track_w + 2.0;
                let w = x1 - x0;
                if w > 8.0 {
                    let body_x = x0 + if left_vis { HANDLE_HIT_W } else { 0.0 };
                    let body_right = x1 - if right_vis { HANDLE_HIT_W } else { 0.0 };
                    let body_w = (body_right - body_x).max(0.0);
                    if body_w > 4.0 {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px(body_x))
                                .top(px(ov_top + 4.0))
                                .w(px(body_w))
                                .h(px(OVERLAY_H - 8.0))
                                .cursor_grab()
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .when(body_w > 34.0, |el| {
                                    el.text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(WHITE1.0, WHITE1.1, WHITE1.2))
                                        .child(SharedString::from(ov.label.clone()))
                                }),
                        );
                    }
                    if left_vis {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px((raw_x0 - HANDLE_HIT_W * 0.5).max(0.0)))
                                .top(px(ov_top + 4.0))
                                .w(px(HANDLE_HIT_W * 1.4))
                                .h(px(OVERLAY_H - 8.0))
                                .cursor_col_resize(),
                        );
                    }
                    if right_vis {
                        labels_layer = labels_layer.child(
                            div()
                                .absolute()
                                .left(px((raw_x1 - HANDLE_HIT_W * 0.9).max(0.0)))
                                .top(px(ov_top + 4.0))
                                .w(px(HANDLE_HIT_W * 1.4))
                                .h(px(OVERLAY_H - 8.0))
                                .cursor_col_resize(),
                        );
                    }
                }
            }
        }

        // Live floating drag timecode pill
        let mut drag_pill: Option<AnyElement> = None;
        if let Some((pill_time, pill_x)) = active_drag_pill(&model, track_w) {
            let clamped_x = (pill_x - 30.0).clamp(4.0, (track_w - 64.0).max(4.0));
            drag_pill = Some(
                div()
                    .absolute()
                    .left(px(clamped_x))
                    .top(px(2.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .bg(primary)
                    .font_family("Menlo")
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0, 0, 0))
                    .child(format_timecode(pill_time, true))
                    .into_any_element(),
            );
        }

        // Pointer interaction (MouseDown hit-test + ScrollWheel zoom/pan)
        let st_down = self.state.clone();
        let tb_down = track_bounds_cell.clone();
        let cb_seek_down = self.on_seek.clone();
        let cb_change_down = self.on_change.clone();

        let st_wheel = self.state.clone();
        let tb_wheel = track_bounds_cell.clone();

        let mut track_area = div()
            .id(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "tl-track-area".into(),
            ))
            .relative()
            .w_full()
            .h(px(track_h))
            .bg(track_bg)
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                let tb = tb_down.get();
                let tw = f32::from(tb.size.width);
                if tw <= 1.0 {
                    return;
                }
                let local_x = f32::from(ev.position.x - tb.origin.x);
                let local_y = f32::from(ev.position.y - tb.origin.y);
                let is_double_click = ev.click_count >= 2;

                let mut seek_out: Option<f64> = None;
                let mut changed = false;
                st_down.update(cx, |m, cx| {
                    let t = m.x_to_time(local_x, tw);
                    let trim_top = RULER_H + WAVEFORM_H;
                    let trim_bot = trim_top + if m.show_trim_track { TRIM_H } else { 0.0 };
                    let ov_top = trim_bot;
                    let ov_bot = ov_top + if m.show_overlay_track { OVERLAY_H } else { 0.0 };

                    if m.show_trim_track && local_y >= trim_top && local_y < trim_bot {
                        if is_double_click && m.split_trim_at(t) {
                            changed = true;
                            cx.notify();
                            return;
                        }
                        if let Some(hit) = hit_test_trim(m, local_x, tw) {
                            m.push_undo();
                            match &hit {
                                TimelineDrag::TrimStart { id }
                                | TimelineDrag::TrimEnd { id }
                                | TimelineDrag::TrimBody { id, .. } => {
                                    m.selection = TimelineSelection::Trim(id.clone());
                                }
                                _ => {}
                            }
                            m.drag = hit;
                            cx.notify();
                            return;
                        }
                    }

                    if m.show_overlay_track && local_y >= ov_top && local_y < ov_bot {
                        if let Some(hit) = hit_test_overlay(m, local_x, tw) {
                            m.push_undo();
                            match &hit {
                                TimelineDrag::OverlayStart { id }
                                | TimelineDrag::OverlayEnd { id }
                                | TimelineDrag::OverlayBody { id, .. } => {
                                    m.selection = TimelineSelection::Overlay(id.clone());
                                }
                                _ => {}
                            }
                            m.drag = hit;
                            cx.notify();
                            return;
                        }
                    }

                    // Otherwise scrub playhead
                    m.is_playing = false;
                    m.current_time = t;
                    m.drag = TimelineDrag::Playhead;
                    seek_out = Some(t);
                    cx.notify();
                });

                if let Some(t) = seek_out {
                    if let Some(ref cb) = cb_seek_down {
                        cb(t, w, cx);
                    }
                }
                if changed {
                    if let Some(ref cb) = cb_change_down {
                        let snap = st_down.read(cx).clone();
                        cb(&snap, w, cx);
                    }
                }
            })
            .on_scroll_wheel(move |ev: &ScrollEvent, _w, cx| {
                let tb = tb_wheel.get();
                let tw = f32::from(tb.size.width);
                if tw <= 1.0 {
                    return;
                }
                let delta = ev.delta.pixel_delta(px(20.0));
                let dx = f32::from(delta.x);
                let dy = f32::from(delta.y);
                let anchor_ratio = (f64::from(f32::from(ev.position.x - tb.origin.x)) / f64::from(tw))
                    .clamp(0.0, 1.0);

                st_wheel.update(cx, |m, cx| {
                    if ev.modifiers.platform || ev.modifiers.control {
                        let factor = if dy > 0.0 { 1.15 } else { 1.0 / 1.15 };
                        m.set_zoom_anchored(m.zoom * factor, anchor_ratio);
                        cx.notify();
                    } else if dx.abs() > 0.5 && m.zoom > 1.01 {
                        let pan_s = -(f64::from(dx) / f64::from(tw)) * m.visible_duration();
                        m.pan_by_seconds(pan_s);
                        cx.notify();
                    } else if ev.modifiers.shift && dy.abs() > 0.5 && m.zoom > 1.01 {
                        let pan_s = -(f64::from(dy) / f64::from(tw)) * m.visible_duration();
                        m.pan_by_seconds(pan_s);
                        cx.notify();
                    }
                });
            })
            .child(track_canvas)
            .child(ruler_labels)
            .child(labels_layer);

        if let Some(pill) = drag_pill {
            track_area = track_area.child(pill);
        }

        let show_toolbar = model.show_toolbar;
        let mut container = div()
            .id(self.id)
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .bg(surface_bg)
            .overflow_hidden()
            .flex()
            .flex_col();
        if show_toolbar {
            container = container.child(toolbar);
        }
        container.child(track_area)
    }
}

fn shortcut_row(label: &'static str, keys: &'static str, muted: Hsla) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(div().text_size(px(11.5)).text_color(muted).child(label))
        .child(ShortcutHint::new(keys))
        .into_any_element()
}

fn hit_test_trim(m: &TimelineModel, local_x: f32, track_w: f32) -> Option<TimelineDrag> {
    let t = m.x_to_time(local_x, track_w);
    for seg in &m.trim_segments {
        let x0 = m.time_to_x(seg.start, track_w);
        let x1 = m.time_to_x(seg.end, track_w);
        if x1 < 0.0 || x0 > track_w {
            continue;
        }
        if x0 >= -HANDLE_HIT_W && x0 <= track_w + HANDLE_HIT_W && (local_x - x0).abs() <= HANDLE_HIT_W {
            return Some(TimelineDrag::TrimStart { id: seg.id.clone() });
        }
        if x1 >= -HANDLE_HIT_W && x1 <= track_w + HANDLE_HIT_W && (local_x - x1).abs() <= HANDLE_HIT_W {
            return Some(TimelineDrag::TrimEnd { id: seg.id.clone() });
        }
        if local_x > x0 && local_x < x1 {
            return Some(TimelineDrag::TrimBody {
                id: seg.id.clone(),
                grab_offset_s: t - seg.start,
                span_s: seg.duration(),
            });
        }
    }
    None
}

fn hit_test_overlay(m: &TimelineModel, local_x: f32, track_w: f32) -> Option<TimelineDrag> {
    let t = m.x_to_time(local_x, track_w);
    for ov in &m.overlays {
        let x0 = m.time_to_x(ov.start, track_w);
        let x1 = m.time_to_x(ov.end, track_w);
        if x1 < 0.0 || x0 > track_w {
            continue;
        }
        if x0 >= -HANDLE_HIT_W && x0 <= track_w + HANDLE_HIT_W && (local_x - x0).abs() <= HANDLE_HIT_W {
            return Some(TimelineDrag::OverlayStart { id: ov.id.clone() });
        }
        if x1 >= -HANDLE_HIT_W && x1 <= track_w + HANDLE_HIT_W && (local_x - x1).abs() <= HANDLE_HIT_W {
            return Some(TimelineDrag::OverlayEnd { id: ov.id.clone() });
        }
        if local_x > x0 && local_x < x1 {
            return Some(TimelineDrag::OverlayBody {
                id: ov.id.clone(),
                grab_offset_s: t - ov.start,
                span_s: ov.duration(),
            });
        }
    }
    None
}

fn active_drag_pill(m: &TimelineModel, track_w: f32) -> Option<(f64, f32)> {
    match &m.drag {
        TimelineDrag::None => None,
        TimelineDrag::Playhead => Some((m.current_time, m.time_to_x(m.current_time, track_w))),
        TimelineDrag::TrimStart { id } => m
            .trim_segments
            .iter()
            .find(|s| &s.id == id)
            .map(|s| (s.start, m.time_to_x(s.start, track_w))),
        TimelineDrag::TrimEnd { id } => m
            .trim_segments
            .iter()
            .find(|s| &s.id == id)
            .map(|s| (s.end, m.time_to_x(s.end, track_w))),
        TimelineDrag::TrimBody { id, .. } => m
            .trim_segments
            .iter()
            .find(|s| &s.id == id)
            .map(|s| (s.start, m.time_to_x(s.start, track_w))),
        TimelineDrag::OverlayStart { id } => m
            .overlays
            .iter()
            .find(|o| &o.id == id)
            .map(|o| (o.start, m.time_to_x(o.start, track_w))),
        TimelineDrag::OverlayEnd { id } => m
            .overlays
            .iter()
            .find(|o| &o.id == id)
            .map(|o| (o.end, m.time_to_x(o.end, track_w))),
        TimelineDrag::OverlayBody { id, .. } => m
            .overlays
            .iter()
            .find(|o| &o.id == id)
            .map(|o| (o.start, m.time_to_x(o.start, track_w))),
    }
}

fn paint_timeline_canvas(
    window: &mut Window,
    b: Bounds<Pixels>,
    m: &TimelineModel,
    dark: bool,
    primary: Hsla,
    muted: Hsla,
) {
    let ox = f32::from(b.origin.x);
    let oy = f32::from(b.origin.y);
    let tw = f32::from(b.size.width);
    let th = f32::from(b.size.height);
    if tw <= 1.0 || th <= 1.0 {
        return;
    }

    let sep_color = if dark {
        rgba(255, 255, 255, 0.08)
    } else {
        rgba(0, 0, 0, 0.08)
    };
    let tick_major = muted.opacity(0.45);
    let tick_minor = muted.opacity(0.20);

    // 1. Ruler background & ticks
    let ruler_bg = if dark {
        rgba(24, 24, 27, 0.65)
    } else {
        rgba(228, 228, 231, 0.55)
    };
    window.paint_quad(fill(
        bounds(point(px(ox), px(oy)), size(px(tw), px(RULER_H))),
        ruler_bg,
    ));
    window.paint_quad(fill(
        bounds(point(px(ox), px(oy + RULER_H - 1.0)), size(px(tw), px(1.0))),
        sep_color,
    ));

    let step = m.ruler_step_seconds(tw);
    let sub_step = step / 4.0;
    let vis_end = (m.scroll_start + m.visible_duration()).min(m.duration);
    let first_sub = (m.scroll_start / sub_step).floor() * sub_step;
    let mut t = first_sub;
    let mut count = 0;
    while t <= vis_end + 1e-6 && count < 320 {
        let x = m.time_to_x(t, tw);
        if x >= 0.0 && x <= tw {
            let is_major = ((t / step) - (t / step).round()).abs() < 1e-3;
            let tick_h = if is_major { 10.0 } else { 5.0 };
            window.paint_quad(fill(
                bounds(
                    point(px(ox + x), px(oy + RULER_H - tick_h)),
                    size(px(1.0), px(tick_h)),
                ),
                if is_major { tick_major } else { tick_minor },
            ));
        }
        t += sub_step;
        count += 1;
    }

    // 2. Waveform & Boundary lane
    let wf_top = oy + RULER_H;
    let wf_mid = wf_top + WAVEFORM_H * 0.5;
    if !m.waveform_peaks.is_empty() {
        let bar_step = 3.0_f32;
        let num_bars = (tw / bar_step).floor() as usize;
        let peak_len = m.waveform_peaks.len();
        for i in 0..num_bars {
            let lx = i as f32 * bar_step + 1.0;
            let bar_time = m.x_to_time(lx, tw);
            let frac = (bar_time / m.duration).clamp(0.0, 0.9999);
            let idx = (frac * peak_len as f64) as usize;
            let amp = m.waveform_peaks[idx.min(peak_len - 1)].clamp(0.06, 1.0);
            let bar_h = (amp * (WAVEFORM_H - 8.0)).max(2.0);
            let in_kept = m
                .trim_segments
                .iter()
                .any(|s| bar_time >= s.start && bar_time <= s.end);
            let color = if in_kept {
                primary.opacity(0.85)
            } else {
                muted.opacity(0.22)
            };
            window.paint_quad(fill(
                bounds(
                    point(px(ox + lx), px(wf_mid - bar_h * 0.5)),
                    size(px(2.0), px(bar_h)),
                ),
                color,
            ));
        }
    } else {
        // Fallback solid kept-range bar when no waveform data is loaded
        window.paint_quad(fill(
            bounds(point(px(ox), px(wf_mid - 1.5)), size(px(tw), px(3.0))),
            muted.opacity(0.2),
        ));
        for seg in &m.trim_segments {
            let x0 = m.time_to_x(seg.start, tw).clamp(0.0, tw);
            let x1 = m.time_to_x(seg.end, tw).clamp(0.0, tw);
            if x1 > x0 {
                window.paint_quad(fill(
                    bounds(point(px(ox + x0), px(wf_mid - 2.0)), size(px(x1 - x0), px(4.0))),
                    primary,
                ));
            }
        }
    }

    // Clip split markers across waveform + trim lanes
    for &marker_t in &m.clip_markers {
        let x = m.time_to_x(marker_t, tw);
        if x >= 0.0 && x <= tw {
            window.paint_quad(fill(
                bounds(
                    point(px(ox + x), px(wf_top)),
                    size(px(1.5), px(th - RULER_H)),
                ),
                rgba(250, 204, 21, 0.75),
            ));
        }
    }

    // 3. Trim Track
    let mut cur_y = wf_top + WAVEFORM_H;
    if m.show_trim_track {
        window.paint_quad(fill(
            bounds(point(px(ox), px(cur_y)), size(px(tw), px(1.0))),
            sep_color,
        ));
        for seg in &m.trim_segments {
            let raw_x0 = m.time_to_x(seg.start, tw);
            let raw_x1 = m.time_to_x(seg.end, tw);
            if raw_x1 < 0.0 || raw_x0 > tw {
                continue;
            }
            let x0 = raw_x0.clamp(0.0, tw);
            let x1 = raw_x1.clamp(0.0, tw);
            let sw = (x1 - x0).max(0.0);
            if sw < 2.0 {
                continue;
            }
            let left_vis = raw_x0 >= -2.0 && raw_x0 <= tw + 2.0;
            let right_vis = raw_x1 >= -2.0 && raw_x1 <= tw + 2.0;
            let is_selected = m.selection == TimelineSelection::Trim(seg.id.clone());
            let seg_bg = if is_selected {
                primary.opacity(0.28)
            } else {
                primary.opacity(0.16)
            };
            let seg_border = if is_selected {
                primary
            } else {
                primary.opacity(0.55)
            };
            let mut quad = fill(
                bounds(
                    point(px(ox + x0), px(cur_y + 5.0)),
                    size(px(sw), px(TRIM_H - 10.0)),
                ),
                seg_bg,
            );
            quad.border_widths = gpui_kit::Edges::all(px(1.5));
            quad.border_color = seg_border;
            quad.corner_radii = gpui_kit::Corners {
                top_left: px(if left_vis { 7.0 } else { 0.0 }),
                bottom_left: px(if left_vis { 7.0 } else { 0.0 }),
                top_right: px(if right_vis { 7.0 } else { 0.0 }),
                bottom_right: px(if right_vis { 7.0 } else { 0.0 }),
            };
            window.paint_quad(quad);

            // Left & right trim handles — ONLY painted when the true segment edge is in view!
            if sw >= 10.0 {
                let handle_color = if is_selected {
                    rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                } else {
                    primary
                };
                let handle_h = TRIM_H - 18.0;
                let handle_y = cur_y + 9.0;
                if left_vis {
                    let mut left_h = fill(
                        bounds(
                            point(px(ox + raw_x0 + 3.0), px(handle_y)),
                            size(px(3.0), px(handle_h)),
                        ),
                        handle_color,
                    );
                    left_h.corner_radii = gpui_kit::Corners::all(px(1.5));
                    window.paint_quad(left_h);
                }
                if right_vis {
                    let mut right_h = fill(
                        bounds(
                            point(px(ox + raw_x1 - 6.0), px(handle_y)),
                            size(px(3.0), px(handle_h)),
                        ),
                        handle_color,
                    );
                    right_h.corner_radii = gpui_kit::Corners::all(px(1.5));
                    window.paint_quad(right_h);
                }
            }
        }
        cur_y += TRIM_H;
    }

    // 4. Dynamic Overlay / Watermark Track
    if m.show_overlay_track {
        window.paint_quad(fill(
            bounds(point(px(ox), px(cur_y)), size(px(tw), px(1.0))),
            sep_color,
        ));
        for ov in &m.overlays {
            let raw_x0 = m.time_to_x(ov.start, tw);
            let raw_x1 = m.time_to_x(ov.end, tw);
            if raw_x1 < 0.0 || raw_x0 > tw {
                continue;
            }
            let x0 = raw_x0.clamp(0.0, tw);
            let x1 = raw_x1.clamp(0.0, tw);
            let sw = (x1 - x0).max(0.0);
            if sw < 2.0 {
                continue;
            }
            let left_vis = raw_x0 >= -2.0 && raw_x0 <= tw + 2.0;
            let right_vis = raw_x1 >= -2.0 && raw_x1 <= tw + 2.0;
            let (r, g, bl) = ov.color_rgb.unwrap_or((168, 85, 247));
            let is_selected = m.selection == TimelineSelection::Overlay(ov.id.clone());
            let ov_color = rgb(r, g, bl);
            let mut quad = fill(
                bounds(
                    point(px(ox + x0), px(cur_y + 4.0)),
                    size(px(sw), px(OVERLAY_H - 8.0)),
                ),
                ov_color.opacity(if is_selected { 0.85 } else { 0.65 }),
            );
            quad.border_widths = gpui_kit::Edges::all(px(if is_selected { 1.5 } else { 1.0 }));
            quad.border_color = if is_selected {
                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
            } else {
                ov_color
            };
            quad.corner_radii = gpui_kit::Corners {
                top_left: px(if left_vis { 6.0 } else { 0.0 }),
                bottom_left: px(if left_vis { 6.0 } else { 0.0 }),
                top_right: px(if right_vis { 6.0 } else { 0.0 }),
                bottom_right: px(if right_vis { 6.0 } else { 0.0 }),
            };
            window.paint_quad(quad);

            if sw >= 10.0 {
                let hh = OVERLAY_H - 16.0;
                let hy = cur_y + 8.0;
                let hc = rgba(255, 255, 255, 0.85);
                if left_vis {
                    let mut lh = fill(
                        bounds(point(px(ox + raw_x0 + 3.0), px(hy)), size(px(2.5), px(hh))),
                        hc,
                    );
                    lh.corner_radii = gpui_kit::Corners::all(px(1.25));
                    window.paint_quad(lh);
                }
                if right_vis {
                    let mut rh = fill(
                        bounds(point(px(ox + raw_x1 - 5.5), px(hy)), size(px(2.5), px(hh))),
                        hc,
                    );
                    rh.corner_radii = gpui_kit::Corners::all(px(1.25));
                    window.paint_quad(rh);
                }
            }
        }
    }

    // 5. Magnetic snap guide line (if active)
    if let Some(snap_t) = m.active_snap_time {
        let sx = m.time_to_x(snap_t, tw);
        if sx >= 0.0 && sx <= tw {
            window.paint_quad(fill(
                bounds(point(px(ox + sx), px(oy)), size(px(1.0), px(th))),
                rgba(56, 189, 248, 0.9),
            ));
        }
    }

    // 6. Playhead needle + top cap
    let px_pos = m.time_to_x(m.current_time, tw);
    if px_pos >= -4.0 && px_pos <= tw + 4.0 {
        let needle_color = if dark {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        } else {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        };
        let mut cap = fill(
            bounds(
                point(px(ox + px_pos - 5.0), px(oy + RULER_H - 10.0)),
                size(px(10.0), px(10.0)),
            ),
            primary,
        );
        cap.corner_radii = gpui_kit::Corners::all(px(3.0));
        window.paint_quad(cap);

        window.paint_quad(fill(
            bounds(
                point(px(ox + px_pos - 1.0), px(oy + RULER_H)),
                size(px(2.0), px(th - RULER_H)),
            ),
            needle_color,
        ));
    }

    let _ = ZINC_700;
}

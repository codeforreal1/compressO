//! Timeline (v7: canvas + bounds-accurate pointer mapping + edge
//! resize + adapter waveform) and the VideoPlayer frame spike.
//!
//! Rendering: ONE gpui `canvas` element paints the stage every frame —
//! row tracks, action-block rects (selected = compressO primary
//! orange), waveform bars, ruler ticks and the playhead — via
//! `window.paint_quad(fill(..))`. Block labels are GLYPHS painted
//! in-canvas (v9: layout_line + Window::paint_glyph); hit-testing
//! (edge vs interior vs scrub) happens in the stage mouse-down
//! handler against the prepaint-captured bounds.
//!
//! Pointer mapping (v7): the canvas *prepaint* closure stores its
//! actual laid-out `Bounds` into an `Rc<RefCell<..>>` shared with the
//! mouse handlers, replacing the v6 STAGE_X0-constant approximation.
//! Seconds = (x - bounds.origin.x) / bounds.width * DURATION.
//! (Validated on a 1.5x-scaled display: xdotool device px = logical
//! px * 1.5; GPUI events arrive in logical window coords.)
//!
//! Interactions: (a) stage mouse-down/move-while-pressed scrubs the
//! playhead; (b) block-label drag moves blocks; (c) edge handles
//! (left/right 8px strips on each block) resize — right edge changes
//! length, left edge moves start keeping the right edge fixed; both
//! clamped to the timeline with a 1s minimum length. Priority in the
//! stage move handler: resize > drag > scrub.
//!
//! Waveform: bars are bucketed (max) from
//! `DummyAdapter::get_audio_waveform` samples via the adapter trait
//! (256 dummy samples today; a real adapter will supply file samples).
//!
//! VideoPlayer spike: offline bundled-ffmpeg frames shown via
//! `img(PathBuf)` by playhead fraction (see progress.md).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::adapter::CompressoAdapter;
use crate::AppView;

pub const DURATION: f32 = 100.0; // dummy seconds
const STAGE_W: f32 = 640.0;
const STAGE_H: f32 = 168.0; // v10: +18px band for ruler glyph labels
const SCALE: f32 = STAGE_W / DURATION; // px per second (stage is fixed-size)
const ROW_H: f32 = 36.0;
const ROW2_Y: f32 = 44.0;
const WAVE_Y: f32 = 88.0;
const WAVE_H: f32 = 48.0;
const RULER_Y: f32 = 140.0;
const EDGE_W: f32 = 12.0; // widened from 8 after first hit-test miss (see progress.md)

pub const BLOCK_KINDS: [&str; 5] = ["trim", "speed", "crop", "audio", "subtitle"];
pub const BLOCK_LENS: [f32; 5] = [10.0, 20.0, 15.0, 25.0, 20.0];
pub const BLOCK_ROW: [usize; 5] = [0, 0, 0, 1, 1];

type StageBounds = Rc<RefCell<Option<Bounds<Pixels>>>>;

/// Window-x → timeline seconds using the canvas's real laid-out
/// bounds (captured in prepaint). Falls back to the fixed stage
/// geometry before the first paint.
fn secs_from_x(window_x: f32, stage: &StageBounds) -> f32 {
    let (ox, w) = match *stage.borrow() {
        Some(b) => (f32::from(b.origin.x), f32::from(b.size.width)),
        None => (24.0, STAGE_W),
    };
    if w <= 0.0 {
        return 0.0;
    }
    ((window_x - ox) / w * DURATION).clamp(0.0, DURATION)
}

fn orange() -> Hsla {
    gpui_kit::hsla(31.0 / 360.0, 1.0, 0.5, 1.0) // compressO primary (h is 0..1)
}

struct TlPaint {
    playhead: f32, // captured fraction 0..=1
    starts: [f32; 5],
    lens: [f32; 5],
    selected: usize,
    wave: Vec<f32>,
}

/// Paint one line of glyph text at (x, baseline_y) — same
/// layout_line + paint_glyph pattern as the block labels.
fn glyph_text(window: &mut Window, x: Pixels, baseline_y: Pixels, text: &str, size: Pixels, color: Hsla) {
    let run = TextRun {
        len: text.len(),
        font: gpui_kit::font("Poppins"),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().layout_line(text, size, &[run], None);
    for run in &line.runs {
        for glyph in &run.glyphs {
            let _ = window.paint_glyph(
                point(x + glyph.position.x, baseline_y + glyph.position.y),
                run.font_id,
                glyph.id,
                line.font_size,
                color,
            );
        }
    }
}

fn draw_timeline(bounds: Bounds<Pixels>, p: &TlPaint, window: &mut Window) {
    let origin = bounds.origin;
    let w = f32::from(bounds.size.width);
    let scale = w / DURATION;
    // Macro (not a closure) so glyph painting between rect calls
    // can borrow `window` too (E0501 otherwise).
    macro_rules! rect {
        ($x:expr, $y:expr, $w:expr, $h:expr, $($c:tt)*) => {{
            window.paint_quad(fill(
                Bounds {
                    origin: point(origin.x + px($x), origin.y + px($y)),
                    size: size(px($w), px($h)),
                },
                $($c)*
            ));
        }};
    }

    rect!(0.0, 0.0, w, STAGE_H, gpui_kit::hsla(0.0, 0.0, 0.05, 1.0));
    rect!(0.0, 0.0, w, ROW_H, gpui_kit::hsla(0.0, 0.0, 0.10, 1.0));
    rect!(0.0, ROW2_Y, w, ROW_H, gpui_kit::hsla(0.0, 0.0, 0.10, 1.0));

    for ix in 0..BLOCK_KINDS.len() {
        let y = if BLOCK_ROW[ix] == 0 { 0.0 } else { ROW2_Y };
        let color = if ix == p.selected {
            orange()
        } else {
            gpui_kit::hsla(0.0, 0.0, 0.35, 1.0)
        };
        rect!(
            p.starts[ix] * scale,
            y + 2.0,
            (p.lens[ix] * scale).max(2.0),
            ROW_H - 4.0,
            color,
        );
    }

    // Block labels as glyphs painted in-canvas (v9 item 3):
    // layout_line + Window::paint_glyph (pattern after
    // gpui-component shimmer.rs). Baseline at row_y+22 for 13px
    // type in the 32px block rect.
    for ix in 0..BLOCK_KINDS.len() {
        let y = if BLOCK_ROW[ix] == 0 { 0.0 } else { ROW2_Y };
        let text = format!("{} {:.0}s", BLOCK_KINDS[ix], p.starts[ix]);
        let run = TextRun {
            len: text.len(),
            font: gpui_kit::font("Poppins"),
            color: gpui_kit::hsla(0.0, 0.0, 1.0, 1.0),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .layout_line(text.as_str(), px(13.0), &[run], None);
        let base_x = origin.x + px(p.starts[ix] * scale + 6.0);
        let base_y = origin.y + px(y + 22.0);
        for run in &line.runs {
            for glyph in &run.glyphs {
                let _ = window.paint_glyph(
                    point(base_x + glyph.position.x, base_y + glyph.position.y),
                    run.font_id,
                    glyph.id,
                    line.font_size,
                    gpui_kit::hsla(0.0, 0.0, 1.0, 1.0),
                );
            }
        }
    }

    let n = p.wave.len().max(1) as f32;
    let slot = w / n;
    let bw = (slot * 0.7).max(1.0);
    for (i, h) in p.wave.iter().enumerate() {
        rect!(
            i as f32 * slot + (slot - bw) / 2.0,
            WAVE_Y + WAVE_H - h,
            bw,
            *h,
            gpui_kit::hsla(280.0 / 360.0, 0.8, 0.65, 1.0),
        );
    }

    for s in 0..=10 {
        rect!(
            s as f32 * 10.0 * scale,
            RULER_Y,
            1.0,
            6.0,
            gpui_kit::hsla(0.0, 0.0, 0.45, 1.0),
        );
    }

    // Ruler labels + waveform caption as glyphs (v10 item 5).
    let grey = gpui_kit::hsla(0.0, 0.0, 0.65, 1.0);
    glyph_text(
        window,
        origin.x + px(6.0),
        origin.y + px(WAVE_Y - 4.0),
        "waveform",
        px(11.0),
        grey,
    );
    for s in [0.0f32, 20.0, 40.0, 60.0, 80.0, 100.0] {
        glyph_text(
            window,
            origin.x + px(s * scale + 3.0),
            origin.y + px(RULER_Y + 17.0),
            &format!("{s:.0}s"),
            px(11.0),
            grey,
        );
    }

    rect!(p.playhead * w, 0.0, 2.0, STAGE_H, gpui_kit::hsla(0.0, 0.0, 1.0, 1.0));
}

/// Real audio samples decoded once (blocking, first render only —
/// documented spike shortcut) by the BUNDLED ffmpeg sidecar from
/// /tmp/opencode/vf/tone.wav to mono f32le @8kHz. Empty on any
/// failure (caller falls back to DummyAdapter samples).
fn real_waveform_samples() -> &'static Vec<f32> {
    static SAMPLES: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    SAMPLES.get_or_init(|| {
        let candidates = [
            "/home/niraj/Documents/compressO/src-tauri/bin/compresso_ffmpeg-x86_64-unknown-linux-gnu",
            "src-tauri/bin/compresso_ffmpeg-x86_64-unknown-linux-gnu",
        ];
        for ff in candidates {
            if !std::path::Path::new(ff).exists() {
                continue;
            }
            let out = std::process::Command::new(ff)
                .args([
                    "-v",
                    "error",
                    "-i",
                    "/tmp/opencode/media-test/dummy-audio.wav",
                    "-ac",
                    "1",
                    "-ar",
                    "8000",
                    "-f",
                    "f32le",
                    "-",
                ])
                .output();
            if let Ok(out) = out {
                if out.status.success() {
                    return out
                        .stdout
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                }
            }
        }
        Vec::new()
    })
}

/// Bucket waveform samples into `bars` max-abs heights (px).
/// Source priority (v8): real bundled-ffmpeg decode of tone.wav,
/// else DummyAdapter samples, else the old sine fallback.
pub(crate) fn waveform_bars(view: &AppView, bars: usize) -> Vec<f32> {
    let real = real_waveform_samples();
    let dummy;
    let samples: &[f32] = if !real.is_empty() {
        real.as_slice()
    } else {
        dummy = view
            .adapter
            .get_audio_waveform("/tmp/opencode/vf/testsrc.mp4")
            .unwrap_or_default();
        &dummy
    };
    if samples.is_empty() {
        return (0..bars)
            .map(|i| 6.0 + (((i as f32) * 0.35).sin().abs() * 36.0))
            .collect();
    }
    (0..bars)
        .map(|b| {
            let lo = b * samples.len() / bars;
            let hi = ((b + 1) * samples.len() / bars).max(lo + 1).min(samples.len());
            let v = samples[lo..hi]
                .iter()
                .fold(0.0f32, |m, s| m.max(s.abs()))
                .clamp(0.0, 1.0);
            4.0 + v * (WAVE_H - 8.0)
        })
        .collect()
}

pub fn timeline_screen(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Shared stage bounds, refreshed by the canvas prepaint each frame.
    let stage_bounds: StageBounds = Rc::new(RefCell::new(None));

    let paint = TlPaint {
        playhead: view.playhead,
        starts: view.block_starts,
        lens: view.block_lens,
        selected: view.selected_block,
        wave: waveform_bars(view, 60),
    };
    let prepaint_slot = stage_bounds.clone();
    let canvas_el = canvas(
        move |bounds, _window, _cx| {
            *prepaint_slot.borrow_mut() = Some(bounds);
        },
        move |bounds, _state, window, _cx| draw_timeline(bounds, &paint, window),
    )
    .w(px(STAGE_W))
    .h(px(STAGE_H));

    // (Block labels + edge handles are gone in v9: labels are glyphs
    // painted in-canvas and hit-testing happens in the stage handler.)

    let move_frame = stage_bounds.clone();
    let down_frame = stage_bounds.clone();
    let stage = div()
        .id("tl-stage")
        .relative()
        .w(px(STAGE_W))
        .h(px(STAGE_H))
        .track_focus(&view.timeline_focus)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
            // v19 keyboard: arrows scrub playhead (+/-1s, shift +/-5s;
            // playhead is a 0..=1 fraction of the 100s duration),
            // space toggles stream play/pause (same path as the button).
            let shift = ev.keystroke.modifiers.shift;
            let step = if shift { 0.05 } else { 0.01 };
            match ev.keystroke.key.as_str() {
                "arrowleft" | "left" => {
                    this.playhead = (this.playhead - step).clamp(0.0, 1.0);
                    cx.notify();
                }
                "arrowright" | "right" => {
                    this.playhead = (this.playhead + step).clamp(0.0, 1.0);
                    cx.notify();
                }
                "space" => {
                    crate::stream::start_worker(this);
                    if this.stream_playing {
                        let _ = this.stream_ctrl.as_ref().map(|tx| tx.send(crate::stream::StreamCtrl::Pause));
                    } else {
                        let _ = this.stream_ctrl.as_ref().map(|tx| tx.send(crate::stream::StreamCtrl::Resume));
                    }
                    this.stream_playing = !this.stream_playing;
                    cx.notify();
                }
                _ => {}
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                this.timeline_focus.focus(window, cx);
                // Unified hit-test (v9): edge zones resize, block
                // interiors drag, everything else scrubs. Uses the
                // prepaint-captured stage bounds for both axes.
                let secs = secs_from_x(f32::from(ev.position.x), &down_frame);
                let rel_y = {
                    let oy = match *down_frame.borrow() {
                        Some(b) => f32::from(b.origin.y),
                        None => 0.0,
                    };
                    f32::from(ev.position.y) - oy
                };
                let row: Option<usize> = if rel_y < ROW2_Y {
                    Some(0)
                } else if rel_y < WAVE_Y {
                    Some(1)
                } else {
                    None
                };
                if let Some(row) = row {
                    let edge_secs = EDGE_W / SCALE;
                    for ix in 0..BLOCK_KINDS.len() {
                        if BLOCK_ROW[ix] != row {
                            continue;
                        }
                        let (s, l) = (this.block_starts[ix], this.block_lens[ix]);
                        if (secs - s).abs() <= edge_secs || (secs - (s + l)).abs() <= edge_secs {
                            this.selected_block = ix;
                            this.block_drag = None;
                            this.block_resize = Some((
                                ix,
                                (secs - (s + l)).abs() <= (secs - s).abs(),
                            ));
                            this.block_resize_orig = (s, l);
                            cx.notify();
                            return;
                        }
                        if secs >= s && secs <= s + l {
                            this.selected_block = ix;
                            this.block_drag = Some(ix);
                            this.block_resize = None;
                            this.block_grab_offset = secs - s;
                            cx.notify();
                            return;
                        }
                    }
                }
                this.playhead = if this.snap_on {
                    ((secs * 24.0).round() / 24.0) / DURATION
                } else {
                    secs / DURATION
                };
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
            if ev.pressed_button.is_none() {
                return;
            }
            let secs = secs_from_x(f32::from(ev.position.x), &move_frame);
            if let Some((ix, is_right)) = this.block_resize {
                let (ostart, olen) = this.block_resize_orig;
                if is_right {
                    this.block_lens[ix] =
                        (secs - ostart).clamp(1.0, (DURATION - ostart).max(1.0));
                } else {
                    let nstart = secs.clamp(0.0, (ostart + olen - 1.0).max(0.0));
                    this.block_starts[ix] = nstart;
                    this.block_lens[ix] = (ostart + olen - nstart).max(1.0);
                }
                cx.notify();
            } else if let Some(ix) = this.block_drag {
                this.block_starts[ix] = (secs - this.block_grab_offset)
                    .clamp(0.0, (DURATION - this.block_lens[ix]).max(0.0));
                cx.notify();
            } else {
                this.playhead = if this.snap_on {
                    ((secs * 24.0).round() / 24.0) / DURATION
                } else {
                    secs / DURATION
                };
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev, _w, cx| {
                let was = this.block_drag.take().is_some() || this.block_resize.take().is_some();
                if was {
                    cx.notify();
                }
            }),
        )
        .child(canvas_el);

    let mut root = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(Label::new(format!(
            "Timeline (canvas v5, glyph text + real waveform) — duration {:.0}s, playhead {:.2}s, block {} ({}) selected, starts {:?} lens {:?}",
            DURATION,
            view.playhead * DURATION,
            view.selected_block,
            BLOCK_KINDS[view.selected_block % BLOCK_KINDS.len()],
            view.block_starts,
            view.block_lens
        )))
        .child(stage)
        .child(
            div().flex().flex_row().gap_2()
                .child(Button::new("tl-snap").label(if view.snap_on { "Snap: on" } else { "Snap: off" }).on_click(cx.listener(|this, _e, _w, cx| {
                    this.snap_on = !this.snap_on;
                    cx.notify();
                })))
                .child(Button::new("tl-back").label("-5s").on_click(cx.listener(|this, _e, _w, cx| {
                    this.playhead = (this.playhead - 0.05).clamp(0.0, 1.0);
                    cx.notify();
                })))
                .child(Button::new("tl-fwd").label("+5s").on_click(cx.listener(|this, _e, _w, cx| {
                    this.playhead = (this.playhead + 0.05).clamp(0.0, 1.0);
                    cx.notify();
                })))
                .child(Button::new("tl-nudge").label("Nudge block +2s").on_click(cx.listener(|this, _e, _w, cx| {
                    let ix = this.selected_block % BLOCK_KINDS.len();
                    this.block_starts[ix] =
                        (this.block_starts[ix] + 2.0).clamp(0.0, (DURATION - this.block_lens[ix]).max(0.0));
                    cx.notify();
                }))),
        );

    // Streaming prototype (v8 item 3) comes BEFORE the still-frame
    // section so its controls stay above the fold (v8 layout fix).
    let stream_stats = format!(
        "Streaming prototype — bundled ffmpeg pipe -> pre-decoded RenderImage textures (decoded {} frames @ {:.1} fps sustained, displayed {} polls, blank {} polls{}, audio {:.1}s video {:.1}s drift {:+.0}ms [min {:+.0} max {:+.0}] audiochunks {} outframes {} underruns {} outdrift {:+.0}ms held {} dropped {} qmax {} gain {:.2} master-clock visual-only muted)",
        view.stream_decoded,
        view.stream_fps,
        view.stream_displayed,
        view.stream_blank,
        view.stream_error
            .as_ref()
            .map(|e| format!(", error: {e}"))
            .unwrap_or_default(),
        view.stream_audio_secs,
        view.stream_pts,
        (view.stream_pts - view.stream_audio_secs) * 1000.0,
        view.stream_drift_min,
        view.stream_drift_max,
        view.stream_audio_chunks,
        crate::stream::OUT_FRAMES.load(std::sync::atomic::Ordering::SeqCst),
        crate::stream::OUT_UNDERRUNS.load(std::sync::atomic::Ordering::SeqCst),
        (view.stream_pts - (view.stream_out_secs - view.stream_out_epoch)) * 1000.0,
        view.stream_held,
        view.stream_dropped,
        view.stream_queue_max,
        f32::from_bits(
            crate::stream::OUT_GAIN.load(std::sync::atomic::Ordering::SeqCst) as u32,
        ),
    );
    let mut stream_div = div()
        .flex()
        .flex_col()
        .gap_2()
        .mt(px(16.0))
        .child(Label::new(stream_stats))
        .child(
            div().flex().flex_row().gap_2()
                .child(
                    Button::new("stream-playpause")
                        .primary()
                        .label(if view.stream_playing { "Pause stream" } else { "Play stream" })
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            crate::stream::start_worker(this);
                            if this.stream_playing {
                                let _ = this
                                    .stream_ctrl
                                    .as_ref()
                                    .map(|tx| tx.send(crate::stream::StreamCtrl::Pause));
                            } else {
                                let _ = this
                                    .stream_ctrl
                                    .as_ref()
                                    .map(|tx| tx.send(crate::stream::StreamCtrl::Resume));
                            }
                            this.stream_playing = !this.stream_playing;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("stream-restart")
                        .label("Restart @playhead")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            crate::stream::start_worker(this);
                            this.stream_queue.clear();
                            let s = this.playhead_clip_secs();
                            let _ = this
                                .stream_ctrl
                                .as_ref()
                                .map(|tx| tx.send(crate::stream::StreamCtrl::Restart(s)));
                            this.stream_playing = true;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("stream-quit")
                        .label("Simulate quit (spike)")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            // v20: same kill path as on_window_should_close.
                            crate::stream::kill_registered_stream_child();
                            cx.quit();
                        })),
                ),
        );
    if let Some(frame) = &view.stream_frame {
        // Fixed box: a fresh Arc<Image> loads asynchronously each
        // frame; without explicit height the layout collapses to 0
        // while loading (seen in first streaming shots).
        stream_div = stream_div.child(img(frame.clone()).w(px(320.0)).h(px(180.0)));
    } else {
        stream_div = stream_div.child(Label::new(
            "stream: press Play (bundled ffmpeg rawvideo pipe, 60s testsrc2 clip)",
        ));
    }
    root = root.child(stream_div);

    if !view.video_frames.is_empty() {
        let n = view.video_frames.len();
        let idx = ((view.playhead * n as f32) as usize).min(n - 1);
        let t = view.playhead * 3.0;
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .mt(px(16.0))
                .child(Label::new(format!(
                    "VideoPlayer spike — bundled-ffmpeg frame {idx} at playhead {:.0}s (mapped to t={t:.1}s of the 3s testsrc2 clip;",
                    view.playhead * DURATION
                )))
                .child(Label::new(
                    "frames extracted offline with src-tauri/bin/compresso_ffmpeg; no streaming decode/audio/sync yet)",
                ))
                .child(img(view.video_frames[idx].clone()).w(px(320.0))),
        );
    }

    root.child(Label::new(
        "Canvas v5: glyph block labels painted in-canvas (layout_line + paint_glyph), scrub/drag/edge-resize via stage hit-testing, real-file waveform. No audio/sync in streaming prototype (see progress.md).",
    ))
    .into_any_element()
}

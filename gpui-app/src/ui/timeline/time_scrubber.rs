//! CompressO `TimeScrubber` + `TimeInput` — 1:1 GPUI port of Tauri 5.0's
//! `src/components/TimeScrubber/index.tsx`, `src/components/TimeInput/index.tsx`,
//! and the `parseTimecode` / `getScrubbedSeconds` / duration-formatting helpers
//! from `src/utils/string.ts` + `src/utils/timeScrub.ts`.
//!
//! A compact pill time field: type a time to jump (`75`, `1:15`, `01:02:03.5`;
//! Enter or blur commits, Escape cancels), or drag either side handle
//! horizontally to scrub with elastic acceleration (pause-on-scrub-start /
//! resume-on-scrub-end callbacks mirror Tauri's timeline interaction hooks).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::{
    div, px, AnyElement, App, BoxShadow, ElementId, Entity, Focusable, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent,
    ParentElement, RenderOnce, Styled, Subscription, Window,
};

use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgba, ThemeTokens};
use crate::i18n::t_or;

// ---------------------------------------------------------------------------
// Pure helpers (exact Tauri ports)
// ---------------------------------------------------------------------------

/// Parses a typed time: seconds (`"75"`), minutes:seconds (`"1:15"`), or
/// hours:minutes:seconds (`"01:02:03.5"`). Returns `None` for anything else
/// (empty parts, signs, multiple dots, more than 3 parts).
pub fn parse_timecode(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').map(|p| p.trim()).collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut numbers: Vec<f64> = Vec::with_capacity(parts.len());
    for part in &parts {
        if !is_timecode_part(part) {
            return None;
        }
        numbers.push(part.parse::<f64>().ok()?);
    }
    let n = numbers.len();
    Some(
        numbers
            .iter()
            .enumerate()
            .map(|(i, v)| v * 60f64.powi((n - i - 1) as i32))
            .sum(),
    )
}

/// Regex `^\d+(\.\d+)?$` without a regex dependency.
fn is_timecode_part(part: &str) -> bool {
    let (head, tail) = match part.split_once('.') {
        Some((h, t)) => (h, Some(t)),
        None => (part, None),
    };
    if head.is_empty() || !head.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match tail {
        Some(t) => !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()),
        None => true,
    }
}

/// Elastic scrub drag: `0.02s/px` for the first, precise part of the drag
/// plus `0.002s/px²` acceleration so long videos scrub faster the farther
/// the handle is dragged. Left gives negative seconds.
pub fn get_scrubbed_seconds(delta_x: f64) -> f64 {
    let direction = delta_x.signum();
    let distance = delta_x.abs();
    direction * (distance * 0.02 + distance * distance * 0.002)
}

/// Formats seconds as `MM:SS.CC` (centiseconds), or `HH:MM:SS.CC` when hours
/// are enabled — Tauri `formatDuration` with milliseconds shown.
pub fn format_scrub_timecode(total_seconds: f64, enable_hours_when_zero: bool) -> String {
    let total = total_seconds.max(0.0);
    let hours = (total / 3600.0).floor() as u64;
    let minutes = ((total % 3600.0) / 60.0).floor() as u64;
    let seconds = (total % 60.0).floor() as u64;
    let centiseconds = ((total - total.floor()) * 100.0).floor() as u64;
    let hours_part = if enable_hours_when_zero || hours != 0 {
        format!("{hours:02}:")
    } else {
        String::new()
    };
    format!("{hours_part}{minutes:02}:{seconds:02}.{centiseconds:02}")
}

// ---------------------------------------------------------------------------
// TimeInput state
// ---------------------------------------------------------------------------

pub(crate) type SeekHandler = Rc<dyn Fn(f64, &mut Window, &mut App) + 'static>;
/// Called when a scrub drag starts; returns whether playback was playing
/// (and should resume when the drag ends).
pub(crate) type ScrubStartHandler = Rc<dyn Fn(&mut Window, &mut App) -> bool + 'static>;
/// Called when a scrub drag ends with the was-playing flag from scrub start.
pub(crate) type ScrubEndHandler = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(Clone, Copy)]
struct ScrubDrag {
    start_x: f32,
    start_value: f64,
}

struct TimeInputShared {
    /// Last jump target in seconds (what the field shows when not editing).
    jump_value: Cell<f64>,
    /// Duration the field is clamped to; updated every render.
    last_max: Cell<f64>,
    scrub: RefCell<Option<ScrubDrag>>,
    resume_after_scrub: Cell<bool>,
    was_focused: Cell<bool>,
    blur_sub: RefCell<Option<Subscription>>,
}

fn commit_time_input(
    shared: &TimeInputShared,
    input: &Entity<InputState>,
    on_seek: &Option<SeekHandler>,
    window: &mut Window,
    cx: &mut App,
) {
    let text = input.read(cx).value().to_string();
    let max = shared.last_max.get();
    let enable_hours = max >= 3600.0;
    match parse_timecode(&text) {
        Some(parsed) => {
            let next = parsed.clamp(0.0, max);
            shared.jump_value.set(next);
            let formatted = format_scrub_timecode(next, enable_hours);
            input.update(cx, |st, cx| st.set_value(formatted, window, cx));
            if let Some(cb) = on_seek {
                cb(next, window, cx);
            }
        }
        None => {
            let formatted = format_scrub_timecode(shared.jump_value.get(), enable_hours);
            input.update(cx, |st, cx| st.set_value(formatted, window, cx));
        }
    }
}

fn restore_time_input(
    shared: &TimeInputShared,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    let enable_hours = shared.last_max.get() >= 3600.0;
    let formatted = format_scrub_timecode(shared.jump_value.get(), enable_hours);
    input.update(cx, |st, cx| st.set_value(formatted, window, cx));
}

// ---------------------------------------------------------------------------
// TimeScrubber (pill + borderless TimeInput with side drag handles)
// ---------------------------------------------------------------------------

#[derive(IntoElement)]
pub struct TimeScrubber {
    id: ElementId,
    duration: f64,
    /// Current playback position: the field's resting value and the
    /// drag start point follow it (Tauri's controlled `time` prop),
    /// instead of the previously committed jump target.
    current_time: f64,
    /// Rendered only while the timeline is hovered (or the field is
    /// focused / a scrub drag is active) — Tauri's `group-hover` overlay.
    visible: bool,
    is_overlay: bool,
    on_seek: Option<SeekHandler>,
    on_scrub_start: Option<ScrubStartHandler>,
    on_scrub_end: Option<ScrubEndHandler>,
}

impl TimeScrubber {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            duration: 0.0,
            current_time: 0.0,
            visible: true,
            is_overlay: false,
            on_seek: None,
            on_scrub_start: None,
            on_scrub_end: None,
        }
    }

    pub fn duration(mut self, duration: f64) -> Self {
        self.duration = duration;
        self
    }

    pub fn current_time(mut self, current_time: f64) -> Self {
        self.current_time = current_time;
        self
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    #[allow(dead_code)]
    pub fn is_overlay(mut self, overlay: bool) -> Self {
        self.is_overlay = overlay;
        self
    }

    pub fn on_seek(mut self, f: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(f));
        self
    }

    pub fn on_scrub_start(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_scrub_start = Some(Rc::new(f));
        self
    }

    pub fn on_scrub_end(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_scrub_end = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for TimeScrubber {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let max = self.duration;
        let enable_hours = max >= 3600.0;
        // Field widths sized for the Menlo 12px timecode (wider than
        // Tauri's 11px font): text (~56px / ~77px with hours) plus the
        // 14px handles inset 2px at each edge plus a real gap, so the
        // handles never touch the text.
        let field_w = if enable_hours { 122.0 } else { 100.0 };

        let input_id = ElementId::NamedChild(
            std::sync::Arc::new(self.id.clone()),
            "time-input".into(),
        );
        let input_state = window.use_keyed_state(input_id, cx, |window, cx| {
            InputState::new(window, cx)
                .default_value(format_scrub_timecode(0.0, enable_hours))
        });
        let input = input_state.clone();

        // Shared jump/scrub state; created once with the blur subscription
        // (commit on blur, like Tauri's TextInput onBlur).
        let on_seek_blur = self.on_seek.clone();
        let input_for_blur = input.clone();
        let shared_id = ElementId::NamedChild(
            std::sync::Arc::new(self.id.clone()),
            "time-shared".into(),
        );
        let shared = window
            .use_keyed_state(shared_id, cx, move |window, cx| {
                let shared = Rc::new(TimeInputShared {
                    jump_value: Cell::new(0.0),
                    last_max: Cell::new(max),
                    scrub: RefCell::new(None),
                    resume_after_scrub: Cell::new(false),
                    was_focused: Cell::new(false),
                    blur_sub: RefCell::new(None),
                });
                let focus_handle = input_for_blur.read(cx).focus_handle(cx);
                let shared_blur = shared.clone();
                let input_blur = input_for_blur.clone();
                let sub = cx.on_blur(&focus_handle, window, move |_view, window, cx| {
                    shared_blur.was_focused.set(false);
                    commit_time_input(&shared_blur, &input_blur, &on_seek_blur, window, cx);
                });
                *shared.blur_sub.borrow_mut() = Some(sub);
                shared
            })
            .read(cx)
            .clone();

        // New media (duration changed): the jump target resets to 0,
        // mirroring Tauri's `key={media.id}` remount of the scrubber.
        if (shared.last_max.get() - max).abs() > 1e-9 {
            shared.last_max.set(max);
            if shared.jump_value.get() != 0.0 || shared.scrub.borrow().is_some() {
                shared.jump_value.set(0.0);
                *shared.scrub.borrow_mut() = None;
                restore_time_input(&shared, &input, window, cx);
            }
        }

        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        let scrubbing = shared.scrub.borrow().is_some();
        // Keep the resting value synced to the playhead (Tauri's
        // controlled `time` prop): without this the first handle
        // drag starts from the stale jump target (0/last typed)
        // instead of wherever the cursor currently is. While the
        // field is focused (typing) or a scrub drag is active, the
        // user's value wins.
        if !focused && !scrubbing {
            let now = self.current_time.clamp(0.0, max);
            if (shared.jump_value.get() - now).abs() > 0.005 {
                shared.jump_value.set(now);
                restore_time_input(&shared, &input, window, cx);
            }
        }
        if !self.visible && !focused && !scrubbing {
            return div().w(px(field_w + 10.0)).h(px(20.0)).into_any_element();
        }

        // Window-level drag capture while scrubbing (DOM setPointerCapture
        // equivalent, same pattern as the timeline playhead drag).
        if scrubbing {
            let shared_move = shared.clone();
            let input_move = input.clone();
            let cb_move = self.on_seek.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, w, cx| {
                let Some(drag) = *shared_move.scrub.borrow() else {
                    return;
                };
                let delta = f64::from(ev.position.x) - f64::from(drag.start_x);
                let next = (drag.start_value + get_scrubbed_seconds(delta)).clamp(0.0, max);
                shared_move.jump_value.set(next);
                let formatted = format_scrub_timecode(next, max >= 3600.0);
                input_move.update(cx, |st, cx| st.set_value(formatted, w, cx));
                if let Some(ref cb) = cb_move {
                    cb(next, w, cx);
                }
            });
            let shared_up = shared.clone();
            let cb_up = self.on_scrub_end.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, _phase, w, cx| {
                if ev.button != MouseButton::Left {
                    return;
                }
                if shared_up.scrub.borrow_mut().take().is_some() {
                    let resume = shared_up.resume_after_scrub.get();
                    if let Some(ref cb) = cb_up {
                        cb(resume, w, cx);
                    }
                }
            });
        }

        let primary = tokens.primary();
        let (pill_bg, pill_border, pill_shadow): (Hsla, Hsla, Option<BoxShadow>) = if self.is_overlay {
            if tokens.dark {
                (
                    rgba(24, 24, 27, 1.0),
                    rgba(63, 63, 70, 0.9),
                    Some(BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.35)).blur_radius(px(12.0))),
                )
            } else {
                (
                    rgba(255, 255, 255, 1.0),
                    rgba(228, 228, 231, 0.9),
                    Some(BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.16)).blur_radius(px(12.0))),
                )
            }
        } else if tokens.dark {
            (rgba(255, 255, 255, 0.04), rgba(63, 63, 70, 0.7), None)
        } else {
            (rgba(255, 255, 255, 0.55), rgba(228, 228, 231, 0.8), None)
        };
        // Focus-within ring (Tauri `focus-within:ring-2 ring-primary/35`):
        // approximated with the border color since a ring would shift layout.
        let pill_border = if focused {
            primary.opacity(0.55)
        } else {
            pill_border
        };

        let input_focus = input.read(cx).focus_handle(cx);
        let shared_key = shared.clone();
        let input_key = input.clone();
        let cb_key = self.on_seek.clone();
        let shared_restore = shared.clone();
        let input_restore = input.clone();
        let shared_down = shared.clone();
        let input_down = input.clone();

        let mut field = div()
            .id(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "time-field".into(),
            ))
            .track_focus(&input_focus)
            .relative()
            .w(px(field_w))
            .h(px(20.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .text_center()
            // Same font/size as the toolbar's current-time readout
            // (Menlo 12px medium), not Tauri TimeInput's 11px UI font.
            .font_family("Menlo")
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .on_key_down(move |ev: &KeyDownEvent, w, cx| {
                match ev.keystroke.key.as_str() {
                    "enter" => {
                        commit_time_input(&shared_key, &input_key, &cb_key, w, cx);
                    }
                    "escape" => {
                        restore_time_input(&shared_restore, &input_restore, w, cx);
                    }
                    _ => {}
                }
            })
            .on_mouse_down(MouseButton::Left, move |_ev, w, cx| {
                // Select-all when the field gains focus (Tauri onFocus select).
                if !shared_down.was_focused.get() {
                    shared_down.was_focused.set(true);
                    input_down.update(cx, |st, cx| st.select_all(w, cx));
                }
            })
            .child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "time-entry".into(),
                    ))
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        Input::new(&input)
                            .small()
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .h_full()
                            // Font/alignment must be set on the Input
                            // itself (Styled refinement): parent div
                            // text styles don't reach the editor, which
                            // left-aligns by default — that left-shifted
                            // text made the handle gaps look uneven.
                            .font_family("Menlo")
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_center()
                            .aria_label(t_or("trim.jumpTo", "Jump to")),
                    ),
            );

        let scrub_start_for_handles = self.on_scrub_start.clone();
        let scrub_id = self.id.clone();
        let make_handle = |left: bool, suffix: &'static str| -> AnyElement {
            let shared_h = shared.clone();
            let input_h = input.clone();
            let start_cb = scrub_start_for_handles.clone();
            let handle_id = ElementId::NamedChild(
                std::sync::Arc::new(scrub_id.clone()),
                suffix.into(),
            );
            let inner = div()
                .id(handle_id.clone())
                .w(px(14.0))
                .h(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_col_resize()
                .opacity(0.45)
                .hover(|s| {
                    s.opacity(1.0)
                        .bg(if tokens.dark {
                            rgba(255, 255, 255, 0.1)
                        } else {
                            rgba(228, 228, 231, 0.7)
                        })
                })
                .on_mouse_down(MouseButton::Left, move |ev, w, cx| {
                    cx.stop_propagation();
                    let start_value = shared_h.jump_value.get();
                    let was_playing = start_cb
                        .as_ref()
                        .map(|cb| cb(w, cx))
                        .unwrap_or(false);
                    shared_h.resume_after_scrub.set(was_playing);
                    *shared_h.scrub.borrow_mut() = Some(ScrubDrag {
                        start_x: f32::from(ev.position.x),
                        start_value,
                    });
                    // The dragged value replaces any half-typed draft.
                    let formatted =
                        format_scrub_timecode(start_value, max >= 3600.0);
                    input_h.update(cx, |st, cx| st.set_value(formatted, w, cx));
                })
                .child(
                    CompressoIcon::new(CompressoIconName::DragHorizontal)
                        .size(12.0)
                        .color(muted),
                );
            // No tooltip/accessibility title on the scrub handles
            // (user annotation: the "Scrub time" tooltip is unwanted).
            let mut positioned = div()
                .absolute()
                .top(px(4.0))
                .bottom(px(4.0))
                .flex()
                .items_center();
            positioned = if left {
                positioned.left(px(2.0))
            } else {
                positioned.right(px(2.0))
            };
            positioned.child(inner).into_any_element()
        };

        let mut pill = div()
            .id(scrub_id.clone())
            .cursor_ew_resize()
            .h(px(20.0))
            .px(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(999.0))
            .border_1()
            .border_color(pill_border)
            .bg(pill_bg);
        if let Some(shadow) = pill_shadow {
            pill = pill.shadow(vec![shadow]);
        }

        // Handles are absolutely positioned inside the field (Tauri:
        // `left-0.5`/`right-0.5` of the TimeInput root), so their gaps
        // to the centered text are mirror-symmetric.
        field = field
            .child(make_handle(true, "handle-l"))
            .child(make_handle(false, "handle-r"));

        div()
            .relative()
            .flex()
            .flex_row()
            .child(pill.child(field))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_seconds_minutes_and_hours() {
        assert_eq!(parse_timecode("75"), Some(75.0));
        assert_eq!(parse_timecode("0"), Some(0.0));
        assert_eq!(parse_timecode("12.5"), Some(12.5));
        assert_eq!(parse_timecode("1:15"), Some(75.0));
        assert_eq!(parse_timecode("01:02.5"), Some(62.5));
        assert_eq!(parse_timecode(" 1 : 02 "), Some(62.0));
        assert_eq!(parse_timecode("90:00"), Some(5400.0));
        assert_eq!(parse_timecode("01:02:03"), Some(3723.0));
        assert_eq!(parse_timecode("01:02:03.5"), Some(3723.5));
        assert_eq!(parse_timecode("10:00:00"), Some(36000.0));
    }

    #[test]
    fn rejects_non_timecode_text() {
        for text in ["", "   ", "abc", "-1", "1:-2", "1::2", "1:2:3:4", "1:2s", ".5", "1.", "1:2."] {
            assert_eq!(parse_timecode(text), None, "{text:?}");
        }
    }

    #[test]
    fn scrubbing_direction_and_acceleration() {
        assert_eq!(get_scrubbed_seconds(0.0), 0.0);
        assert!((get_scrubbed_seconds(100.0) - 22.0).abs() < 1e-9);
        assert!((get_scrubbed_seconds(-100.0) + 22.0).abs() < 1e-9);
        let per_px_near = get_scrubbed_seconds(10.0) / 10.0;
        let per_px_far = get_scrubbed_seconds(100.0) / 100.0;
        assert!(per_px_far > per_px_near);
        assert!(get_scrubbed_seconds(200.0) > get_scrubbed_seconds(100.0) * 2.0);
    }

    #[test]
    fn formats_timecodes_like_tauri() {
        assert_eq!(format_scrub_timecode(0.0, false), "00:00.00");
        assert_eq!(format_scrub_timecode(75.25, false), "01:15.25");
        assert_eq!(format_scrub_timecode(3723.5, false), "01:02:03.50");
        assert_eq!(format_scrub_timecode(3723.5, true), "01:02:03.50");
        assert_eq!(format_scrub_timecode(5.0, true), "00:00:05.00");
        assert_eq!(format_scrub_timecode(5.0, false), "00:05.00");
    }
}

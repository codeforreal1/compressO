//! Single-media compression indicator with a shared spinner and rolling digits.
use super::progress::{RingFrame, RingMotion};
use crate::i18n::t_fmt;
use crate::ui::motion::anim;
use crate::ui::tokens::{rgb, rgba};
use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, ElementId, FontWeight, Hsla, IntoElement,
    ParentElement, PathBuilder, RenderOnce, Styled, Window,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::{Duration, Instant};

#[derive(IntoElement)]
pub struct CompressionProgress {
    id: gpui_kit::SharedString,
    progress: Option<f32>,
    generation: u64,
    side: f32,
    color: Hsla,
    playback: Option<f32>,
}

impl CompressionProgress {
    pub fn new(
        id: impl Into<gpui_kit::SharedString>,
        progress: Option<f32>,
        generation: u64,
        side: f32,
        color: Hsla,
    ) -> Self {
        Self {
            id: id.into(),
            progress,
            generation,
            side,
            color,
            playback: None,
        }
    }

    pub(crate) fn at_time(mut self, time: f32) -> Self {
        self.playback = Some(time);
        self
    }

    pub(crate) fn percent(progress: f32) -> u32 {
        if progress >= 1. {
            100
        } else {
            ((progress * 100. + 0.0001) as u32).min(99)
        }
    }
}

// Each encoder increment eases in over three polling intervals. Overlap
// increments so a new report never restarts an in-flight animation.
pub(crate) struct EncoderProgress {
    target: f32,
    pending: Vec<(Instant, f32)>,
}

impl EncoderProgress {
    pub(crate) fn new(value: f32) -> Self {
        Self {
            target: value,
            pending: Vec::new(),
        }
    }

    pub(crate) fn sample(&mut self, now: Instant, target: f32) -> f32 {
        const RAMP: f32 = 0.18;
        if target < self.target {
            // A new encoding pass supersedes all samples from the old one.
            self.pending.clear();
        } else if target > self.target {
            self.pending.push((now, target - self.target));
        }
        self.target = target;
        let mut remaining = 0.;
        self.pending.retain(|&(start, delta)| {
            let age = now.duration_since(start).as_secs_f32() / RAMP;
            if age >= 1. {
                return false;
            }
            remaining += delta * (1. - ease(age));
            true
        });
        (target - remaining).clamp(0., target)
    }
}

struct Motion {
    encoder: EncoderProgress,
    start: Instant,
    generation: u64,
    elapsed: f32,
    ring: RingMotion,
    known: bool,
}

impl Motion {
    fn new(start: Instant, generation: u64, progress: Option<f32>) -> Self {
        Self {
            start,
            generation,
            elapsed: 0.,
            encoder: EncoderProgress::new(progress.unwrap_or(0.)),
            known: progress.is_some(),
            ring: RingMotion::new(
                start,
                progress.is_none(),
                progress.unwrap_or(0.) * 100.,
                false,
            ),
        }
    }

    fn frame(&mut self, now: Instant, indicator: &CompressionProgress) -> RingFrame {
        let mut value = indicator.progress;
        if self.generation != indicator.generation {
            *self = Self::new(now, indicator.generation, value);
        }
        // A retry may report zero briefly. Keep the ring visible once the
        // encoder reports progress. The gallery explicitly supplies both modes.
        if indicator.playback.is_none() && self.known && value.is_none() {
            value = Some(0.);
        }
        self.known |= value.is_some();
        let clock = if let Some(time) = indicator.playback {
            let clock = self.start + Duration::from_secs_f32(time);
            if time < self.elapsed || time - self.elapsed > 0.5 {
                self.ring =
                    RingMotion::new(clock, value.is_none(), value.unwrap_or(0.) * 100., false);
            }
            self.elapsed = time;
            clock
        } else {
            value = value.map(|p| self.encoder.sample(now, p));
            self.elapsed = (now - self.start).as_secs_f32();
            now
        };
        self.ring.preview(clock, value)
    }
}

impl RenderOnce for CompressionProgress {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let now = Instant::now();
        let state = window.use_keyed_state(
            ElementId::Name(format!("{}-compression-motion", self.id).into()),
            cx,
            |_, _| Motion::new(now, self.generation, self.progress),
        );
        let (frame, time) =
            state.update(cx, |motion, _| (motion.frame(now, &self), motion.elapsed));
        if self.playback.is_none() {
            window.request_animation_frame();
        }
        let scale = self.side / 260.;
        let color = self.color;
        let number = Self::percent(frame.value / 100.);
        let mut layer = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), w, _| {
                        Dial {
                            w,
                            x: bounds.center().x.into(),
                            y: bounds.center().y.into(),
                            scale,
                            frame,
                            time,
                            color,
                        }
                        .paint();
                    },
                )
                .absolute()
                .inset_0(),
            );
        if frame.ring > 0. {
            layer = layer.child(
                div()
                    .opacity(ease((frame.ring - 0.36) / 0.64))
                    .child(rolling_percentage(&self.id, number, 36. * scale, rgb(255, 255, 255), window, cx)),
            );
        }
        layer
    }
}

pub(crate) fn ease(v: f32) -> f32 {
    let x = v.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// Time-driven activity shared by the circular and linear meters. The highlight
/// changes stroke length and opacity only, never the measured progress.
pub(crate) struct ActivityRipple {
    orbit: f32,
    pulse: f32,
    progress: f32,
    strength: f32,
}

impl ActivityRipple {
    pub(crate) fn new(time: f32, progress: f32, strength: f32) -> Self {
        Self {
            orbit: time / 5.6,
            pulse: 0.5 - 0.5 * (TAU * time / 2.8).cos(),
            progress,
            strength: strength * (1. - ease((progress - 0.99) / 0.01)),
        }
    }

    pub(crate) fn sample(&self, u: f32) -> Option<(f32, f32)> {
        if self.strength <= 0. {
            return None;
        }
        let orbit = ((TAU * (u - self.orbit)).cos() * 0.5 + 0.5).powi(26);
        let edge = (-((u - self.progress) * 34.).powi(2)).exp() * self.pulse;
        (orbit + edge >= 0.003).then(|| (
            self.strength * (6. * edge + 3. * orbit),
            self.strength * (0.24 * edge + 0.17 * orbit),
        ))
    }
}

// Draw in a 260-unit square.
struct Dial<'a> {
    w: &'a mut Window,
    x: f32,
    y: f32,
    scale: f32,
    frame: RingFrame,
    time: f32,
    color: Hsla,
}

impl Dial<'_> {
    // A shutter of angled vanes. A small travelling lift follows the active vane.
    fn paint(&mut self) {
        let RingFrame {
            head,
            sweep,
            trail,
            ring: open,
            value,
            ..
        } = self.frame;
        let p = value / 100.;
        let c = self.color;
        let t = self.time;
        let done = ease((p - 0.99) / 0.01);
        let n = 96;
        let radius = 22. + 41. * open;
        crate::ui::components::spinner::paint_spinner_arc(
            self.w,
            (self.x, self.y),
            radius * self.scale,
            (4. - 2.5 * open) * self.scale,
            c,
            head,
            sweep,
            trail,
            (1. - open).powi(3),
        );
        if open == 0. {
            return;
        }
        // Batch the solid and idle blades. Only the moving edge and the
        // opening transition need individually shaded strokes.
        let mut solid = None;
        let mut idle = None;
        let stroke = || PathBuilder::stroke(px(3.1 * self.scale));
        let polar = |r: f32, a: f32| {
            point(
                px(self.x + r * a.cos() * self.scale),
                px(self.y + r * a.sin() * self.scale),
            )
        };
        let dim = rgba(255, 255, 255, 0.21);
        // Motion follows elapsed time even when the encoder has no new
        // samples. Only measured progress controls the arc and digits.
        let ripple = ActivityRipple::new(t, p, ease((open - 0.75) / 0.25));
        let mut highlights = Vec::with_capacity(48);
        for i in 0..n {
            let u = i as f32 / n as f32;
            let a = u * TAU - FRAC_PI_2;
            let lift = (-((u - p) * 19.).powi(2)).exp() * (1. - done);
            let lit = ease((p - u) * n as f32);
            let r = 93. + lit * (10. + 4. * (a * 5. - t * 2.).sin()) + 17. * lift;
            let b = a + 0.115 + 0.08 * lift;
            let ink = if u < p {
                c.opacity(0.62 + 0.38 * lit)
            } else {
                rgba(255, 255, 255, 0.21 + 0.5 * lift)
            };
            // Unfurl outward from the moving tip in both directions. Each
            // blade grows from the arc and twists into its final angle.
            let distance = ((a - head) / TAU + 0.5).rem_euclid(1.) - 0.5;
            let distance = distance.abs();
            let grow = ease((open - distance * 0.92) / 0.54);
            if grow == 0. {
                continue;
            }
            let inner = radius + 8. * grow;
            let outer = inner + (r - 71.) * grow;
            let tip = a + (b - a) * grow;
            let start = polar(inner, a);
            let end = polar(outer, tip);
            let mut shaded = None;
            let group = if grow == 1. && lit == 1. {
                &mut solid
            } else if grow == 1. && u >= p && lift < 0.001 {
                &mut idle
            } else {
                &mut shaded
            };
            let path = group.get_or_insert_with(stroke);
            path.move_to(start);
            path.line_to(end);
            if let Some(path) = shaded {
                if let Ok(path) = path.build() {
                    self.w.paint_path(path, ink.opacity(grow));
                }
            }

            if let Some((extension, alpha)) = ripple.sample(u) {
                highlights.push((start, polar(outer + extension, tip), alpha));
            }
        }
        for (group, color) in [(solid, c), (idle, dim)] {
            if let Some(path) = group {
                if let Ok(path) = path.build() {
                    self.w.paint_path(path, color);
                }
            }
        }
        // Paint above both batches so the highlight crosses the active
        // edge without changing brightness abruptly.
        for (start, end, alpha) in highlights {
            let mut light = stroke();
            light.move_to(start);
            light.line_to(end);
            if let Ok(path) = light.build() {
                self.w.paint_path(path, rgba(255, 255, 255, alpha));
            }
        }
    }
}

/// Builds the absolute-inset progress layer for a dimmed compression preview.
///
/// `id_prefix` keeps keyed animation state separate between screens.
pub fn compression_progress_overlay(
    id_prefix: &'static str,
    pct: f32,
    generation: u64,
    bounds: (f32, f32),
    primary: Hsla,
    target_size_retry: Option<(u32, bool)>,
    estimate: Option<String>,
) -> AnyElement {
    let caption = target_size_retry
        .map(|(pass, on_cpu)| {
            if on_cpu {
                t_fmt(
                    "compression.retryingOnCpu",
                    "Retrying on CPU (pass {{pass}})…",
                    &[("pass", &pass.to_string())],
                )
            } else {
                t_fmt(
                    "compression.retryingTargetSize",
                    "Adjusting for target size (pass {{pass}})…",
                    &[("pass", &pass.to_string())],
                )
            }
        })
        .or(estimate);
    let reserved = if caption.is_some() { 84. } else { 24. };
    let side = (bounds.0 - 16.).min(bounds.1 - reserved).clamp(48., 440.);
    let mut overlay = div().absolute().inset_0().child(CompressionProgress::new(
        id_prefix,
        (pct > 0.).then_some(pct.min(1.)),
        generation,
        side,
        primary,
    ));
    if let Some(caption) = caption {
        overlay = overlay.child(
            div()
                .absolute()
                .bottom(px(14.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.55))
                        .border_1()
                        .border_color(rgba(255, 255, 255, 0.14))
                        .text_size(px(11.5))
                        .text_color(rgba(255, 255, 255, 0.90))
                        .child(caption),
                ),
        );
    }
    overlay.into_any_element()
}

pub(crate) fn rolling_percentage(
    id_prefix: &str,
    pct_int: u32,
    pct_font: f32,
    color: Hsla,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let cap_h = pct_font * 0.72;
    let slot_h = pct_font * 1.12;
    let digit_w = pct_font * 0.64;

    #[derive(Clone, Copy)]
    struct PctRollState {
        last_pct: u32,
        // Indexed right-to-left: [0] = ones, [1] = tens, [2] = hundreds.
        // Each tuple: (prev_digit, curr_digit, anim_gen).
        slots: [(char, char, u64); 3],
    }
    let roll_state = window.use_keyed_state(
        ElementId::Name(format!("{id_prefix}-pct-roll-state").into()),
        cx,
        |_w, _cx| {
            let s = format!("{pct_int}");
            let chars: Vec<char> = s.chars().rev().collect();
            let ch = |i: usize| chars.get(i).copied().unwrap_or(' ');
            PctRollState {
                last_pct: pct_int,
                slots: [(ch(0), ch(0), 0), (ch(1), ch(1), 0), (ch(2), ch(2), 0)],
            }
        },
    );
    let roll_snap = roll_state.update(cx, |st, _cx| {
        if st.last_pct != pct_int {
            let s = format!("{pct_int}");
            let chars: Vec<char> = s.chars().rev().collect();
            let reset = pct_int < st.last_pct;
            for i in 0..3 {
                let next_c = chars.get(i).copied().unwrap_or(' ');
                let (_, curr_c, gen) = st.slots[i];
                if reset {
                    st.slots[i] = (next_c, next_c, 0);
                } else if next_c != curr_c {
                    st.slots[i] = (curr_c, next_c, gen.wrapping_add(1));
                }
            }
            st.last_pct = pct_int;
        }
        *st
    });

    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(slot_h))
        .font_family("Poppins")
        .font_weight(FontWeight::BOLD)
        .text_size(px(pct_font))
        .text_color(color);
    // Render visible digit slots left-to-right (hundreds -> tens -> ones).
    for idx in (0..3).rev() {
        let (prev_c, curr_c, gen) = roll_snap.slots[idx];
        if curr_c == ' ' {
            continue;
        }
        let slot_cell = |ch: char| {
            div()
                .w(px(digit_w))
                .h(px(slot_h))
                .flex()
                .items_center()
                .justify_center()
                .child(ch.to_string())
        };
        if gen > 0 && prev_c != curr_c {
            let out_id = ElementId::Name(format!("{id_prefix}-pct-d{idx}-out-{gen}").into());
            let in_id = ElementId::Name(format!("{id_prefix}-pct-d{idx}-in-{gen}").into());
            let travel = cap_h * 0.85;
            let mut slot_box = div()
                .relative()
                .w(px(digit_w))
                .h(px(slot_h))
                .overflow_hidden();
            if prev_c != ' ' {
                slot_box = slot_box.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .child(slot_cell(prev_c))
                        .with_animation(out_id, anim(200), move |el, delta| {
                            el.top(px(-travel * delta)).opacity(1.0 - delta)
                        }),
                );
            }
            slot_box = slot_box.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .child(slot_cell(curr_c))
                    .with_animation(in_id, anim(200), move |el, delta| {
                        el.top(px(travel * (1.0 - delta))).opacity(delta)
                    }),
            );
            row = row.child(slot_box);
        } else {
            row = row.child(slot_cell(curr_c));
        }
    }
    row.child(
        div()
            .h(px(slot_h))
            .flex()
            .items_center()
            .justify_center()
            .child("%"),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_keeps_the_dial_but_a_new_job_starts_with_the_spinner() {
        let start = Instant::now();
        let mut motion = Motion::new(start, 1, None);
        let mut indicator = CompressionProgress::new("test", None, 1, 260., rgb(255, 128, 0));
        assert_eq!(motion.frame(start, &indicator).ring, 0.);
        indicator.progress = Some(0.42);
        let now = start + Duration::from_secs(1);
        assert_eq!(motion.frame(now, &indicator).ring, 0.);
        let now = now + Duration::from_secs(1);
        let frame = motion.frame(now, &indicator);
        assert_eq!(frame.ring, 1.);
        assert_eq!(frame.value, 42.);
        indicator.progress = None;
        assert_eq!(motion.frame(now, &indicator).ring, 1.);
        indicator.generation += 1;
        assert_eq!(motion.frame(now, &indicator).ring, 0.);
    }

    #[test]
    fn tiny_updates_move_between_polls_and_settle_without_drift() {
        let start = Instant::now();
        let mut motion = Motion::new(start, 1, Some(0.01));
        let mut indicator =
            CompressionProgress::new("test", Some(0.0101), 1, 260., rgb(255, 128, 0));
        let mut last = 1.;
        motion.frame(start, &indicator);
        for ms in (10..240).step_by(10) {
            if ms == 60 {
                indicator.progress = Some(0.0102);
            }
            let frame = motion.frame(start + Duration::from_millis(ms), &indicator);
            assert!(frame.value > last && frame.value <= 1.02);
            last = frame.value;
        }
        for ms in [240, 30000] {
            let frame = motion.frame(start + Duration::from_millis(ms), &indicator);
            assert_eq!(frame.value, 1.02);
        }
    }

    #[test]
    fn new_pass_discards_pending_increments() {
        let now = Instant::now();
        let mut encoder = EncoderProgress::new(0.6);
        encoder.sample(now, 0.9);
        assert_eq!(encoder.sample(now + Duration::from_millis(60), 0.), 0.);
        assert_eq!(encoder.sample(now + Duration::from_secs(1), 0.), 0.);
    }

    #[test]
    fn percentage_only_reaches_100_at_completion() {
        assert_eq!(CompressionProgress::percent(0.99999994), 99);
        assert_eq!(CompressionProgress::percent(1.), 100);
    }
}

//! CompressO Progress & CircularProgress (`src/components/Progress/index.tsx`).
//!
//! 1:1 visual port of HeroUI `Progress` and `CircularProgress`:
//! - `Progress`: linear pill bar (`Sm` 4px, `Md` 12px, `Lg` 16px), optional label + value label,
//!   determinate fill & smooth indeterminate sweep.
//! - `CircularProgress`: vector SVG-quality ring drawn via `PathBuilder::stroke`, sizes `Sm` (32px),
//!   `Md` (40px), `Lg` (48px), optional centered `value%` label, determinate & indeterminate modes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::{Duration, Instant};

use gpui_kit::{
    canvas, div, point, px, relative, Animation, AnimationExt, ElementId, FontWeight, Hsla,
    IntoElement, ParentElement, PathBuilder, RenderOnce, SharedString, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl ProgressSize {
    pub(crate) fn height_px(self) -> f32 {
        match self {
            Self::Sm => 4.0,
            Self::Md => 12.0,
            Self::Lg => 16.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ProgressColor {
    #[default]
    Primary,
    Success,
    Danger,
    Warning,
    Default,
}

impl ProgressColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Success => tokens.success(),
            Self::Danger => tokens.danger(),
            Self::Warning => tokens.warning(),
            Self::Default => tokens.muted_foreground(),
        }
    }
}

#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: f32,
    size: ProgressSize,
    color: ProgressColor,
    label: Option<SharedString>,
    show_value_label: bool,
    indeterminate: bool,
    dark_override: Option<bool>,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: ProgressSize::Md,
            color: ProgressColor::Primary,
            label: None,
            show_value_label: false,
            indeterminate: false,
            dark_override: None,
        }
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: ProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let mut tokens = ThemeTokens::from_cx(cx);
        if let Some(dark) = self.dark_override {
            tokens.dark = dark;
        }
        let h = self.size.height_px();
        let fill_color = self.color.resolve(&tokens);
        // Subtle track: a faint rail so the fill reads without a gray bar.
        let track_color = if tokens.dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(0, 0, 0, 0.08)
        };

        let mut root = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .font_family("Poppins");

        if self.label.is_some() || self.show_value_label {
            let mut header = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(14.0))
                .text_color(tokens.foreground());

            if let Some(lbl) = self.label {
                header = header.child(div().child(lbl));
            } else {
                header = header.child(div());
            }

            if self.show_value_label && !self.indeterminate {
                header = header.child(div().child(format!("{}%", self.value.round() as i32)));
            }

            root = root.child(header);
        }

        let track = div()
            .relative()
            .w_full()
            .h(px(h))
            .rounded_full()
            .bg(track_color)
            .overflow_hidden();

        let track = if self.indeterminate {
            let anim_id = self.id.clone();
            track.child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(relative(0.40))
                    .rounded_full()
                    .bg(fill_color)
                    .with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(1200)).repeat(),
                        |el, delta| {
                            // Sweep smoothly from -40% to 100%
                            let left_frac = -0.40 + delta * 1.40;
                            el.left(relative(left_frac))
                        },
                    ),
            )
        } else {
            let frac = (self.value / 100.0).clamp(0.0, 1.0);
            track.child(
                div()
                    .h_full()
                    .w(relative(frac))
                    .rounded_full()
                    .bg(fill_color),
            )
        };

        root.child(track)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CircularProgressSize {
    /// 24px ring (e.g. around the tray's CompressO logo).
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    Preparation,
}

impl CircularProgressSize {
    fn diameter_px(self) -> f32 {
        match self {
            Self::Xs => 24.0,
            Self::Sm => 32.0,
            Self::Md => 40.0,
            Self::Lg => 48.0,
            Self::Xl => 96.0,
            Self::Preparation => 136.0,
        }
    }

    fn font_px(self) -> f32 {
        match self {
            Self::Xs => 8.0,
            Self::Sm => 9.0,
            Self::Md => 10.0,
            Self::Lg => 11.0,
            Self::Xl | Self::Preparation => 15.0,
        }
    }
}

#[derive(IntoElement)]
pub struct CircularProgress {
    id: ElementId,
    value: f32,
    size: CircularProgressSize,
    color: ProgressColor,
    stroke_width: f32,
    show_value_label: bool,
    indeterminate: bool,
    on_dark: bool,
}

impl CircularProgress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: CircularProgressSize::Md,
            color: ProgressColor::Primary,
            stroke_width: 3.0,
            show_value_label: false,
            indeterminate: false,
            on_dark: false,
        }
    }

    /// Use crisp white value text and translucent white track (for rings over dark media scrims).
    pub fn on_dark(mut self, on_dark: bool) -> Self {
        self.on_dark = on_dark;
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: CircularProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke_width = width;
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

/// Paints a smooth circular arc using `PathBuilder::stroke`.
pub(crate) fn paint_arc(
    window: &mut Window,
    center_x: f32,
    center_y: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
    stroke_w: f32,
    color: Hsla,
) {
    if sweep_rad.abs() < 0.001 || radius <= 0.5 {
        return;
    }
    let steps = ((sweep_rad.abs() / TAU) * 64.0).ceil().clamp(6.0, 72.0) as usize;
    let mut pb = PathBuilder::stroke(px(stroke_w));
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_rad + sweep_rad * t;
        let pt = point(
            px(center_x + radius * angle.cos()),
            px(center_y + radius * angle.sin()),
        );
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Filled circle used as a round line cap at an arc endpoint.
pub(crate) fn paint_cap_circle(window: &mut Window, x: f32, y: f32, radius: f32, color: Hsla) {
    if radius <= 0.5 {
        return;
    }
    let steps = 16;
    let mut pb = PathBuilder::fill();
    for i in 0..steps {
        let angle = TAU * i as f32 / steps as f32;
        let pt = point(px(x + radius * angle.cos()), px(y + radius * angle.sin()));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// A single stroke for both modes. Keep the last painted geometry so even
/// a reversal halfway through a handoff starts at the visible position.
#[derive(Clone, Copy, Debug)]
pub(super) struct RingFrame {
    pub(super) head: f32,
    pub(super) sweep: f32,
    pub(super) trail: f32,
    pub(super) ring: f32,
    pub(super) value: f32,
    pub(super) label: f32,
}

impl RingFrame {
    fn determinate(value: f32, label: bool) -> Self {
        let sweep = TAU * (value / 100.);
        Self {
            head: sweep - FRAC_PI_2,
            sweep,
            trail: sweep - 2. * FRAC_PI_2,
            ring: 1.,
            value,
            label: if label { 1. } else { 0. },
        }
    }
}

const HANDOFF: f32 = 0.42;
const VALUE_TIME: f32 = 0.25;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

pub(super) struct RingMotion {
    visible: RingFrame,
    origin: RingFrame,
    spinning: bool,
    changed: Instant,
    aligning: bool,
    // Pick a forward destination once per handoff. Progress updates during
    // the handoff must not restart it or introduce an extra revolution.
    turn_offset: f32,
    value_from: f32,
    target: f32,
    tick: Instant,
}

impl RingMotion {
    pub(super) fn new(now: Instant, spinning: bool, value: f32, label: bool) -> Self {
        let mut visible = RingFrame::determinate(value, label);
        if spinning {
            let (head, trail) = super::spinner::spinner_angles(0.);
            visible = RingFrame {
                head,
                trail,
                sweep: FRAC_PI_2,
                ring: 0.,
                label: 0.,
                value: 0.,
            };
        }
        Self {
            visible,
            origin: visible,
            spinning,
            changed: now,
            aligning: false,
            turn_offset: 0.,
            value_from: value,
            target: value,
            tick: now,
        }
    }

    /// The compression dial supplies a per-frame value. Keep the spinner
    /// handoff without adding another layer of percentage smoothing.
    pub(super) fn preview(&mut self, now: Instant, progress: Option<f32>) -> RingFrame {
        let value = progress.unwrap_or(0.) * 100.;
        if !self.spinning && progress.is_some() {
            self.target = value;
            self.value_from = value;
        }
        self.sample(now, progress.is_none(), value, false).0
    }

    fn sample(
        &mut self,
        now: Instant,
        spinning: bool,
        value: f32,
        label: bool,
    ) -> (RingFrame, bool) {
        if spinning != self.spinning {
            self.origin = self.visible;
            self.spinning = spinning;
            self.changed = now;
            self.aligning = true;
            if !spinning {
                self.target = value;
                self.value_from = if self.origin.label > 0. {
                    self.origin.value
                } else {
                    value
                };
                self.tick = now;
                let destination = RingFrame::determinate(self.value_from, label).head;
                self.turn_offset = ((self.origin.head - destination) / TAU).ceil() * TAU;
            }
        }
        let age = (now - self.changed).as_secs_f32();
        self.aligning &= age < HANDOFF;
        let blend = if self.aligning {
            ease(age / HANDOFF)
        } else {
            1.
        };
        let from = self.origin;
        if spinning {
            // Rotate the shared HeroSpinner relative to the actual endpoint,
            // including when the backend resets the reported value to zero.
            let phase = (age / 0.8).fract();
            let (head, trail) = super::spinner::spinner_angles(phase);
            let (first_head, first_trail) = super::spinner::spinner_angles(0.);
            let turn = head - first_head;
            let gap = from.head - FRAC_PI_2 - from.trail;
            let trail_offset = gap.sin().atan2(gap.cos());
            self.visible = RingFrame {
                head: from.head + turn,
                sweep: mix(from.sweep, FRAC_PI_2, blend),
                trail: from.trail + trail_offset * blend + trail - first_trail,
                ring: from.ring * (1. - blend),
                value: from.value,
                label: from.label * (1. - blend),
            };
            return (self.visible, true);
        }

        if self.target != value {
            self.value_from = self.visible.value;
            self.target = value;
            self.tick = now;
        }
        let tick = (now - self.tick).as_secs_f32() / VALUE_TIME;
        let displayed = mix(self.value_from, self.target, ease(tick));
        let mut frame = RingFrame::determinate(displayed, label);
        if self.aligning {
            frame.head = mix(from.head, frame.head + self.turn_offset, blend);
            frame.sweep = mix(from.sweep, frame.sweep, blend);
            frame.trail = from.trail + frame.head - from.head;
            frame.ring = mix(from.ring, 1., blend);
            frame.label = mix(from.label, frame.label, blend);
        }
        self.visible = frame;
        (
            frame,
            self.aligning || (tick < 1. && self.value_from != self.target),
        )
    }
}

impl RenderOnce for CircularProgress {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let side = self.size.diameter_px();
        let stroke_w = self.stroke_width;
        let fill_color = self.color.resolve(&tokens);
        let track_color = if self.on_dark {
            rgba(255, 255, 255, 0.12)
        } else if tokens.dark {
            rgba(255, 255, 255, 0.08)
        } else {
            rgba(0, 0, 0, 0.08)
        };
        let value_color = if self.on_dark {
            rgba(255, 255, 255, 0.96)
        } else {
            tokens.foreground()
        };
        // Preparation can report a real 0%. Other jobs use zero for unknown progress.
        let spinning = self.indeterminate
            || (self.value <= 0.0 && !matches!(self.size, CircularProgressSize::Preparation));
        let now = Instant::now();
        let motion = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(self.id), "cp-motion".into()),
            cx,
            |_, _| RingMotion::new(now, spinning, self.value, self.show_value_label),
        );
        let (frame, animating) = motion.update(cx, |state, _| {
            state.sample(now, spinning, self.value, self.show_value_label)
        });
        if animating {
            window.request_animation_frame();
        }

        let mut root = div()
            .relative()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins")
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        let center = bounds.center();
                        let x = f32::from(center.x);
                        let y = f32::from(center.y);
                        let r = f32::from(bounds.size.width.min(bounds.size.height)) * 0.5
                            - stroke_w * 0.5
                            - 1.;
                        if frame.ring > 0. {
                            paint_arc(
                                window,
                                x,
                                y,
                                r,
                                0.,
                                TAU,
                                stroke_w,
                                track_color.opacity(frame.ring),
                            );
                        }
                        super::spinner::paint_spinner_arc(
                            window,
                            (x, y),
                            r,
                            stroke_w,
                            fill_color,
                            frame.head,
                            frame.sweep,
                            frame.trail,
                            1. - frame.ring,
                        );
                    },
                )
                .absolute()
                .inset_0(),
            );
        if frame.label > 0. {
            root = root.child(
                div()
                    .text_size(px(self.size.font_px()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(value_color)
                    .opacity(frame.label)
                    .child(format!("{}%", frame.value.round() as i32)),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_arc(a: RingFrame, b: RingFrame) {
        assert!((a.head.cos() - b.head.cos()).abs() < 0.0001);
        assert!((a.head.sin() - b.head.sin()).abs() < 0.0001);
        assert!((a.sweep - b.sweep).abs() < 0.0001);
        assert!((a.ring - b.ring).abs() < 0.0001);
        assert!((a.label - b.label).abs() < 0.0001);
        if a.ring < 1. {
            assert!((a.trail - b.trail).sin().abs() < 0.0001);
            assert!((a.trail - b.trail).cos() > 0.9999);
        }
    }

    #[test]
    fn zero_reset_keeps_the_visible_tip_and_label() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut motion = RingMotion::new(now, false, 36., true);
        motion.sample(now, false, 90., true);
        let (mid, _) = motion.sample(at(125), false, 90., true);
        assert_eq!(mid.value, 63.);
        let (start, _) = motion.sample(at(140), true, 0., false);
        same_arc(mid, start);
        assert_eq!(start.value, mid.value);
        let (spinner, _) = motion.sample(at(940), true, 0., false);
        assert_eq!(spinner.ring, 0.);
        assert!((spinner.sweep - FRAC_PI_2).abs() < 0.0001);
        assert!((spinner.head - mid.head).abs() < 0.0001);
    }

    #[test]
    fn arbitrary_spinner_phases_and_mid_morph_reversals_keep_the_visible_arc() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        for phase in [0, 120, 367, 799, 1043] {
            let mut motion = RingMotion::new(now, true, 0., false);
            let (spinner, _) = motion.sample(at(phase), true, 0., false);
            same_arc(spinner, motion.sample(at(phase), false, 68., true).0);
            let (partial, _) = motion.sample(at(phase + 150), false, 68., true);
            same_arc(partial, motion.sample(at(phase + 155), true, 0., false).0);
            let (reverse, _) = motion.sample(at(phase + 250), true, 0., false);
            same_arc(reverse, motion.sample(at(phase + 251), false, 71., true).0);
            motion.sample(at(phase + 300), false, 84., true);
            let (settled, active) = motion.sample(at(phase + 680), false, 84., true);
            same_arc(settled, RingFrame::determinate(84., true));
            assert!(!active);
        }
    }
}

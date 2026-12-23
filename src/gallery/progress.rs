//! Dev-only playback controls for the shared compression indicator.
use crate::core::paths::format_bytes;
use crate::ui::components::compression_result::CompressionResult;

const FINISH: f32 = 1.4;
const DURATION: f32 = 5.;
const INPUT: u64 = 30 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
struct Sample(u64);

impl Sample {
    const SMALLER: Self = Self(8_808_038);
    const ALL: [Self; 3] = [Self::SMALLER, Self(INPUT), Self(35_861_299)];
    fn output_text(self) -> String {
        format_bytes(self.0)
    }
    fn label(self) -> String {
        format!("30 MB → {}", self.output_text())
    }
}
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, linear_color_stop, linear_gradient, point, px, AnyElement, Context, FontWeight,
    PathBuilder, Window,
};

use super::ComponentGalleryView;
use crate::i18n::{t, t_fmt};
use crate::ui::components::compression_progress::CompressionProgress;
use crate::ui::components::progress::paint_cap_circle;
use crate::ui::tokens::{rgb, rgba, ThemeTokens};
use crate::ui::{Button, CompressoIconName, Slider};

const MORPH: f32 = 0.44;
const SPIN: f32 = 0.8;
const INTRO: f32 = 2. * SPIN + MORPH;
// Simulate losing progress data during a job, then resuming at the same value.
const INTERRUPT: f32 = RUN * 0.42;
const LOADING: f32 = 1.18; // Deliberately ends partway through a rotation.
const WAIT: f32 = MORPH * 2. + LOADING;
const RUN: f32 = 14.;
const HOLD: f32 = 2.;
const PERIOD: f32 = INTRO + RUN + WAIT + HOLD;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Completion(Sample),
    Slow,
    Stalled,
    Normal,
}

pub(super) struct Playback {
    mode: Mode,
    baseline: f32,
    start: Option<Instant>,
    offset: f32,
    landscape: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            mode: Mode::Completion(Sample::SMALLER),
            baseline: 0.01,
            start: Some(Instant::now()),
            offset: 0.,
            landscape: true,
        }
    }
}

impl Playback {
    fn time(&self) -> f32 {
        let time = self.offset + self.start.map_or(0., |s| s.elapsed().as_secs_f32());
        if matches!(self.mode, Mode::Completion(_)) {
            time % DURATION
        } else if self.mode == Mode::Normal {
            time % PERIOD
        } else {
            time
        }
    }

    fn frame(&self, time: f32) -> Frame {
        if matches!(self.mode, Mode::Completion(_)) {
            return Frame {
                progress: 0.9 + 0.1 * (time / FINISH).min(1.),
                loading: false,
            };
        }
        if self.mode == Mode::Normal {
            return Frame::new(time);
        }
        let delta = if self.mode == Mode::Slow {
            time / 3000.
        } else {
            0.
        };
        Frame {
            progress: (self.baseline + delta).min(1.),
            loading: false,
        }
    }

    fn select(&mut self, mode: Mode) {
        let current = self.frame(self.time()).progress;
        self.mode = mode;
        self.restart();
        if current > 0. && current < 1. {
            self.baseline = current;
            if mode == Mode::Normal {
                self.offset = Frame::seek(current * 100.);
            }
        }
    }

    fn seek(&mut self, percent: f32) {
        self.start = None;
        if matches!(self.mode, Mode::Completion(_)) {
            self.offset = percent * DURATION / 100.;
        } else if self.mode == Mode::Normal {
            self.offset = Frame::seek(percent);
        } else {
            self.baseline = percent / 100.;
            self.offset = 0.;
        }
    }

    pub(super) fn restart(&mut self) {
        self.baseline = 0.01;
        self.offset = 0.;
        self.start = Some(Instant::now());
    }

    fn toggle(&mut self) {
        self.offset = self.time();
        self.start = self.start.is_none().then(Instant::now);
    }
}

fn ease(v: f32) -> f32 {
    let x = v.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

struct Frame {
    progress: f32,
    loading: bool,
}

impl Frame {
    fn new(time: f32) -> Self {
        let elapsed = time - INTRO;
        let wait = elapsed - INTERRUPT;
        Self {
            progress: ((elapsed - wait.clamp(0., WAIT)) / RUN).clamp(0., 1.),
            loading: elapsed < -MORPH || (0.0..MORPH + LOADING).contains(&wait),
        }
    }

    fn seek(percent: f32) -> f32 {
        let elapsed = RUN * percent / 100.;
        INTRO + elapsed + if elapsed >= INTERRUPT { WAIT } else { 0. }
    }
}

// A local sample frame with bright and dark regions to test overlay contrast.
fn landscape() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |b, (), w, _| {
            let x = f32::from(b.origin.x);
            let y = f32::from(b.origin.y);
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            let unit = height.min(width * 0.6);
            for (radius, alpha) in [
                (0.22, 0.022),
                (0.17, 0.033),
                (0.125, 0.046),
                (0.085, 0.073),
                (0.055, 0.75),
            ] {
                paint_cap_circle(
                    w,
                    x + width * 0.18,
                    y + height * 0.39,
                    unit * radius,
                    rgba(255, 201, 150, alpha),
                );
            }
            for (level, color) in [
                rgb(91, 73, 84),
                rgb(63, 56, 76),
                rgb(42, 43, 62),
                rgb(28, 31, 47),
                rgb(16, 20, 32),
            ]
            .into_iter()
            .enumerate()
            {
                let mut ridge = PathBuilder::fill();
                ridge.move_to(point(px(x), px(y + height)));
                let k = level as f32;
                for i in 0..=240 {
                    let u = i as f32 / 240.;
                    let phase = 13. * u + k * 4.1;
                    let h = 0.49
                        + 0.099 * k
                        + 0.071 * (phase * 0.6).sin()
                        + 0.04 * (phase * 1.6).cos()
                        + 0.017 * (phase * 4.).sin()
                        + 0.007 * (phase * 12.).cos()
                        + 0.004 * (phase * 28.).sin();
                    ridge.line_to(point(px(x + width * u), px(y + height * h)));
                }
                ridge.line_to(point(px(x + width), px(y + height)));
                ridge.close();
                if let Ok(path) = ridge.build() {
                    w.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) fn render(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let state = &view.progress;
    let running = state.start.is_some();
    if running {
        window.request_animation_frame();
    }
    let time = state.time();
    let f = state.frame(time);
    let sample = if let Mode::Completion(sample) = state.mode {
        Some(sample)
    } else {
        None
    };
    let alpha = if sample.is_some() {
        ease(time / 0.18) * ease((DURATION - time) / 0.3)
    } else if state.mode == Mode::Normal {
        ease(time / 0.25) * ease((PERIOD - time) / 0.32)
    } else {
        1.
    };
    let viewport = window.viewport_size();
    let height = (f32::from(viewport.height) - 270.).clamp(340., 860.);
    let side = (height - 104.)
        .min(440.)
        .min(f32::from(viewport.width) - 300.)
        .max(160.);
    let mut stage = div()
        .w_full()
        .h(px(height))
        .relative()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(rgb(22, 23, 28))
        .flex()
        .flex_col()
        .items_center()
        .justify_center();
    if state.landscape {
        stage = stage
            .bg(linear_gradient(
                170.,
                linear_color_stop(rgb(17, 27, 49), 0.),
                linear_color_stop(rgb(184, 109, 92), 1.),
            ))
            .child(landscape());
    }
    let progress = CompressionProgress::new(
        "gallery-progress",
        (!f.loading).then_some(f.progress),
        0,
        side,
        tokens.primary(),
    )
    .at_time(time);
    let result = sample.and_then(|s| CompressionResult::new(INPUT, s.0));
    let cross = if result.is_some() {
        CompressionResult::crossfade(time - FINISH)
    } else {
        0.
    };
    let mut display = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .opacity(if sample.is_some() && result.is_none() {
            alpha * (1. - ease((time - FINISH) / 0.16))
        } else {
            alpha
        })
        .when(cross < 1., |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(1. - cross)
                    .child(progress),
            )
        })
        .child(
            div()
                .absolute()
                .bottom(px(26.))
                .text_size(px(13.))
                .text_color(rgba(255, 255, 255, 0.86))
                .child(if f.loading {
                    t("preview.estimatingSize").to_owned()
                } else if f.progress >= 1. {
                    t("batch.completed").to_owned()
                } else {
                    t_fmt(
                        "preview.estimatedSize",
                        "",
                        &[("size", &sample.unwrap_or(Sample::SMALLER).output_text())],
                    )
                }),
        );
    if let Some(result) = result.filter(|_| cross > 0.) {
        display = display.child(
            div()
                .absolute()
                .inset_0()
                .opacity(cross)
                .child(result.result(time - FINISH, side / 260., tokens.primary())),
        );
    }
    let entity = cx.entity().downgrade();
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("settings.dropZone.compression.title")),
                )
                .child(
                    div().flex().gap(px(4.)).children(
                        [
                            (Mode::Slow, "Slow · 1% / 30s"),
                            (Mode::Stalled, "Stalled"),
                            (Mode::Normal, "Normal"),
                        ]
                        .into_iter()
                        .map(|(mode, label)| {
                            let button = Button::new(label).sm().flat().label(label);
                            let button = if mode == state.mode {
                                button.primary()
                            } else {
                                button
                            };
                            button.on_click(cx.listener(move |this, _, _, cx| {
                                this.progress.select(mode);
                                cx.notify();
                            }))
                        }),
                    ),
                )
                .child(
                    Button::new("backdrop")
                        .sm()
                        .flat()
                        .start_content(
                            crate::ui::CompressoIcon::new(CompressoIconName::Image)
                                .size(15.)
                                .color(if state.landscape {
                                    tokens.primary()
                                } else {
                                    tokens.foreground()
                                }),
                        )
                        .label(t("settings.general.preview.title"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.progress.landscape = !this.progress.landscape;
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(div().text_size(px(13.)).child(t("batch.completed")))
                .children(Sample::ALL.into_iter().map(|variant| {
                    let button = Button::new(variant.label())
                        .sm()
                        .flat()
                        .label(variant.label());
                    let button = if sample == Some(variant) {
                        button.primary()
                    } else {
                        button
                    };
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        this.progress.select(Mode::Completion(variant));
                        cx.notify();
                    }))
                })),
        )
        .child(stage.child(display))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    Button::new("play")
                        .sm()
                        .flat()
                        .icon_only()
                        .icon(
                            if running {
                                CompressoIconName::Pause
                            } else {
                                CompressoIconName::Play
                            },
                            16.,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.progress.toggle();
                            cx.notify();
                        })),
                )
                .child(
                    div().flex_1().child(
                        Slider::new("progress-seek")
                            .min(0.)
                            .max(100.)
                            .step(0.1)
                            .value(if sample.is_some() {
                                (time / DURATION) as f64 * 100.
                            } else {
                                f.progress as f64 * 100.
                            })
                            .value_text(format!("{}%", CompressionProgress::percent(f.progress)))
                            .value_color(tokens.primary())
                            .on_change(move |v, _, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.progress.seek(v as f32);
                                    cx.notify();
                                });
                            }),
                    ),
                )
                .child(
                    Button::new("restart")
                        .sm()
                        .flat()
                        .start_content(
                            crate::ui::CompressoIcon::new(CompressoIconName::RotateLeft)
                                .size(14.)
                                .color(tokens.foreground()),
                        )
                        .label(t("settings.general.preview.restart"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.progress.restart();
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_and_stalled_keep_progress_independent_of_activity() {
        let mut demo = Playback {
            mode: Mode::Slow,
            ..Default::default()
        };
        assert_eq!(demo.frame(0.).progress, 0.01);
        assert_eq!(demo.frame(30.).progress, 0.02);
        demo.seek(42.);
        demo.select(Mode::Stalled);
        assert_eq!(demo.frame(600.).progress, 0.42);
        demo.seek(75.);
        assert_eq!(demo.frame(30.).progress, 0.75);
    }

    #[test]
    fn completion_timeline_includes_the_result_after_100_percent() {
        let mut demo = Playback::default();
        for sample in Sample::ALL {
            demo.select(Mode::Completion(sample));
            assert!(demo.frame(FINISH - 0.01).progress < 1.);
            assert_eq!(demo.frame(FINISH).progress, 1.);
            demo.seek(75.);
            assert!(demo.start.is_none());
            assert_eq!(demo.time(), DURATION * 0.75);
            assert_eq!(demo.frame(demo.time()).progress, 1.);
        }
    }

    #[test]
    fn scrub_to_known_progress() {
        for percent in 0..=100 {
            let current = Frame::new(Frame::seek(percent as f32));
            assert!((current.progress * 100. - percent as f32).abs() < 0.001);
            assert!(!current.loading);
        }
    }
}

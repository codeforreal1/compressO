//! Gallery-only playback. Each lane starts the next file independently.
use super::ComponentGalleryView;
use crate::core::paths::format_bytes;
use crate::i18n::t;
use crate::ui::components::{
    compression_progress::CompressionProgress, progress::paint_cap_circle,
};
use crate::ui::tokens::{rgb, rgba, ThemeTokens};
use crate::ui::{Button, CompressoIcon, CompressoIconName as Icon, Slider, TabItem, Tabs};
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, linear_color_stop, linear_gradient, point, px, AnyElement, Context, FontWeight,
    PathBuilder, Window,
};
use std::time::Instant;

const INTRO: f32 = 2.;
const HOLD: f32 = 5.6;
const PERIOD: f32 = INTRO + HOLD + 16.;
// Stall the simulated encoder for one orbit. The activity clock keeps running.
fn encoder_time(clock: f32) -> f32 {
    let elapsed = clock - INTRO;
    elapsed - (elapsed - 7.).clamp(0., HOLD)
}
const MB: u64 = 1024 * 1024;
pub(super) struct Playback {
    start: Option<Instant>,
    offset: f32,
    filter: Option<Icon>,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            start: Some(Instant::now()),
            offset: 0.,
            filter: None,
        }
    }
}
impl Playback {
    fn time(&self) -> f32 {
        (self.offset + self.start.map_or(0., |s| s.elapsed().as_secs_f32())) % PERIOD
    }
    fn pause_at(&mut self, time: f32) {
        self.start = None;
        self.offset = time.min(PERIOD - 0.001);
    }
}
struct Sample {
    name: &'static str,
    kind: Icon,
    input: u64,
    output: u64,
    start: f32,
    end: f32,
}
const FILES: [Sample; 6] = [
    Sample {
        name: "Alpine glow.mp4",
        kind: Icon::Video,
        input: 92 * MB,
        output: 34 * MB,
        start: 0.,
        end: 6.2,
    },
    Sample {
        name: "Blue hour.jpg",
        kind: Icon::Image,
        input: 12 * MB,
        output: 3 * MB,
        start: 0.,
        end: 2.4,
    },
    Sample {
        name: "Field notes.wav",
        kind: Icon::Music,
        input: 36 * MB,
        output: 15 * MB,
        start: 0.,
        end: 4.4,
    },
    Sample {
        name: "Sunset ridge.png",
        kind: Icon::Image,
        input: 18 * MB,
        output: 8 * MB,
        start: 2.55,
        end: 5.2,
    },
    Sample {
        name: "Coastline.mov",
        kind: Icon::Video,
        input: 78 * MB,
        output: 27 * MB,
        start: 6.35,
        end: 12.,
    },
    Sample {
        name: "Afterglow.m4a",
        kind: Icon::Music,
        input: 14 * MB,
        output: 15 * MB,
        start: 4.55,
        end: 8.6,
    },
];
fn ease(x: f32) -> f32 {
    let u = x.clamp(0., 1.);
    u * u * (3. - 2. * u)
}
impl Sample {
    fn progress(&self, time: f32) -> f32 {
        ((time - self.start) / (self.end - self.start)).clamp(0., 1.)
    }
    fn reveal(&self, time: f32) -> f32 {
        ease((time - self.end - 0.1) / 0.48)
    }
}

// Self-contained sample artwork, no file access or thumbnail decoding.
pub(super) fn thumbnail(index: usize) -> impl IntoElement {
    let (top, base, ink) = match index {
        0 => (rgb(94, 80, 120), rgb(255, 170, 106), (40, 29, 63)),
        1 => (rgb(23, 51, 115), rgb(145, 214, 245), (8, 33, 76)),
        2 => (rgb(98, 45, 93), rgb(212, 98, 98), (255, 224, 194)),
        3 => (rgb(225, 97, 67), rgb(255, 202, 119), (100, 37, 48)),
        4 => (rgb(21, 92, 118), rgb(136, 222, 201), (8, 52, 65)),
        _ => (rgb(53, 44, 112), rgb(85, 121, 192), (215, 230, 255)),
    };
    div()
        .absolute()
        .inset_0()
        .bg(linear_gradient(
            155.,
            linear_color_stop(top, 0.),
            linear_color_stop(base, 1.),
        ))
        .child(
            canvas(
                |_, _, _| {},
                move |b, (), w, _| {
                    let x = f32::from(b.origin.x);
                    let y = f32::from(b.origin.y);
                    let width = f32::from(b.size.width);
                    let h = f32::from(b.size.height);
                    let seed = index as f32;
                    if matches!(FILES[index].kind, Icon::Music) {
                        for i in 0..60 {
                            let u = (i as f32 + 0.5) / 60.;
                            let amplitude = 0.018
                                + 0.27
                                    * (u * std::f32::consts::PI).sin()
                                    * (u * 11. + seed).sin().abs()
                                    * (0.45 + 0.55 * (u * 117.).cos().abs());
                            w.paint_quad(
                                gpui_kit::fill(
                                    gpui_kit::Bounds::new(
                                        point(
                                            px(x + width * (0.07 + 0.86 * u)),
                                            px(y + h * (0.5 - amplitude)),
                                        ),
                                        gpui_kit::size(px(2.), px(h * amplitude * 2.)),
                                    ),
                                    rgba(ink.0, ink.1, ink.2, 0.88),
                                )
                                .corner_radii(px(1.)),
                            );
                        }
                        return;
                    }
                    let sun = x + width * if index % 2 == 0 { 0.72 } else { 0.29 };
                    for (size, opacity) in [(0.31, 0.05), (0.22, 0.08), (0.13, 0.92)] {
                        paint_cap_circle(
                            w,
                            sun,
                            y + h * 0.37,
                            h * size,
                            rgba(255, 241, 202, opacity),
                        );
                    }
                    for level in 0..5 {
                        let k = level as f32;
                        let mut path = PathBuilder::fill();
                        path.move_to(point(px(x), px(y + h)));
                        for i in 0..=128 {
                            let u = i as f32 / 128.;
                            let phase = seed * 7. + u * 8. + k * 3.8;
                            let ridge = (phase.sin() * 0.095
                                + (phase * 2.7).cos() * 0.032
                                + (phase * 13.).sin() * 0.007)
                                * (1. - k * 0.12);
                            let v = 0.44 + k * 0.113 + ridge;
                            path.line_to(point(px(x + width * u), px(y + h * v)));
                        }
                        path.line_to(point(px(x + width), px(y + h)));
                        path.close();
                        if let Ok(p) = path.build() {
                            w.paint_path(p, rgba(ink.0, ink.1, ink.2, 0.24 + k * 0.15));
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
}

fn card(i: usize, time: f32, clock: f32, height: f32, tokens: &ThemeTokens) -> impl IntoElement {
    let file = &FILES[i];
    let p = file.progress(time);
    let reveal = file.reveal(time);
    let started = time >= file.start;
    let done = time >= file.end;
    let age = (time - file.start).max(0.);
    let mut art = div()
        .relative()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .child(thumbnail(i));
    if time >= 0. && reveal < 1. {
        let enter = ease(age / 0.24);
        art = art.child(div().absolute().inset_0().bg(rgba(
            6,
            8,
            16,
            (0.18 + 0.44 * enter) * (1. - reveal),
        )));
        if started {
            art = art.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(enter * (1. - reveal))
                    .child(
                        CompressionProgress::new(
                            file.name,
                            if age < 0.38 { None } else { Some(p) },
                            0,
                            height.min(180.) * (1.05 - 0.55 * reveal),
                            tokens.primary(),
                        )
                        .at_time((clock - INTRO - file.start).max(0.)),
                    ),
            );
        } else {
            art = art.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .rounded_full()
                            .px(px(10.))
                            .py(px(4.))
                            .bg(rgba(5, 9, 20, 0.56))
                            .text_color(rgb(255, 255, 255))
                            .text_size(px(11.))
                            .child(t("queue.status.waiting")),
                    ),
            );
        }
    }
    let smaller = file.output < file.input;
    let mut sizes = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(12.))
        .text_color(tokens.muted_foreground())
        .child(format_bytes(file.input));
    if done {
        sizes = sizes.child(
            div()
                .opacity(reveal)
                .child(format!("→ {}", format_bytes(file.output))),
        );
        if smaller {
            sizes = sizes.child(div().flex_1()).child(
                div()
                    .opacity(reveal)
                    .text_color(tokens.success_flat_text())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::components::compression_result::savings_label(
                        (1. - file.output as f32 / file.input as f32) * 100.,
                        file.output,
                    )),
            );
        }
    }
    div()
        .flex_1()
        .min_w(px(0.))
        .rounded(px(13.))
        .border_1()
        .border_color(tokens.border())
        .bg(tokens.surface())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(art)
        .child(
            div()
                .px(px(12.))
                .py(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            CompressoIcon::new(file.kind)
                                .size(15.)
                                .color(tokens.muted_foreground()),
                        )
                        .child(file.name),
                )
                .child(sizes),
        )
}

// Match the main batch calculation. A waiting file contributes zero, a completed
// file contributes one, and the ripple never changes the measured fraction.
fn overall(files: &[usize], time: f32) -> f32 {
    files.iter().map(|&i| FILES[i].progress(time)).sum::<f32>() / files.len() as f32
}

fn summary(
    files: &[usize],
    clock: f32,
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> impl IntoElement {
    let time = encoder_time(clock);
    let end = files.iter().map(|&i| FILES[i].end).fold(0., f32::max);
    let elapsed = time - end;
    let progress = overall(files, time);
    let input = files.iter().map(|&i| FILES[i].input).sum::<u64>();
    let output = files.iter().map(|&i| FILES[i].output).sum::<u64>();
    crate::ui::components::batch_progress::BatchProgress {
        count: files.len(),
        completed: files.iter().filter(|&&i| time >= FILES[i].end).count(),
        input,
        output,
        progress,
        time: clock - INTRO,
        elapsed,
        paused: false,
        status: None,
    }
    .render(tokens, window, cx)
}

pub(super) fn render(
    view: &ComponentGalleryView,
    tokens: &ThemeTokens,
    window: &mut Window,
    cx: &mut Context<ComponentGalleryView>,
) -> AnyElement {
    let time = view.batch.time();
    let files: Vec<_> = (0..FILES.len())
        .filter(|&i| view.batch.filter.is_none_or(|kind| kind == FILES[i].kind))
        .collect();
    let filters = [
        ("all", "mediaConfig.all", None),
        ("video", "batch.label_videos", Some(Icon::Video)),
        ("image", "batch.label_images", Some(Icon::Image)),
        ("audio", "batch.label_audio", Some(Icon::Music)),
    ];
    let selected = filters.iter().find(|f| f.2 == view.batch.filter).unwrap().0;
    let owner = cx.entity().downgrade();
    let tabs = Tabs::new(
        "demo-batch-filter",
        filters
            .iter()
            .map(|&(key, label, _)| TabItem::new(key, t(label)))
            .collect(),
    )
    .tab_height(25.)
    .font_size(11.)
    .selected_key(selected)
    .on_change(move |key, _, cx| {
        let _ = owner.update(cx, |v, cx| {
            v.batch.filter = filters
                .iter()
                .find(|f| f.0 == key.as_ref())
                .and_then(|f| f.2);
            cx.notify();
        });
    });
    let running = view.batch.start.is_some();
    if running {
        window.request_animation_frame();
    }
    let entity = cx.entity().downgrade();

    let width = (f32::from(window.viewport_size().width) - 258.).clamp(300., 1320.);
    let columns = if width < 490. {
        1
    } else if width < 730. {
        2
    } else {
        3
    };
    let height = (width / columns as f32 * 0.54).clamp(116., 232.);
    let controls = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            Button::new("batch-toggle")
                .sm()
                .flat()
                .icon_only()
                .icon(if running { Icon::Pause } else { Icon::Play }, 16.)
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.batch.start.is_some() {
                        v.batch.pause_at(v.batch.time());
                    } else {
                        v.batch.start = Some(Instant::now());
                    }
                    cx.notify();
                })),
        )
        .child(
            div().flex_1().child(
                Slider::new("batch-seek")
                    .min(0.)
                    .max(100.)
                    .step(0.1)
                    .value((time / PERIOD * 100.) as f64)
                    .value_text(format!("{time:.1} s"))
                    .value_color(tokens.primary())
                    .on_change(move |v, _, cx| {
                        let _ = entity.update(cx, |view, cx| {
                            view.batch.pause_at(v as f32 * PERIOD / 100.);
                            cx.notify();
                        });
                    }),
            ),
        );
    let mut panel = div()
        .w_full()
        .max_w(px(1320.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(tabs)
                .child(div().flex_1())
                .child(div().w(px(width.min(660.) * 0.42)).child(controls))
                .child(
                    Button::new("batch-restart")
                        .sm()
                        .flat()
                        .start_content(
                            CompressoIcon::new(Icon::RotateLeft)
                                .size(15.)
                                .color(tokens.foreground()),
                        )
                        .label(t("settings.general.preview.restart"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.batch = Playback {
                                filter: v.batch.filter,
                                ..Playback::default()
                            };
                            cx.notify();
                        })),
                ),
        );
    for row in files.chunks(columns) {
        let mut line = div().flex().gap(px(14.)).w_full();
        for &i in row {
            line = line.child(card(i, encoder_time(time), time, height, tokens));
        }
        for _ in row.len()..columns {
            line = line.child(div().flex_1());
        }
        panel = panel.child(line);
    }
    let demo = panel.child(summary(&files, time, tokens, window, cx));
    div()
        .flex()
        .justify_center()
        .w_full()
        .pt(px(((f32::from(window.viewport_size().height)
            - 2. * height
            - 410.)
            * 0.36)
            .clamp(0., 160.)))
        .child(demo)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::compression_progress::ActivityRipple;
    #[test]
    fn batch_fraction_counts_active_and_waiting_files() {
        let all = [0, 1, 2, 3, 4, 5];
        assert_eq!(overall(&all, 0.), 0.);
        assert!((overall(&all, 2.4) - (2.4 / 6.2 + 1. + 2.4 / 4.4) / 6.).abs() < 0.0001);
        assert_eq!(overall(&[1, 3], 6.), 1.);
        assert!(overall(&all, 11.9) < 1.);
        assert_eq!(overall(&all, 12.), 1.);
    }

    #[test]
    fn activity_moves_while_progress_stalls() {
        let t = INTRO + 7.;
        assert_eq!(encoder_time(t), encoder_time(t + 3.));
        let a = ActivityRipple::new(0., 0.4, 1.);
        let b = ActivityRipple::new(4.2, 0.4, 1.);
        assert!(a.sample(0.75).is_none());
        assert!(b.sample(0.75).is_some());
        assert!(ActivityRipple::new(4.2, 1., 1.).sample(0.75).is_none());
    }
}

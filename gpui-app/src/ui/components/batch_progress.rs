//! Compact batch meter shared by the live grid and seekable gallery.
use super::compression_progress::{ease, ActivityRipple, CompressionProgress};
use crate::core::paths::format_bytes;
use crate::i18n::t;
use crate::ui::tokens::ThemeTokens;
use gpui_kit::prelude::*;
use gpui_kit::{canvas, div, point, px, FontWeight, PathBuilder};

pub(crate) struct BatchProgress {
    pub count: usize,
    pub completed: usize,
    pub input: u64,
    pub output: u64,
    pub progress: f32,
    pub time: f32,
    /// Negative until the visible results have been produced.
    pub elapsed: f32,
    pub paused: bool,
    pub status: Option<String>,
}
impl BatchProgress {
    pub fn render(
        self,
        tokens: &ThemeTokens,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::App,
    ) -> impl IntoElement {
        let Self {
            count,
            completed,
            input,
            output,
            progress,
            time,
            elapsed,
            paused,
            status,
        } = self;
        let shrink = ease((elapsed - 0.36) / 0.58);
        let reveal = ease((elapsed - 0.22) / 0.2);
        let savings = input.saturating_sub(output) as f32 / input.max(1) as f32;
        let filled = progress * (1. - shrink) + (1. - savings) * shrink;
        let primary = tokens.primary();
        let ink = tokens.foreground();
        let muted = ink.opacity(0.21);
        let ripple =
            ActivityRipple::new(time, progress, if paused { 0. } else { ease(time / 0.3) });

        // Unrolled dial. The same strokes show file progress, then the ratio of
        // output to input. The wave collapses into the travelling edge at completion.
        let bar = canvas(
            |_, _, _| {},
            move |bounds, (), w, _| {
                const N: usize = 96;
                let pitch = f32::from(bounds.size.width) / N as f32;
                let edge = filled * N as f32;
                let stroke = || PathBuilder::stroke(px(pitch * 0.68));
                let mut active = stroke();
                let mut remaining = stroke();
                let mut partial = stroke();
                let mut highlights = Vec::with_capacity(24);
                for i in 0..N {
                    let x = i as f32 + 0.5;
                    let u = x / N as f32;
                    let lift = (-((x - edge) / 4.).powi(2)).exp();
                    let half = 6. + 5. * lift * (std::f32::consts::PI * shrink).sin();
                    if x - 0.5 >= edge {
                        if let Some((extension, alpha)) = ripple.sample(u) {
                            let x = bounds.origin.x + px(x * pitch);
                            // Scale the dial's 22-unit idle blade to our 12px tick.
                            let reach = half + extension * (6. / 22.);
                            let mut light = stroke();
                            light.move_to(point(x, bounds.center().y - px(reach)));
                            light.line_to(point(x, bounds.center().y + px(reach)));
                            highlights.push((light, alpha));
                        }
                    }
                    let path = if x + 0.5 <= edge {
                        &mut active
                    } else if x - 0.5 >= edge {
                        &mut remaining
                    } else {
                        &mut partial
                    };
                    let x = bounds.origin.x + px(x * pitch);
                    path.move_to(point(x, bounds.center().y - px(half)));
                    path.line_to(point(x, bounds.center().y + px(half)));
                }
                if let Ok(path) = remaining.build() {
                    w.paint_path(path, muted);
                }
                if let Ok(path) = active.build() {
                    w.paint_path(path, primary);
                }
                if let Ok(path) = partial.build() {
                    w.paint_path(path, primary.opacity(edge.fract()));
                }
                for (light, alpha) in highlights {
                    if let Ok(path) = light.build() {
                        w.paint_path(path, ink.opacity(alpha));
                    }
                }
            },
        )
        .w(px(240.))
        .h(px(26.));

        let bytes = (input as f64 + (output as f64 - input as f64) * shrink as f64).round() as u64;
        let smaller = super::compression_result::savings_label(100. * savings * shrink, output);
        let title = div()
            .relative()
            .w_full()
            .h(px(26.))
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .opacity(ease(time / 0.2) * (1. - reveal))
                    .child(if paused {
                        div().child(t("batch.paused").to_owned()).into_any_element()
                    } else {
                        super::compression_progress::rolling_percentage(
                            "batch-overall",
                            CompressionProgress::percent(progress),
                            18.,
                            ink,
                            window,
                            cx,
                        )
                    }),
            )
            .when(savings > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .justify_center()
                        .opacity(ease((elapsed - 0.36) / 0.18))
                        .text_color(primary)
                        .child(smaller),
                )
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(title)
            .child(div().opacity(ease(time / 0.2)).child(bar))
            .child(
                div()
                    .min_h(px(20.))
                    .relative()
                    .top(px(-26. * (1. - ease(time / 0.25))))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.))
                    .when(completed < count, |row| {
                        let mut summary = format!("{completed} / {count}");
                        if let Some(label) = status {
                            summary.push_str(&format!(" · {label}"));
                        }
                        row.child(summary)
                            .child(div().h(px(13.)).w(px(1.)).bg(tokens.border()))
                    })
                    .child(format_bytes(input))
                    .when(reveal > 0., |row| {
                        row.child(
                            div()
                                .max_w(px(88. * reveal))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .opacity(reveal)
                                .flex()
                                .gap(px(9.))
                                .child(div().text_color(tokens.muted_foreground()).child("→"))
                                .child(div().text_color(primary).child(format_bytes(bytes))),
                        )
                    }),
            )
    }
}

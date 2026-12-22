//! Shared, seekable completion animation. Time zero is the first successful output frame.
use super::compression_progress::{ease, CompressionProgress};
use crate::core::paths::format_bytes;
use crate::i18n::t_fmt;
use crate::ui::tokens::rgba;
use gpui_kit::{
    canvas, div, point, px, AnyElement, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder,
    Styled,
};
use std::f32::consts::{FRAC_PI_2, TAU};

const BLADES: usize = 96;
pub(crate) const SETTLED: f32 = 1.28;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct CompressionResult {
    input: u64,
    output: u64,
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(crate) fn savings_label(percentage: f32, output: u64) -> String {
    t_fmt(
        "queue.status.smaller",
        "{{value}}% smaller",
        &[("value", &savings_value(percentage, output))],
    )
}

pub(crate) fn savings_value(percentage: f32, output: u64) -> String {
    if percentage < 0.05 {
        "<0.1".to_string()
    } else if percentage > 99.5 && output > 0 {
        ">99.5".to_string()
    } else if percentage < 1. {
        format!("{percentage:.1}")
    } else {
        format!("{percentage:.0}")
    }
}

impl CompressionResult {
    pub(crate) fn new(input: u64, output: u64) -> Option<Self> {
        (output < input).then_some(Self { input, output })
    }

    fn savings(self) -> f32 {
        (self.input - self.output) as f32 / self.input as f32
    }

    pub(crate) fn crossfade(time: f32) -> f32 {
        ease((time - 0.2) / 0.12)
    }

    pub(crate) fn render(self, time: f32, side: f32, color: Hsla) -> AnyElement {
        let cross = Self::crossfade(time);
        let mut layer = div().absolute().inset_0().size_full();
        if cross < 1. {
            layer = layer.child(div().absolute().inset_0().opacity(1. - cross).child(
                CompressionProgress::new("output-complete", Some(1.), 0, side, color).at_time(time),
            ));
        }
        if cross > 0. {
            layer = layer.child(div().absolute().inset_0().opacity(cross).child(self.result(
                time,
                side / 260.,
                color,
            )));
        }
        layer.into_any_element()
    }

    // Start at the same positions as the last frame of the shared dial.
    fn segment(i: usize, clock: f32, morph: f32, tip: bool) -> (f32, f32) {
        let u = i as f32 / BLADES as f32;
        let a = u * TAU - FRAC_PI_2;
        let r = 103. + 4. * (5. * a - 2. * clock).sin();
        // Cut at twelve o'clock and straighten the arc around its bottom tangent.
        let theta = std::f32::consts::PI - u * TAU;
        let bend = 1. - morph;
        let arc = theta * bend;
        let radius = mix(71., 37., morph);
        let (base_x, base_y) = if bend > 0.001 {
            (
                radius * arc.sin() / bend,
                -2. * radius * (arc / 2.).sin().powi(2) / bend,
            )
        } else {
            (radius * theta, 0.)
        };
        let offset = if tip { mix(r - 71., 12., morph) } else { 0. };
        let twist = if tip { 0.115 * bend } else { 0. };
        let dx = (71. + offset) * (arc - twist).sin() - 71. * arc.sin();
        let dy = (71. + offset) * (arc - twist).cos() - 71. * arc.cos();
        (
            base_x + dx - 1.2 * morph,
            base_y
                + dy
                + (if bend > 0.001 {
                    radius * (FRAC_PI_2 * bend).sin().powi(2) / bend
                } else {
                    0.
                })
                + 10. * morph,
        )
    }

    fn drawing(
        self,
        clock: f32,
        morph: f32,
        count: f32,
        scale: f32,
        color: Hsla,
    ) -> impl IntoElement + Styled {
        let saved = self.savings();
        canvas(
            |_, _, _| {},
            move |b, (), w, _| {
                let p = |x: f32, y: f32| {
                    point(b.center().x + px(x * scale), b.center().y + px(y * scale))
                };
                let width = mix(3.1, 1.65, morph);
                let mut bright = PathBuilder::stroke(px(width * scale));
                let mut dim = PathBuilder::stroke(px(width * scale));
                let mut edge = PathBuilder::stroke(px(width * scale));
                let boundary = BLADES as f32 * (1. - saved * count);
                for i in 0..BLADES {
                    let (x, y) = Self::segment(i, clock, morph, false);
                    let (tx, ty) = Self::segment(i, clock, morph, true);
                    let index = (BLADES - 1 - i) as f32;
                    let fraction = (boundary - index).clamp(0., 1.);
                    // A small wave travels with the shrinking edge, easing to
                    // rest as the measured size and percentage settle together.
                    let lift = 5.
                        * (count * std::f32::consts::PI).sin()
                        * (-((index + 0.5 - boundary) / 4.).powi(2)).exp();
                    let path = if fraction == 1. {
                        &mut bright
                    } else if fraction == 0. {
                        &mut dim
                    } else {
                        &mut edge
                    };
                    path.move_to(p(x, y - lift));
                    path.line_to(p(tx, ty + lift));
                }
                if let Ok(path) = dim.build() {
                    w.paint_path(path, rgba(255, 255, 255, 0.28));
                }
                if let Ok(path) = edge.build() {
                    w.paint_path(path, color.opacity(boundary.fract()));
                }
                if let Ok(path) = bright.build() {
                    w.paint_path(path, color);
                }
            },
        )
    }

    pub(crate) fn result(self, clock: f32, scale: f32, color: Hsla) -> AnyElement {
        let elapsed = clock - 0.32;
        let morph = ease(elapsed / 0.49);
        let saved = self.savings();
        let count = ease((elapsed - 0.38) / 0.58);
        let reveal = ease((elapsed - 0.33) / 0.22);
        let output = if count >= 1. {
            self.output
        } else {
            (self.input as f64 + (self.output as f64 - self.input as f64) * count as f64).round()
                as u64
        };
        let white = rgba(255, 255, 255, 1.);
        let row = |offset: f32, font: f32| {
            div()
                .absolute()
                .top(px((130. + offset - font * 0.7 + 5. * (1. - reveal)) * scale))
                .w_full()
                .flex()
                .justify_center()
                .items_center()
                .text_size(px(font * scale))
                .line_height(px(font * 1.4 * scale))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(white)
                .opacity(reveal)
        };
        let mut labels = div().relative().w(px(260. * scale)).h(px(260. * scale));

        let percentage = 100. * saved * count;
        let smaller = savings_label(percentage, self.output);
        labels = labels.child(
            row(
                -27.,
                (385. / smaller.chars().count() as f32).clamp(12., 26.),
            )
            .text_color(color)
            .opacity(ease((elapsed - 0.4) / 0.16))
            .child(smaller),
        );
        let chars = format_bytes(self.input).len() + format_bytes(self.output).len();
        let sizes = row(49., 14_f32.min(325. / chars as f32))
            .gap(px(10. * scale))
            .child(format_bytes(self.input))
            .child(div().opacity(0.65).child("→"))
            .child(div().text_color(color).child(format_bytes(output)));
        let labels = labels.child(sizes);
        let result = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                self.drawing(clock, morph, count, scale, color)
                    .absolute()
                    .inset_0(),
            )
            .child(labels);
        result.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reductions_create_an_overlay() {
        let result = |input, output| CompressionResult::new(input, output).map(|v| v.savings());
        assert!((result(300, 84).unwrap() - 0.72).abs() < 0.00001);
        assert_eq!(result(300, 300), None);
        assert_eq!(result(300, 301), None);
        assert_eq!(result(0, 0), None);
    }

    #[test]
    fn unfolded_vanes_end_in_a_level_strip() {
        for i in 0..BLADES {
            let (x, y) = CompressionResult::segment(i, 2., 1., false);
            let (tx, ty) = CompressionResult::segment(i, 2., 1., true);
            assert!((x - tx).abs() < 0.001 && (y - 10.).abs() < 0.001 && (ty - 22.).abs() < 0.001);
        }
    }
}

//! Count window paints without driving a render loop of our own.
use super::tokens::{rgb, rgba};
use gpui_kit::{canvas, fill, px, App, IntoElement, Styled, TextAlign, Window};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

struct Counter {
    start: Instant,
    last: Instant,
    intervals: u32,
    rate: Option<u32>,
}

impl Counter {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            last: now,
            intervals: 0,
            rate: None,
        }
    }

    fn paint(&mut self, now: Instant) -> Option<u32> {
        // Ignore idle gaps between bursts of activity.
        if now.duration_since(self.last) >= Duration::from_secs(1) {
            *self = Self::new(now);
        }
        if now > self.last {
            self.intervals += 1;
            self.last = now;
        }
        let elapsed = now.duration_since(self.start);
        if elapsed >= Duration::from_millis(500) {
            self.rate = Some((self.intervals as f64 / elapsed.as_secs_f64()).round() as u32);
            self.start = now;
            self.intervals = 0;
        }
        self.rate
    }
}

pub fn overlay(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let counter = window.use_keyed_state("dev-fps", cx, |_, _| RefCell::new(None::<Counter>));
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let now = Instant::now();
            let rate = counter
                .read(cx)
                .borrow_mut()
                .get_or_insert_with(|| Counter::new(now))
                .paint(now);
            let label = rate.map_or_else(|| "— FPS".to_owned(), |fps| format!("{fps} FPS"));
            let mut run = window.text_style().to_run(label.len());
            run.color = rgb(255, 255, 255);
            let line = window
                .text_system()
                .shape_line(label.into(), px(11.), &[run], None);
            window.paint_quad(fill(bounds, rgba(12, 12, 16, 0.78)).corner_radii(px(6.)));
            let _ = line.paint(
                bounds.origin,
                bounds.size.height,
                TextAlign::Center,
                Some(bounds.size.width),
                window,
                cx,
            );
        },
    )
    .absolute()
    .bottom(px(8.))
    .left(px(8.))
    .w(px(66.))
    .h(px(21.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_paint_intervals_and_resets_after_idle() {
        let start = Instant::now();
        let mut counter = Counter::new(start);
        for hz in [60, 120, 144] {
            let base = start + Duration::from_secs(hz);
            assert_eq!(counter.paint(base), None);
            for i in 1..=hz / 2 {
                counter.paint(base + Duration::from_secs_f64(i as f64 / hz as f64));
            }
            assert_eq!(counter.rate, Some(hz as u32));
        }
    }
}

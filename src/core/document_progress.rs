//! Estimates work from the inputs, never from elapsed time.
use std::cell::Cell;

// Byte counts alone undervalue image decoding, resampling and re-encoding
// relative to copying XML and other streams. Include a small per-item cost.
pub(super) fn weight(bytes: u64, image: bool, pixels: Option<u64>) -> f64 {
    let image_cost = if image {
        // Two similarly sized bitmaps can have very different JPEG sizes.
        // Fall back to bytes if the dimensions aren't readily available.
        pixels.map_or(3. * bytes as f64, |n| 2. * n as f64)
    } else {
        0.
    };
    256. + bytes as f64 + image_cost
}

pub(super) struct Work<'a> {
    total: f64,
    completed: f64,
    start: f32,
    end: f32,
    last: Cell<f32>,
    report: &'a dyn Fn(f32),
}

impl<'a> Work<'a> {
    pub fn new(total: f64, start: f32, end: f32, report: &'a dyn Fn(f32)) -> Self {
        Self {
            total: total.max(1.),
            completed: 0.,
            start,
            end,
            last: Cell::new(start),
            report,
        }
    }

    // Reserve this item's interval. Callers report fractions after actual
    // processing stages and 1.0 once the item has been handled.
    pub fn item(&mut self, weight: f64) -> impl Fn(f32) + use<'a, '_> {
        let before = self.completed;
        self.completed += weight;
        move |fraction| {
            let share = (before + weight * fraction as f64) / self.total;
            let pct = self.start + (self.end - self.start) * share as f32;
            // Avoid flooding the event bus for archives with thousands of tiny parts.
            if pct - self.last.get() >= 0.05 || pct == self.end {
                self.last.set(pct);
                (self.report)(pct);
            }
        }
    }
}

// Each DPI probe and binary-search iteration gets a fresh interval. Once
// a DPI fits, unused lower tiers are redistributed over the quality search.
#[derive(Default)]
pub(super) struct SearchProgress(f32);

impl SearchProgress {
    pub fn probe<'a>(&mut self, remaining: usize, report: &'a dyn Fn(f32)) -> impl Fn(f32) + 'a {
        let start = self.0;
        let width = (98. - start) / remaining as f32;
        self.0 += width;
        move |pct| report(start + width * (pct / 100.))
    }
}

pub(super) fn quality_steps(low: u8, high: u8) -> usize {
    (u32::from(high - low) + 1).ilog2() as usize + 1
}

#[cfg(test)]
pub(super) fn check_output(path: &std::path::Path) -> impl Fn(f32) + '_ {
    let last = Cell::new(0.);
    move |pct| {
        let previous = last.replace(pct);
        assert!(
            pct >= previous && pct <= 100.,
            "progress went from {previous} to {pct}"
        );
        if pct == 100. {
            assert!(path.is_file());
            assert!(previous < 100.);
        }
    }
}

//! Timing from src/ui/DropZoneIsland. Keep the same spring velocity when the
//! user reverses direction or the queue changes size during a transition.
use super::PANEL_WIDTH;
use gpui_kit::{SpringConfig, SpringState};
use std::time::Instant;

const SPRING: SpringConfig = SpringConfig::new(380.0, 32.0, 1.0);

#[derive(Default)]
pub(super) struct IslandMotion {
    last_frame: Option<Instant>,
    width: SpringState,
    height: SpringState,
    radius: SpringState,
    presence: SpringState,
    expanded: bool,
    fade_start: Option<Instant>,
    from: [f32; 2],
    opacity: [f32; 2],
}

pub(super) struct Frame {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub top: f32,
    pub opacity: f32,
    pub pill: f32,
    pub panel: f32,
    pub animating: bool,
}

fn fade(from: f32, to: f32, elapsed_ms: f32, duration_ms: f32) -> f32 {
    let t = (elapsed_ms / duration_ms).clamp(0.0, 1.0);
    from + (to - from) * t * t * (3.0 - 2.0 * t)
}

impl IslandMotion {
    pub fn frame(
        &mut self,
        now: Instant,
        expanded: bool,
        visible: bool,
        pill_width: f32,
        panel_height: f32,
        reduce_motion: bool,
    ) -> Frame {
        let dt = self
            .last_frame
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
        let (w, h, r) = if expanded {
            (PANEL_WIDTH, panel_height, 24.0)
        } else {
            (pill_width, 32.0, 16.0)
        };
        if self.width.position == 0.0 {
            self.width.position = w;
            self.height.position = h;
            self.radius.position = r;
            self.opacity = [1.0, 0.0];
        }
        if expanded != self.expanded {
            self.from = self.opacity;
            self.fade_start = Some(now);
            self.expanded = expanded;
        }

        let mut animating = false;
        if let Some(start) = self.fade_start {
            let ms = now.duration_since(start).as_secs_f32() * 1000.0;
            let ms = if reduce_motion { 320.0 } else { ms };
            self.opacity = if expanded {
                [
                    fade(self.from[0], 0.0, ms, 80.0),
                    fade(self.from[1], 1.0, ms, 200.0),
                ]
            } else {
                [
                    fade(self.from[0], 1.0, ms - 140.0, 180.0),
                    fade(self.from[1], 0.0, ms, 100.0),
                ]
            };
            if ms >= if expanded { 200.0 } else { 320.0 } {
                self.fade_start = None;
                self.opacity = if expanded { [0.0, 1.0] } else { [1.0, 0.0] };
            } else {
                animating = true;
            }
        }

        let mut advance = |state: &mut SpringState, target, epsilon, stop_on_crossing: bool| {
            let before = state.position - target;
            *state = SPRING.step(*state, target, dt);
            // Stop the shell at either endpoint so it never rebounds around visible content.
            let crossed = stop_on_crossing && before * (state.position - target) <= 0.0;
            if reduce_motion || crossed || SPRING.is_settled(*state, target, epsilon) {
                *state = SpringState {
                    position: target,
                    velocity: 0.0,
                };
            } else {
                animating = true;
            }
            state.position
        };
        let presence = advance(
            &mut self.presence,
            if visible { 1.0 } else { 0.0 },
            0.001,
            false,
        );
        let scale = 0.6 + 0.4 * presence;
        let width = advance(&mut self.width, w, 0.1, true) * scale;
        let height = advance(&mut self.height, h, 0.1, true) * scale;
        let radius = advance(&mut self.radius, r, 0.05, true) * scale;
        self.last_frame = animating.then_some(now);
        Frame {
            width,
            height,
            radius,
            top: 7.0 - 8.0 * (1.0 - presence),
            opacity: presence.clamp(0.0, 1.0),
            pill: self.opacity[0],
            panel: self.opacity[1],
            animating,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reversing_preserves_the_current_shape_and_content() {
        let mut motion = IslandMotion::default();
        let start = Instant::now();
        let mut at = |ms, expanded| {
            motion.frame(
                start + Duration::from_millis(ms),
                expanded,
                true,
                160.0,
                288.0,
                false,
            )
        };
        assert_eq!(at(0, false).opacity, 0.0);
        assert!(!at(1000, false).animating);
        at(1100, true);
        let opening = at(1200, true);
        assert!((160.0..376.0).contains(&opening.width));
        assert_eq!(opening.pill, 0.0);
        assert!((opening.panel - 0.5).abs() < 0.001);
        let reversal = at(1200, false);
        assert_eq!(opening.width, reversal.width);
        assert_eq!(opening.panel, reversal.panel);
        assert_eq!(at(1330, false).pill, 0.0);
        let pill = at(2200, false);
        assert_eq!((pill.width, pill.height, pill.pill), (160.0, 32.0, 1.0));
        assert!(!pill.animating);
    }

    #[test]
    fn expansion_reaches_panel_size_without_rebounding() {
        for height in [168.0, 288.0, 408.0] {
            for hz in [30, 60, 120, 144] {
                let mut motion = IslandMotion::default();
                let start = Instant::now();
                let mut prev = motion.frame(start, false, true, 202.0, height, true);
                for tick in 0..=hz {
                    let now = start + Duration::from_secs_f64(tick as f64 / hz as f64);
                    let next = motion.frame(now, true, true, 202.0, height, false);
                    assert_eq!(next.top, 7.0);
                    assert!((prev.width..=PANEL_WIDTH).contains(&next.width));
                    assert!((prev.height..=height).contains(&next.height));
                    assert!((prev.radius..=24.0).contains(&next.radius));
                    prev = next;
                }
                assert_eq!(
                    (prev.width, prev.height, prev.radius),
                    (PANEL_WIDTH, height, 24.0)
                );
                assert!(!prev.animating);
            }
        }
    }

    #[test]
    fn collapse_reaches_pill_size_without_rebounding() {
        for height in [168.0, 288.0, 408.0] {
            for hz in [30, 60, 120, 144] {
                let mut motion = IslandMotion::default();
                let start = Instant::now();
                let mut prev = motion.frame(start, true, true, 202.0, height, true);
                for tick in 0..=hz {
                    let now = start + Duration::from_secs_f64(tick as f64 / hz as f64);
                    let next = motion.frame(now, false, true, 202.0, height, false);
                    assert_eq!(next.top, 7.0);
                    assert!((202.0..=prev.width).contains(&next.width));
                    assert!((32.0..=prev.height).contains(&next.height));
                    assert!((16.0..=prev.radius).contains(&next.radius));
                    prev = next;
                }
                assert_eq!((prev.width, prev.height, prev.radius), (202.0, 32.0, 16.0));
                assert!(!prev.animating);
            }
        }
    }

    #[test]
    fn reduced_motion_skips_all_transitions() {
        let mut motion = IslandMotion::default();
        let now = Instant::now();
        let panel = motion.frame(now, true, true, 160.0, 408.0, true);
        assert_eq!(
            (panel.width, panel.height, panel.panel),
            (376.0, 408.0, 1.0)
        );
        let exit = motion.frame(now, true, false, 160.0, 408.0, true);
        assert_eq!(exit.opacity, 0.0);
        assert!(!exit.animating);
    }
}

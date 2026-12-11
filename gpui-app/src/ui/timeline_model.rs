//! Pure state model, time-to-pixel math, magnetic snapping, multi-segment trim logic,
//! dynamic overlay/watermark tracks, and undo/redo history for `VideoTimeline`.
//!
//! Zero GPUI dependency in this module so every invariant is 100% unit-testable.

use std::collections::VecDeque;

const MAX_UNDO_DEPTH: usize = 64;
const MIN_SEGMENT_DURATION: f64 = 0.1;

/// A kept segment in the Video Trim track (seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct TrimSegment {
    pub id: String,
    pub start: f64,
    pub end: f64,
}

impl TrimSegment {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// A timed overlay range (e.g. Dynamic Watermark visibility window, seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayRange {
    pub id: String,
    pub label: String,
    pub start: f64,
    pub end: f64,
    /// RGB accent tint for this overlay range (defaults to secondary/violet if `None`).
    pub color_rgb: Option<(u8, u8, u8)>,
}

impl OverlayRange {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// What the user is currently dragging on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum TimelineDrag {
    None,
    Playhead,
    TrimStart { id: String },
    TrimEnd { id: String },
    TrimBody { id: String, grab_offset_s: f64, span_s: f64 },
    OverlayStart { id: String },
    OverlayEnd { id: String },
    OverlayBody { id: String, grab_offset_s: f64, span_s: f64 },
}

/// Currently selected item on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineSelection {
    None,
    Trim(String),
    Overlay(String),
}

#[derive(Debug, Clone, PartialEq)]
struct UndoSnapshot {
    trim_segments: Vec<TrimSegment>,
    overlays: Vec<OverlayRange>,
}

/// Complete interactive state for `VideoTimeline`.
#[derive(Debug, Clone)]
pub struct TimelineModel {
    pub duration: f64,
    pub current_time: f64,
    pub is_playing: bool,
    pub playback_rate: f64,
    /// Horizontal zoom factor (`1.0` = fit entire duration in viewport; up to `20.0`).
    pub zoom: f64,
    /// Leftmost visible time in seconds (`0.0..=(duration - visible_duration)`).
    pub scroll_start: f64,
    pub trim_segments: Vec<TrimSegment>,
    pub overlays: Vec<OverlayRange>,
    /// Optional clip-split markers in seconds (from `VideoClipsConfig`).
    pub clip_markers: Vec<f64>,
    /// Normalized waveform peak amplitudes in `0.0..=1.0` across `0.0..duration`.
    pub waveform_peaks: Vec<f32>,
    pub selection: TimelineSelection,
    pub drag: TimelineDrag,
    /// When snapping fires during a drag, stores the snapped time (seconds) for the guide line.
    pub active_snap_time: Option<f64>,
    pub show_trim_track: bool,
    pub show_overlay_track: bool,
    pub show_toolbar: bool,
    /// Whether the loaded media has an audio track (timeline mute button
    /// is disabled otherwise). Set by the app when a media file loads.
    pub has_audio: bool,
    /// Preview mute state; mirrored to the player engine on toggle.
    pub is_muted: bool,
    next_id: u64,
    undo_stack: VecDeque<UndoSnapshot>,
    redo_stack: VecDeque<UndoSnapshot>,
}

impl TimelineModel {
    pub fn new(duration: f64) -> Self {
        let duration = duration.max(0.1);
        let initial_seg = TrimSegment {
            id: "trim-1".to_string(),
            start: 0.0,
            end: duration,
        };
        Self {
            duration,
            current_time: 0.0,
            is_playing: false,
            playback_rate: 1.0,
            zoom: 1.0,
            scroll_start: 0.0,
            trim_segments: vec![initial_seg],
            overlays: Vec::new(),
            clip_markers: Vec::new(),
            waveform_peaks: Vec::new(),
            selection: TimelineSelection::None,
            drag: TimelineDrag::None,
            active_snap_time: None,
            show_trim_track: false,
            show_overlay_track: false,
            show_toolbar: true,
            has_audio: false,
            is_muted: false,
            next_id: 2,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
        }
    }

    pub fn gen_id(&mut self, prefix: &str) -> String {
        let id = self.next_id;
        self.next_id += 1;
        format!("{prefix}-{id}")
    }

    /// Total kept duration across all trim segments.
    pub fn kept_duration(&self) -> f64 {
        if self.trim_segments.is_empty() {
            self.duration
        } else {
            self.trim_segments.iter().map(TrimSegment::duration).sum()
        }
    }

    /// Whether the video has been trimmed (differs from full `[0, duration]`).
    pub fn is_trimmed(&self) -> bool {
        if self.trim_segments.len() != 1 {
            return true;
        }
        let s = &self.trim_segments[0];
        s.start > 0.01 || (self.duration - s.end).abs() > 0.01
    }

    /// Duration currently visible across the track viewport.
    pub fn visible_duration(&self) -> f64 {
        (self.duration / self.zoom.clamp(1.0, 20.0)).max(0.1)
    }

    pub fn clamp_scroll(&mut self) {
        let max_start = (self.duration - self.visible_duration()).max(0.0);
        self.scroll_start = self.scroll_start.clamp(0.0, max_start);
    }

    /// Zoom around an anchor ratio (`0.0` = left edge, `0.5` = center, `1.0` = right edge).
    pub fn set_zoom_anchored(&mut self, next_zoom: f64, anchor_ratio: f64) {
        let anchor_ratio = anchor_ratio.clamp(0.0, 1.0);
        let anchor_time = self.scroll_start + self.visible_duration() * anchor_ratio;
        self.zoom = next_zoom.clamp(1.0, 20.0);
        self.scroll_start = anchor_time - self.visible_duration() * anchor_ratio;
        self.clamp_scroll();
    }

    pub fn fit_to_view(&mut self) {
        self.zoom = 1.0;
        self.scroll_start = 0.0;
    }

    pub fn pan_by_seconds(&mut self, delta_s: f64) {
        self.scroll_start += delta_s;
        self.clamp_scroll();
    }

    pub fn time_to_x(&self, time: f64, track_width: f32) -> f32 {
        if track_width <= 0.0 {
            return 0.0;
        }
        let vis = self.visible_duration();
        (((time - self.scroll_start) / vis) * f64::from(track_width)) as f32
    }

    pub fn x_to_time(&self, x: f32, track_width: f32) -> f64 {
        if track_width <= 0.0 {
            return self.scroll_start;
        }
        let ratio = f64::from(x) / f64::from(track_width);
        (self.scroll_start + ratio * self.visible_duration()).clamp(0.0, self.duration)
    }

    /// Ensure the playhead stays in view while playing or stepping.
    pub fn ensure_playhead_visible(&mut self) {
        let vis = self.visible_duration();
        if self.current_time < self.scroll_start {
            self.scroll_start = self.current_time;
        } else if self.current_time > self.scroll_start + vis {
            self.scroll_start = self.current_time - vis * 0.85;
        }
        self.clamp_scroll();
    }

    pub fn seek(&mut self, time: f64) {
        self.current_time = time.clamp(0.0, self.duration);
        self.ensure_playhead_visible();
    }

    /// Advances playback by `dt_s`, skipping trimmed-out gaps when `skip_trimmed` is true.
    /// Returns `true` if playback reached the end and paused.
    pub fn tick(&mut self, dt_s: f64, skip_trimmed: bool) -> bool {
        if !self.is_playing || dt_s <= 0.0 {
            return false;
        }
        let next = self.current_time + dt_s * self.playback_rate;
        if skip_trimmed && !self.trim_segments.is_empty() {
            if let Some(target) = self.next_kept_time(next) {
                self.current_time = target;
                self.ensure_playhead_visible();
                return false;
            }
            // Reached end of last kept segment
            if let Some(last) = self.trim_segments.last() {
                self.current_time = last.end;
            }
            self.is_playing = false;
            return true;
        }
        if next >= self.duration {
            self.current_time = self.duration;
            self.is_playing = false;
            return true;
        }
        self.current_time = next;
        self.ensure_playhead_visible();
        false
    }

    fn next_kept_time(&self, t: f64) -> Option<f64> {
        for seg in &self.trim_segments {
            if t <= seg.end {
                return Some(t.max(seg.start));
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Undo / Redo
    // -----------------------------------------------------------------------

    pub fn push_undo(&mut self) {
        let snap = UndoSnapshot {
            trim_segments: self.trim_segments.clone(),
            overlays: self.overlays.clone(),
        };
        if self.undo_stack.back() == Some(&snap) {
            return;
        }
        self.undo_stack.push_back(snap);
        while self.undo_stack.len() > MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop_back() else {
            return false;
        };
        self.redo_stack.push_back(UndoSnapshot {
            trim_segments: self.trim_segments.clone(),
            overlays: self.overlays.clone(),
        });
        self.trim_segments = prev.trim_segments;
        self.overlays = prev.overlays;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop_back() else {
            return false;
        };
        self.undo_stack.push_back(UndoSnapshot {
            trim_segments: self.trim_segments.clone(),
            overlays: self.overlays.clone(),
        });
        self.trim_segments = next.trim_segments;
        self.overlays = next.overlays;
        true
    }

    // -----------------------------------------------------------------------
    // Magnetic Snapping
    // -----------------------------------------------------------------------

    /// Snaps `candidate` to nearby playhead, segment edges, overlay edges, or clip markers
    /// within `threshold_px` screen pixels. Returns `(snapped_time, did_snap)`.
    pub fn snap_time(
        &self,
        candidate: f64,
        track_width: f32,
        threshold_px: f32,
        exclude_id: Option<&str>,
    ) -> (f64, bool) {
        if track_width <= 0.0 || threshold_px <= 0.0 {
            return (candidate, false);
        }
        let threshold_s = (f64::from(threshold_px) / f64::from(track_width)) * self.visible_duration();
        let mut best_t = candidate;
        let mut best_dist = threshold_s;
        let mut snapped = false;

        let mut check = |t: f64| {
            let d = (t - candidate).abs();
            if d < best_dist {
                best_dist = d;
                best_t = t;
                snapped = true;
            }
        };

        check(0.0);
        check(self.duration);
        check(self.current_time);
        for seg in &self.trim_segments {
            if exclude_id == Some(seg.id.as_str()) {
                continue;
            }
            check(seg.start);
            check(seg.end);
        }
        for ov in &self.overlays {
            if exclude_id == Some(ov.id.as_str()) {
                continue;
            }
            check(ov.start);
            check(ov.end);
        }
        for &m in &self.clip_markers {
            check(m);
        }

        (best_t, snapped)
    }

    // -----------------------------------------------------------------------
    // Trim Operations (non-overlapping invariants)
    // -----------------------------------------------------------------------

    /// Bounds `[min_start, max_end]` for trim segment `id` based on left/right neighbors.
    pub fn trim_bounds(&self, id: &str) -> (f64, f64) {
        let Some(idx) = self.trim_segments.iter().position(|s| s.id == id) else {
            return (0.0, self.duration);
        };
        let min_start = if idx > 0 {
            self.trim_segments[idx - 1].end
        } else {
            0.0
        };
        let max_end = if idx + 1 < self.trim_segments.len() {
            self.trim_segments[idx + 1].start
        } else {
            self.duration
        };
        (min_start, max_end)
    }

    pub fn set_trim_start(&mut self, id: &str, new_start: f64) {
        let (min_start, _) = self.trim_bounds(id);
        if let Some(seg) = self.trim_segments.iter_mut().find(|s| s.id == id) {
            let max_start = (seg.end - MIN_SEGMENT_DURATION).max(min_start);
            seg.start = new_start.clamp(min_start, max_start);
        }
    }

    pub fn set_trim_end(&mut self, id: &str, new_end: f64) {
        let (_, max_end) = self.trim_bounds(id);
        if let Some(seg) = self.trim_segments.iter_mut().find(|s| s.id == id) {
            let min_end = (seg.start + MIN_SEGMENT_DURATION).min(max_end);
            seg.end = new_end.clamp(min_end, max_end);
        }
    }

    pub fn move_trim_body(&mut self, id: &str, new_start: f64, span: f64) {
        let (min_start, max_end) = self.trim_bounds(id);
        let max_start = (max_end - span).max(min_start);
        let start = new_start.clamp(min_start, max_start);
        if let Some(seg) = self.trim_segments.iter_mut().find(|s| s.id == id) {
            seg.start = start;
            seg.end = (start + span).min(max_end);
        }
    }

    /// Splits whichever trim segment contains `split_time` into two adjacent segments.
    pub fn split_trim_at(&mut self, split_time: f64) -> bool {
        let Some(idx) = self.trim_segments.iter().position(|s| {
            split_time > s.start + MIN_SEGMENT_DURATION && split_time < s.end - MIN_SEGMENT_DURATION
        }) else {
            return false;
        };
        self.push_undo();
        let right_end = self.trim_segments[idx].end;
        self.trim_segments[idx].end = split_time;
        let new_id = self.gen_id("trim");
        self.trim_segments.insert(
            idx + 1,
            TrimSegment {
                id: new_id.clone(),
                start: split_time,
                end: right_end,
            },
        );
        self.selection = TimelineSelection::Trim(new_id);
        true
    }

    /// Sets the start of the active/containing trim segment to `current_time` (`I` key).
    pub fn set_in_point_at_playhead(&mut self) -> bool {
        let t = self.current_time;
        let target_id = match &self.selection {
            TimelineSelection::Trim(id) => Some(id.clone()),
            _ => self
                .trim_segments
                .iter()
                .find(|s| t >= s.start && t <= s.end)
                .or_else(|| self.trim_segments.first())
                .map(|s| s.id.clone()),
        };
        let Some(id) = target_id else {
            return false;
        };
        self.push_undo();
        self.set_trim_start(&id, t);
        true
    }

    /// Sets the end of the active/containing trim segment to `current_time` (`O` key).
    pub fn set_out_point_at_playhead(&mut self) -> bool {
        let t = self.current_time;
        let target_id = match &self.selection {
            TimelineSelection::Trim(id) => Some(id.clone()),
            _ => self
                .trim_segments
                .iter()
                .find(|s| t >= s.start && t <= s.end)
                .or_else(|| self.trim_segments.last())
                .map(|s| s.id.clone()),
        };
        let Some(id) = target_id else {
            return false;
        };
        self.push_undo();
        self.set_trim_end(&id, t);
        true
    }

    /// Deletes the currently selected trim segment (always keeps at least 1 segment) or overlay.
    pub fn delete_selected(&mut self) -> bool {
        match self.selection.clone() {
            TimelineSelection::Trim(id) => {
                if self.trim_segments.len() <= 1 {
                    return false;
                }
                self.push_undo();
                self.trim_segments.retain(|s| s.id != id);
                self.selection = TimelineSelection::None;
                true
            }
            TimelineSelection::Overlay(id) => {
                let before = self.overlays.len();
                if before == 0 {
                    return false;
                }
                self.push_undo();
                self.overlays.retain(|o| o.id != id);
                self.selection = TimelineSelection::None;
                self.overlays.len() != before
            }
            TimelineSelection::None => false,
        }
    }

    pub fn reset_trim(&mut self) {
        self.push_undo();
        let id = self.gen_id("trim");
        self.trim_segments = vec![TrimSegment {
            id,
            start: 0.0,
            end: self.duration,
        }];
        self.selection = TimelineSelection::None;
    }

    // -----------------------------------------------------------------------
    // Dynamic Overlay / Watermark Operations
    // -----------------------------------------------------------------------

    pub fn add_overlay(&mut self, label: impl Into<String>, start: f64, end: f64) -> String {
        self.push_undo();
        let id = self.gen_id("ov");
        let s = start.clamp(0.0, (self.duration - MIN_SEGMENT_DURATION).max(0.0));
        let e = end.clamp((s + MIN_SEGMENT_DURATION).min(self.duration), self.duration);
        self.overlays.push(OverlayRange {
            id: id.clone(),
            label: label.into(),
            start: s,
            end: e,
            color_rgb: None,
        });
        self.show_overlay_track = true;
        self.selection = TimelineSelection::Overlay(id.clone());
        id
    }

    pub fn set_overlay_start(&mut self, id: &str, new_start: f64) {
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            let max_start = (ov.end - MIN_SEGMENT_DURATION).max(0.0);
            ov.start = new_start.clamp(0.0, max_start);
        }
    }

    pub fn set_overlay_end(&mut self, id: &str, new_end: f64) {
        let dur = self.duration;
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            let min_end = (ov.start + MIN_SEGMENT_DURATION).min(dur);
            ov.end = new_end.clamp(min_end, dur);
        }
    }

    pub fn move_overlay_body(&mut self, id: &str, new_start: f64, span: f64) {
        let dur = self.duration;
        let max_start = (dur - span).max(0.0);
        let start = new_start.clamp(0.0, max_start);
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            ov.start = start;
            ov.end = (start + span).min(dur);
        }
    }

    /// Adaptive major tick interval (seconds) so ruler labels never collide at any zoom level.
    pub fn ruler_step_seconds(&self, track_width: f32) -> f64 {
        let vis = self.visible_duration();
        let target_ticks = (f64::from(track_width) / 76.0).max(2.0);
        let raw_step = vis / target_ticks;
        const NICE_STEPS: [f64; 14] = [
            0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0,
        ];
        NICE_STEPS
            .iter()
            .copied()
            .find(|&s| s >= raw_step)
            .unwrap_or(3600.0)
    }
}

/// Decodes CompressO's binary `COWF` waveform cache buffer (`core::waveform::get_audio_waveform`)
/// into normalized `0.0..=1.0` peak amplitudes for `VideoTimeline`.
pub fn decode_waveform_peaks(bytes: &[u8]) -> Vec<f32> {
    if bytes.len() < 16 || &bytes[0..4] != b"COWF" {
        return Vec::new();
    }
    let payload = &bytes[16..];
    let mut peaks = Vec::with_capacity(payload.len() / 4);
    for chunk in payload.chunks_exact(4) {
        let peak = u16::from_le_bytes([chunk[0], chunk[1]]);
        peaks.push((peak as f32 / 65535.0).clamp(0.0, 1.0));
    }
    peaks
}

/// Formats seconds as `MM:SS` or `MM:SS.d` (or `H:MM:SS` for >= 1 hour).
pub fn format_timecode(seconds: f64, with_tenths: bool) -> String {
    let s = seconds.max(0.0);
    let total_secs = s.floor() as u64;
    let hrs = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    let tenths = ((s - s.floor()) * 10.0).floor() as u64;
    if hrs > 0 {
        if with_tenths {
            format!("{hrs}:{mins:02}:{secs:02}.{tenths}")
        } else {
            format!("{hrs}:{mins:02}:{secs:02}")
        }
    } else if with_tenths {
        format!("{mins:02}:{secs:02}.{tenths}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_move_delete_and_undo_preserve_non_overlapping_invariants() {
        let mut m = TimelineModel::new(30.0);
        assert!(!m.is_trimmed());
        assert!((m.kept_duration() - 30.0).abs() < 1e-6);

        assert!(m.split_trim_at(10.0));
        assert_eq!(m.trim_segments.len(), 2);
        assert_eq!(m.trim_segments[0].end, 10.0);
        assert_eq!(m.trim_segments[1].start, 10.0);

        // Shrink first segment so there's a gap [8..10], then try dragging second past 8.0
        let first_id = m.trim_segments[0].id.clone();
        let second_id = m.trim_segments[1].id.clone();
        m.set_trim_end(&first_id, 8.0);
        m.set_trim_start(&second_id, 5.0);
        assert_eq!(m.trim_segments[1].start, 8.0);

        // Delete second segment, then undo restores both
        m.selection = TimelineSelection::Trim(second_id);
        assert!(m.delete_selected());
        assert_eq!(m.trim_segments.len(), 1);
        assert!(m.undo());
        assert_eq!(m.trim_segments.len(), 2);
        assert!(m.redo());
        assert_eq!(m.trim_segments.len(), 1);
    }

    #[test]
    fn zoom_anchored_preserves_cursor_time_and_snaps_accurately() {
        let mut m = TimelineModel::new(60.0);
        m.set_zoom_anchored(4.0, 0.5);
        assert!((m.visible_duration() - 15.0).abs() < 1e-6);
        let center_time = m.scroll_start + m.visible_duration() * 0.5;
        assert!((center_time - 30.0).abs() < 1e-6);

        m.seek(32.0);
        let (snapped_t, snapped) = m.snap_time(32.1, 600.0, 8.0, None);
        assert!(snapped);
        assert!((snapped_t - 32.0).abs() < 1e-6);
    }

    #[test]
    fn tick_skips_trimmed_out_gaps() {
        let mut m = TimelineModel::new(20.0);
        m.split_trim_at(10.0);
        let first_id = m.trim_segments[0].id.clone();
        let second_id = m.trim_segments[1].id.clone();
        m.set_trim_end(&first_id, 5.0);
        m.set_trim_start(&second_id, 12.0);
        m.is_playing = true;
        m.current_time = 4.9;
        let ended = m.tick(0.2, true);
        assert!(!ended);
        assert!((m.current_time - 12.0).abs() < 1e-6);
    }
}

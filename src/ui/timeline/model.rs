//! Pure state model, time-to-pixel math, magnetic snapping, multi-segment trim logic,
//! dynamic overlay/watermark tracks, and undo/redo history for `VideoTimeline`.
//!
//! Zero GPUI dependency in this module so every invariant is 100% unit-testable.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

const MAX_UNDO_DEPTH: usize = 64;
const MIN_SEGMENT_DURATION: f64 = 0.1;
/// Horizontal padding at both track ends (px) so position 0 and the
/// end are inset from the edges — easier to scrub to the extremes,
/// and the 0/end ruler labels have room inside the track.
pub const TRACK_PAD_PX: f32 = 12.0;
/// Fixed timeline scale: pixels per second (Tauri VideoPlayer
/// `scales.scaleWidth = 80`). The track is NOT fit-to-width: long
/// media extends past the viewport and pages/scrolls instead.
pub const PX_PER_SEC: f64 = 80.0;
/// Retained for API compatibility (zoom UI removed; visibility no
/// longer depends on it).
pub const MAX_ZOOM: f64 = 10.0;
/// Waveform extraction chunk length (seconds) for long/large media:
/// only the visible chunk(s) plus one ahead are decoded (Tauri
/// `useAudioWaveform` lazy model), never the whole file up front.
pub const WAVEFORM_CHUNK_SECS: f64 = 30.0;
/// Extra chunks prefetched beyond the visible range.
pub const WAVEFORM_PREFETCH_CHUNKS: u32 = 1;
/// In-memory chunk cache bound (LRU). 32 chunks = 16 minutes of peaks
/// at the 30s stride; evicted chunks are re-fetched from the core's
/// disk cache on return.
pub const MAX_WAVEFORM_CHUNKS_IN_MEMORY: usize = 32;
/// Small files use one single-pass waveform request (Tauri parity):
/// at most 300s (the core's per-request cap) and 256MB.
pub const WAVEFORM_SINGLE_PASS_MAX_SECS: f64 = 300.0;
pub const WAVEFORM_SINGLE_PASS_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Waveform request stride for a file: the whole duration for small
/// files (single pass), otherwise fixed 30s chunks fetched lazily.
pub fn waveform_chunk_secs(duration: f64, size_bytes: u64) -> f64 {
    if duration <= WAVEFORM_SINGLE_PASS_MAX_SECS && size_bytes <= WAVEFORM_SINGLE_PASS_MAX_BYTES {
        duration.max(0.1)
    } else {
        WAVEFORM_CHUNK_SECS
    }
}

fn track_pad(track_width: f32) -> f32 {
    TRACK_PAD_PX.min(track_width * 0.25)
}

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
    /// Horizontal zoom factor. Retained for API compatibility; the
    /// timeline scale is fixed at PX_PER_SEC (no zoom UI), so this no
    /// longer affects visibility mapping.
    pub zoom: f64,
    /// Last measured track viewport width (px), fed from the canvas
    /// prepaint measurer each frame (shared cell — entities can't be
    /// reliably updated during render); drives fixed-scale
    /// visibility/paging from any context (render, poll loop).
    pub viewport_width: Rc<Cell<f32>>,
    /// Leftmost visible time in seconds (`0.0..=(duration - visible_duration)`).
    pub scroll_start: f64,
    pub trim_segments: Vec<TrimSegment>,
    pub overlays: Vec<OverlayRange>,
    /// Optional clip-split markers in seconds (from `VideoClipsConfig`).
    pub clip_markers: Vec<f64>,
    /// Waveform request stride in seconds (see `waveform_chunk_secs`):
    /// chunk `i` covers `[i * stride, (i + 1) * stride)`.
    pub waveform_chunk_secs: f64,
    /// Lazily-loaded waveform chunks: normalized peaks `0.0..=1.0` per
    /// chunk index. Only visible/prefetched chunks are present; a
    /// missing chunk paints as the flat baseline, never stretched data.
    pub waveform_chunks: BTreeMap<u32, (f64, std::sync::Arc<[f32]>)>,
    /// Chunk indices in last-touch order (front = eviction candidate).
    waveform_chunk_order: VecDeque<u32>,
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
            viewport_width: Rc::new(Cell::new(0.0)),
            scroll_start: 0.0,
            trim_segments: vec![initial_seg],
            overlays: Vec::new(),
            clip_markers: Vec::new(),
            waveform_chunk_secs: WAVEFORM_CHUNK_SECS,
            waveform_chunks: BTreeMap::new(),
            waveform_chunk_order: VecDeque::new(),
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
    /// Effective pixels/second for a track width: the fixed
    /// `PX_PER_SEC`, expanded (fit-to-width) only when the whole
    /// file would occupy less than the usable track width — very
    /// short clips (e.g. a 2s audio sting) otherwise render as an
    /// 80px sliver at the left with cramped ruler labels.
    pub fn px_per_sec(&self, track_width: f32) -> f64 {
        if track_width <= 1.0 || self.duration <= 0.0 {
            return PX_PER_SEC;
        }
        let usable = f64::from((track_width - 2.0 * track_pad(track_width)).max(1.0));
        (usable / self.duration).max(PX_PER_SEC)
    }

    pub fn visible_duration(&self) -> f64 {
        let vw = self.viewport_width.get();
        if vw > 1.0 {
            let usable = f64::from((vw - 2.0 * track_pad(vw)).max(1.0));
            (usable / self.px_per_sec(vw)).clamp(0.1, self.duration.max(0.1))
        } else {
            self.duration
        }
    }

    pub fn clamp_scroll(&mut self) {
        let max_start = (self.duration - self.visible_duration()).max(0.0);
        self.scroll_start = self.scroll_start.clamp(0.0, max_start);
    }

    /// Pan the visible window by a wheel/trackpad delta in pixels
    /// (positive delta scrolls the view back toward the start).
    pub fn pan_by_px(&mut self, delta_px: f64) {
        let vw = self.viewport_width.get();
        self.scroll_start -= delta_px / self.px_per_sec(vw);
        self.clamp_scroll();
    }

    /// Waveform chunk index containing `time` at the current stride.
    pub fn waveform_chunk_of(&self, time: f64) -> u32 {
        (time.max(0.0) / self.waveform_chunk_secs).floor() as u32
    }

    /// Highest valid chunk index for this duration/stride.
    pub fn max_waveform_chunk(&self) -> u32 {
        if self.waveform_chunk_secs <= 0.0 || self.duration <= self.waveform_chunk_secs {
            0
        } else {
            ((self.duration - 1e-6) / self.waveform_chunk_secs).floor() as u32
        }
    }

    /// Chunks the waveform loader should have: those covering the
    /// visible range, the chunk containing the playhead, and
    /// `WAVEFORM_PREFETCH_CHUNKS` ahead of the visible range. Before
    /// the viewport width is measured, only the playhead chunk (so a
    /// stale `visible_duration() == duration` can't request the whole
    /// file).
    pub fn needed_waveform_chunks(&self) -> Vec<u32> {
        let max_idx = self.max_waveform_chunk();
        let mut set: BTreeSet<u32> = BTreeSet::new();
        set.insert(self.waveform_chunk_of(self.current_time).min(max_idx));
        if self.viewport_width.get() > 1.0 {
            let vis_end = (self.scroll_start + self.visible_duration()).min(self.duration);
            let end_t = (vis_end - 1e-6).max(self.scroll_start).min(self.duration);
            let first = self.waveform_chunk_of(self.scroll_start);
            let last = self.waveform_chunk_of(end_t).min(max_idx);
            for idx in first..=last {
                set.insert(idx);
            }
            for ahead in 1..=WAVEFORM_PREFETCH_CHUNKS {
                if let Some(idx) = last.checked_add(ahead).filter(|i| *i <= max_idx) {
                    set.insert(idx);
                }
            }
        }
        set.into_iter().collect()
    }

    pub fn has_waveform_chunk(&self, idx: u32) -> bool {
        self.waveform_chunks.contains_key(&idx)
    }

    /// Store a decoded chunk, touching it for LRU and evicting the
    /// least-recently-used chunks beyond the in-memory bound.
    pub fn set_waveform_chunk(&mut self, idx: u32, hz: f64, peaks: Vec<f32>) {
        if peaks.is_empty() || !hz.is_finite() || hz <= 0.0 {
            return;
        }
        self.waveform_chunks.insert(idx, (hz, peaks.into()));
        self.waveform_chunk_order.retain(|c| *c != idx);
        self.waveform_chunk_order.push_back(idx);
        while self.waveform_chunk_order.len() > MAX_WAVEFORM_CHUNKS_IN_MEMORY {
            let Some(old) = self.waveform_chunk_order.pop_front() else {
                break;
            };
            self.waveform_chunks.remove(&old);
        }
    }

    pub fn clear_waveform_chunks(&mut self) {
        self.waveform_chunks.clear();
        self.waveform_chunk_order.clear();
    }

    /// Start and span of the audio preview, in seconds.
    pub fn waveform_preview_range(&self) -> (f64, f64) {
        if self.duration <= self.waveform_chunk_secs {
            (0.0, self.duration)
        } else if self.viewport_width.get() > 1.0 {
            (self.scroll_start, self.visible_duration())
        } else {
            let start = f64::from(self.waveform_chunk_of(self.current_time).min(self.max_waveform_chunk()))
                * self.waveform_chunk_secs;
            (start, self.waveform_chunk_secs.min(self.duration - start))
        }
    }

    /// Use every analysis frame covered by the bar, including across chunk boundaries.
    /// The audio can end before the video, so never stretch peaks to fit the duration.
    pub fn waveform_peak(&self, from: f64, to: f64) -> Option<f32> {
        let from = from.max(0.0);
        let to = to.min(self.duration);
        if from >= to {
            return None;
        }
        let mut peak: Option<f32> = None;
        let range = self.waveform_chunk_of(from)..=self.waveform_chunk_of(to);
        for (&idx, (hz, samples)) in self.waveform_chunks.range(range) {
            let start = f64::from(idx) * self.waveform_chunk_secs;
            let first = ((from - start).max(0.0) * hz).floor() as usize;
            let last = ((to - start).min(self.waveform_chunk_secs) * hz).ceil() as usize;
            if let Some(slice) = samples.get(first..last.min(samples.len())) {
                for &amp in slice {
                    peak = Some(peak.unwrap_or_default().max(amp));
                }
            }
        }
        peak
    }

    /// Zoom around an anchor ratio (`0.0` = left edge, `0.5` = center, `1.0` = right edge).
    pub fn set_zoom_anchored(&mut self, next_zoom: f64, anchor_ratio: f64) {
        let anchor_ratio = anchor_ratio.clamp(0.0, 1.0);
        let anchor_time = self.scroll_start + self.visible_duration() * anchor_ratio;
        self.zoom = next_zoom.clamp(1.0, MAX_ZOOM);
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
        let pad = track_pad(track_width);
        // Fixed 80px/sec scale, expanded to fit very short files
        // (see `px_per_sec`): position depends on (time - scroll_start).
        pad + ((time - self.scroll_start) * self.px_per_sec(track_width)) as f32
    }

    pub fn x_to_time(&self, x: f32, track_width: f32) -> f64 {
        if track_width <= 0.0 {
            return self.scroll_start;
        }
        let pad = track_pad(track_width);
        (self.scroll_start + (f64::from(x) - f64::from(pad)) / self.px_per_sec(track_width))
            .clamp(0.0, self.duration)
    }

    /// Ensure the playhead stays in view while playing or stepping,
    /// paging by whole viewports (Tauri-style): when the playhead
    /// crosses the right edge, the view shifts forward one page and
    /// the playhead re-enters at the left edge, at the same position
    /// within the page — instead of follow-scrolling to 85%, which
    /// made the cursor snap back from the edge every few frames.
    pub fn ensure_playhead_visible(&mut self) {
        let vis = self.visible_duration();
        if vis <= 0.0 {
            return;
        }
        while self.current_time >= self.scroll_start + vis {
            self.scroll_start += vis;
        }
        while self.current_time < self.scroll_start {
            self.scroll_start -= vis;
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

    /// Inserts a new trim segment at `time` when it falls in a gap
    /// (Tauri `handleInsertNewAction`): a default 0.3s block centered on
    /// the click, shifted to fit inside the surrounding gap. Returns
    /// false when `time` is inside an existing segment (that's a split)
    /// or the gap is narrower than the default block.
    pub fn insert_trim_at(&mut self, time: f64) -> bool {
        const DEFAULT_LEN: f64 = 0.3;
        if self.trim_segments.iter().any(|s| time >= s.start && time <= s.end) {
            return false;
        }
        let mut left = 0.0;
        let mut right = self.duration;
        for s in &self.trim_segments {
            if s.end <= time {
                left = s.end;
            } else if s.start >= time {
                right = s.start;
                break;
            }
        }
        if right - left < DEFAULT_LEN {
            return false;
        }
        let mut start = time - DEFAULT_LEN / 2.0;
        let mut end = start + DEFAULT_LEN;
        if end > right {
            end = right;
            start = end - DEFAULT_LEN;
        }
        if start < left {
            start = left;
            end = start + DEFAULT_LEN;
        }
        self.push_undo();
        let id = self.gen_id("trim");
        self.trim_segments.push(TrimSegment { id: id.clone(), start, end });
        self.trim_segments
            .sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        self.selection = TimelineSelection::Trim(id);
        true
    }

    /// Overlay twin of `insert_trim_at` (double-click a gap on the
    /// watermark row to add a range there).
    pub fn insert_overlay_at(&mut self, time: f64) -> bool {
        const DEFAULT_LEN: f64 = 0.3;
        if self.overlays.iter().any(|o| time >= o.start && time <= o.end) {
            return false;
        }
        let mut left = 0.0;
        let mut right = self.duration;
        for o in &self.overlays {
            if o.end <= time {
                left = o.end;
            } else if o.start >= time {
                right = o.start;
                break;
            }
        }
        if right - left < DEFAULT_LEN {
            return false;
        }
        let mut start = time - DEFAULT_LEN / 2.0;
        let mut end = start + DEFAULT_LEN;
        if end > right {
            end = right;
            start = end - DEFAULT_LEN;
        }
        if start < left {
            start = left;
            end = start + DEFAULT_LEN;
        }
        self.push_undo();
        let id = self.gen_id("ov");
        self.overlays.push(OverlayRange {
            id: id.clone(),
            label: String::new(),
            start,
            end,
            color_rgb: None,
        });
        self.overlays
            .sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        self.selection = TimelineSelection::Overlay(id);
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
                // Keep at least one range (the full-duration range means
                // "watermark visible throughout"); Tauri's delete has the
                // same guard for both editable rows.
                if before <= 1 {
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
        let ov = OverlayRange {
            id: id.clone(),
            label: label.into(),
            start: s,
            end: e,
            color_rgb: None,
        };
        // Keep the list sorted by start so `overlay_bounds` neighbor
        // math (and therefore the non-overlap invariant) holds.
        let pos = self
            .overlays
            .partition_point(|o| o.start <= ov.start);
        self.overlays.insert(pos, ov);
        self.show_overlay_track = true;
        self.selection = TimelineSelection::Overlay(id.clone());
        id
    }

    /// Bounds `[min_start, max_end]` for overlay `id` based on left/right
    /// neighbors — the overlay twin of `trim_bounds` (Tauri's
    /// `updateActionConstraints` applies to both editable rows).
    pub fn overlay_bounds(&self, id: &str) -> (f64, f64) {
        let Some(idx) = self.overlays.iter().position(|o| o.id == id) else {
            return (0.0, self.duration);
        };
        let min_start = if idx > 0 {
            self.overlays[idx - 1].end
        } else {
            0.0
        };
        let max_end = if idx + 1 < self.overlays.len() {
            self.overlays[idx + 1].start
        } else {
            self.duration
        };
        (min_start, max_end)
    }

    pub fn set_overlay_start(&mut self, id: &str, new_start: f64) {
        let (min_start, _) = self.overlay_bounds(id);
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            let max_start = (ov.end - MIN_SEGMENT_DURATION).max(min_start);
            ov.start = new_start.clamp(min_start, max_start);
        }
    }

    pub fn set_overlay_end(&mut self, id: &str, new_end: f64) {
        let (_, max_end) = self.overlay_bounds(id);
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            let min_end = (ov.start + MIN_SEGMENT_DURATION).min(max_end);
            ov.end = new_end.clamp(min_end, max_end);
        }
    }

    pub fn move_overlay_body(&mut self, id: &str, new_start: f64, span: f64) {
        let (min_start, max_end) = self.overlay_bounds(id);
        let max_start = (max_end - span).max(min_start);
        let start = new_start.clamp(min_start, max_start);
        if let Some(ov) = self.overlays.iter_mut().find(|o| o.id == id) {
            ov.start = start;
            ov.end = (start + span).min(max_end);
        }
    }

    /// Splits whichever overlay range contains `split_time` into two
    /// adjacent ranges — the overlay twin of `split_trim_at` (contiguous
    /// split at the point, like Tauri's `handleSplitAction`).
    pub fn split_overlay_at(&mut self, split_time: f64) -> bool {
        let Some(idx) = self.overlays.iter().position(|o| {
            split_time > o.start + MIN_SEGMENT_DURATION
                && split_time < o.end - MIN_SEGMENT_DURATION
        }) else {
            return false;
        };
        self.push_undo();
        let right_end = self.overlays[idx].end;
        let label = self.overlays[idx].label.clone();
        let color_rgb = self.overlays[idx].color_rgb;
        self.overlays[idx].end = split_time;
        let new_id = self.gen_id("ov");
        self.overlays.insert(
            idx + 1,
            OverlayRange {
                id: new_id.clone(),
                label,
                start: split_time,
                end: right_end,
                color_rgb,
            },
        );
        self.selection = TimelineSelection::Overlay(new_id);
        true
    }

    /// Split-at-time for the toolbar/keyboard: prefer the selected row's
    /// track (Tauri `handleSplitAtCursor`), otherwise split whichever
    /// shown track contains the point.
    pub fn split_at(&mut self, split_time: f64) -> bool {
        match self.selection.clone() {
            TimelineSelection::Overlay(_) => self.split_overlay_at(split_time),
            TimelineSelection::Trim(_) => self.split_trim_at(split_time),
            TimelineSelection::None => {
                (self.show_trim_track && self.split_trim_at(split_time))
                    || (self.show_overlay_track && self.split_overlay_at(split_time))
            }
        }
    }

    /// Adaptive major tick interval (seconds) so ruler labels never
    /// collide at any zoom level. Whole seconds only (user
    /// preference): sub-second steps (0.5s labels like "00:00.50")
    /// are too granular to read — minor ticks remain unlabeled.
    pub fn ruler_step_seconds(&self, track_width: f32) -> f64 {
        let vis = self.visible_duration();
        let target_ticks = (f64::from(track_width) / 76.0).max(2.0);
        let raw_step = vis / target_ticks;
        const NICE_STEPS: [f64; 11] = [
            1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0,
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
pub fn decode_waveform_peaks(bytes: &[u8]) -> (f64, Vec<f32>) {
    if bytes.len() < 16 || &bytes[0..4] != b"COWF" {
        return (0.0, Vec::new());
    }
    let hz = f32::from_le_bytes(bytes[12..16].try_into().unwrap());
    // Cache format (core::waveform::Peaks::bytes): each point is two
    // u16s (peak, rms) — 4 bytes; we keep the peak.
    let payload = &bytes[16..];
    let mut peaks = Vec::with_capacity(payload.len() / 4);
    for chunk in payload.chunks_exact(4) {
        let peak = u16::from_le_bytes([chunk[0], chunk[1]]);
        peaks.push((peak as f32 / 65535.0).clamp(0.0, 1.0));
    }
    (f64::from(hz), peaks)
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
    fn overlay_split_bounds_and_delete_preserve_invariants() {
        // Watermark ranges ride the overlay track with the same rules as
        // trim: contiguous split, neighbor-bounded drags, keep >= 1 range.
        let mut m = TimelineModel::new(30.0);
        m.add_overlay("", 0.0, 30.0);
        assert!(m.show_overlay_track);
        assert_eq!(m.overlays.len(), 1);

        // Can't delete the only range.
        assert!(!m.delete_selected());
        assert_eq!(m.overlays.len(), 1);

        // Contiguous split at the point (no gap).
        assert!(m.split_overlay_at(10.0));
        assert_eq!(m.overlays.len(), 2);
        assert_eq!(m.overlays[0].end, 10.0);
        assert_eq!(m.overlays[1].start, 10.0);
        assert_eq!(m.overlays[1].end, 30.0);

        // Dragging the second range's start left of the first range's end
        // clamps to the shared boundary.
        let second_id = m.overlays[1].id.clone();
        m.set_overlay_start(&second_id, 5.0);
        assert_eq!(m.overlays[1].start, 10.0);
        // Moving the second body left also clamps at the boundary.
        m.move_overlay_body(&second_id, 0.0, 20.0);
        assert_eq!(m.overlays[1].start, 10.0);

        // split_at prefers the selected row's track.
        m.selection = TimelineSelection::Overlay(second_id.clone());
        assert!(m.split_at(20.0));
        assert_eq!(m.overlays.len(), 3);
        assert_eq!(m.trim_segments.len(), 1);

        // Delete works now that more than one range exists; undo restores.
        m.selection = TimelineSelection::Overlay(second_id);
        assert!(m.delete_selected());
        assert_eq!(m.overlays.len(), 2);
        assert!(m.undo());
        assert_eq!(m.overlays.len(), 3);

        // With no selection and only the overlay track shown, split_at
        // splits the overlay — never the hidden trim track.
        assert_eq!(m.selection, TimelineSelection::None);
        assert!(m.split_at(25.0));
        assert_eq!(m.overlays.len(), 4);
        assert_eq!(m.trim_segments.len(), 1);
    }

    #[test]
    fn double_click_gap_inserts_small_block_clamped_to_gap() {
        // Tauri handleInsertNewAction: 0.3s block centered on the click,
        // shifted to fit the surrounding gap; on-segment is a split, not insert.
        let mut m = TimelineModel::new(30.0);
        m.trim_segments = vec![
            TrimSegment { id: "a".into(), start: 0.0, end: 10.0 },
            TrimSegment { id: "b".into(), start: 20.0, end: 30.0 },
        ];
        assert!(!m.insert_trim_at(5.0));
        assert_eq!(m.trim_segments.len(), 2);

        assert!(m.insert_trim_at(15.0));
        assert_eq!(m.trim_segments.len(), 3);
        let ins = &m.trim_segments[1];
        assert_eq!(ins.start, 14.85);
        assert_eq!(ins.end, 15.15);

        // Near the right gap edge it shifts left to fit ending at 20.0.
        let mut m2 = TimelineModel::new(30.0);
        m2.trim_segments = vec![
            TrimSegment { id: "a".into(), start: 0.0, end: 10.0 },
            TrimSegment { id: "b".into(), start: 20.0, end: 30.0 },
        ];
        assert!(m2.insert_trim_at(19.95));
        let ins2 = &m2.trim_segments[1];
        assert_eq!(ins2.end, 20.0);
        assert!((ins2.start - 19.7).abs() < 1e-9);

        // Gap narrower than the default block: nothing inserted.
        let mut m3 = TimelineModel::new(30.0);
        m3.trim_segments = vec![
            TrimSegment { id: "a".into(), start: 0.0, end: 10.0 },
            TrimSegment { id: "b".into(), start: 10.2, end: 30.0 },
        ];
        assert!(!m3.insert_trim_at(10.1));
        assert_eq!(m3.trim_segments.len(), 2);

        // Overlay twin behaves the same on the watermark row.
        let mut m4 = TimelineModel::new(30.0);
        m4.add_overlay("", 0.0, 10.0);
        m4.add_overlay("", 20.0, 30.0);
        assert!(!m4.insert_overlay_at(5.0));
        assert!(m4.insert_overlay_at(15.0));
        assert_eq!(m4.overlays.len(), 3);
        assert_eq!(m4.overlays[1].start, 14.85);
        assert_eq!(m4.selection, TimelineSelection::Overlay(m4.overlays[1].id.clone()));
    }

    #[test]
    fn zoom_anchored_preserves_cursor_time_and_snaps_accurately() {
        // Fixed 80px/sec scale: a 624px viewport (600px usable)
        // shows 7.5s regardless of the legacy zoom field.
        let mut m = TimelineModel::new(60.0);
        m.viewport_width.set(624.0);
        assert!((m.visible_duration() - 7.5).abs() < 1e-6);

        m.seek(32.0);
        let (snapped_t, snapped) = m.snap_time(32.05, 600.0, 8.0, None);
        assert!(snapped);
        assert!((snapped_t - 32.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_pan_moves_and_clamps_scroll_start() {
        let mut m = TimelineModel::new(100.0);
        m.viewport_width.set(624.0); // usable 600px @80px/s = 7.5s view
        m.pan_by_px(-800.0);
        assert!((m.scroll_start - 10.0).abs() < 1e-6);
        m.pan_by_px(400.0);
        assert!((m.scroll_start - 5.0).abs() < 1e-6);
        // Clamps at both ends.
        m.pan_by_px(100_000.0);
        assert!(m.scroll_start.abs() < 1e-6);
        m.pan_by_px(-100_000.0);
        assert!((m.scroll_start - 92.5).abs() < 1e-6);
    }

    #[test]
    fn short_duration_expands_to_fit_width() {
        let m = TimelineModel::new(2.0);
        // 1000px track, duration 2s: the whole file expands to fit.
        let px = m.px_per_sec(1000.0);
        assert!(px > PX_PER_SEC, "expected expanded scale, got {px}");
        let end_x = m.time_to_x(2.0, 1000.0);
        assert!((f64::from(end_x) - (1000.0 - f64::from(track_pad(1000.0)))).abs() < 1.0);
        assert!((m.x_to_time(end_x, 1000.0) - 2.0).abs() < 1e-6);
        // Long files keep the fixed scale.
        let long = TimelineModel::new(3600.0);
        assert_eq!(long.px_per_sec(1000.0), PX_PER_SEC);
    }

    #[test]
    fn track_padding_insets_zero_and_end() {
        let m = TimelineModel::new(60.0);
        // Fixed scale: x = pad + t * 80px/s (scroll 0).
        assert!((m.time_to_x(0.0, 600.0) - TRACK_PAD_PX).abs() < 1e-3);
        assert!((m.time_to_x(1.0, 600.0) - (TRACK_PAD_PX + PX_PER_SEC as f32)).abs() < 1e-3);
        assert!(m.x_to_time(TRACK_PAD_PX, 600.0).abs() < 1e-6);
        assert!(m.x_to_time(0.0, 600.0).abs() < 1e-6);
        assert!((m.x_to_time(TRACK_PAD_PX + 80.0, 600.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn playhead_pages_by_viewport() {
        let mut m = TimelineModel::new(10.0);
        m.viewport_width.set(264.0); // usable 240px @80px/s = 3.0s view
        assert!((m.visible_duration() - 3.0).abs() < 1e-6);
        // Crossing the right edge pages forward a full viewport:
        // playhead re-enters at the left edge of the next page.
        m.seek(3.0);
        assert!((m.scroll_start - 3.0).abs() < 1e-6);
        m.seek(6.5);
        assert!((m.scroll_start - 6.0).abs() < 1e-6);
        // Seeking back before the window pages backward likewise.
        m.seek(1.0);
        assert!(m.scroll_start.abs() < 1e-6);
        // The very end stays on the last page (clamped), playhead at right edge.
        m.seek(10.0);
        assert!((m.scroll_start - 7.0).abs() < 1e-6);
    }

    #[test]
    fn zoom_capped_at_10x() {
        // Legacy zoom field still clamps, but visibility is fixed-scale.
        let mut m = TimelineModel::new(60.0);
        m.viewport_width.set(624.0);
        m.set_zoom_anchored(50.0, 0.5);
        assert!((m.zoom - MAX_ZOOM).abs() < 1e-9);
        assert!((m.visible_duration() - 7.5).abs() < 1e-6);
    }

    #[test]
    fn waveform_stride_single_pass_only_for_small_files() {
        assert_eq!(waveform_chunk_secs(120.0, 10 * 1024 * 1024), 120.0);
        assert_eq!(waveform_chunk_secs(300.0, WAVEFORM_SINGLE_PASS_MAX_BYTES), 300.0);
        assert_eq!(waveform_chunk_secs(301.0, 10 * 1024 * 1024), WAVEFORM_CHUNK_SECS);
        assert_eq!(
            waveform_chunk_secs(120.0, WAVEFORM_SINGLE_PASS_MAX_BYTES + 1),
            WAVEFORM_CHUNK_SECS
        );
    }

    #[test]
    fn needed_waveform_chunks_covers_visible_plus_one_ahead() {
        let mut m = TimelineModel::new(7200.0);
        // Unknown viewport: only the playhead chunk, never the whole file.
        assert_eq!(m.needed_waveform_chunks(), vec![0]);
        m.viewport_width.set(2064.0); // usable 2040px @80px/s = 25.5s view
        assert_eq!(m.needed_waveform_chunks(), vec![0, 1]);
        // Paging far ahead requests only the new page + one ahead.
        m.seek(100.0);
        let needed = m.needed_waveform_chunks();
        assert!(!needed.contains(&0), "stale chunk 0 in {needed:?}");
        assert!(needed.contains(&3) && needed.contains(&4), "{needed:?}");
        assert!(needed.len() <= 3, "{needed:?}");
    }

    #[test]
    fn waveform_partial_tail_follows_seeking_and_resizing() {
        let mut m = TimelineModel::new(307.0);
        m.waveform_chunk_secs = waveform_chunk_secs(m.duration, 0);
        m.current_time = 306.0;
        assert_eq!(m.waveform_preview_range(), (300.0, 7.0));
        assert_eq!(m.needed_waveform_chunks(), vec![10]);
        let mut peaks = vec![0.0; 350];
        peaks[300] = 0.9;
        m.set_waveform_chunk(10, 50.0, peaks);
        for width in [500.0, 1200.0, 2000.0] {
            m.viewport_width.set(width);
            m.seek(306.0);
            let (start, span) = m.waveform_preview_range();
            assert!(start <= 306.0 && start + span >= 306.0);
            assert_eq!(m.waveform_peak(306.0, 306.02), Some(0.9));
        }
    }

    #[test]
    fn waveform_preserves_short_peaks_when_resized_and_across_chunks() {
        let mut m = TimelineModel::new(37.0);
        let mut samples = vec![0.0; 1500];
        samples[501] = 0.8;
        m.set_waveform_chunk(0, 50.0, samples);
        assert_eq!(m.waveform_peak(30.0, 30.1), None);
        m.set_waveform_chunk(1, 50.0, vec![0.9, 0.0]);
        assert_eq!(m.waveform_peak(29.99, 30.01), Some(0.9));
        assert_eq!(m.waveform_peak(30.03, 30.04), Some(0.0));
        assert_eq!(m.waveform_peak(31.0, 32.0), None);
        for width in [240, 480, 960, 1920] {
            let step = m.duration * 3.0 / width as f64;
            let start = (10.03 / step).floor() * step;
            assert_eq!(m.waveform_peak(start, start + step), Some(0.8));
        }
    }

    #[test]
    fn waveform_chunks_evict_lru_beyond_bound() {
        let mut m = TimelineModel::new(3600.0);
        for i in 0..40u32 {
            m.set_waveform_chunk(i, 50.0, vec![0.5]);
        }
        assert_eq!(m.waveform_chunks.len(), MAX_WAVEFORM_CHUNKS_IN_MEMORY);
        assert!(!m.has_waveform_chunk(0));
        assert!(m.has_waveform_chunk(39));
        // Touching an old chunk protects it from eviction.
        m.set_waveform_chunk(8, 50.0, vec![0.75]);
        m.set_waveform_chunk(40, 50.0, vec![0.5]);
        assert!(m.has_waveform_chunk(8));
    }

    #[test]
    fn decode_waveform_peaks_reads_u16_peak_pairs() {
        // COWF cache layout: header + per-point (peak, rms) u16 pairs.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"COWF");
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&2_u32.to_le_bytes());
        bytes.extend_from_slice(&100.0f32.to_le_bytes());
        bytes.extend_from_slice(&32768u16.to_le_bytes());
        bytes.extend_from_slice(&16384u16.to_le_bytes());
        bytes.extend_from_slice(&58982u16.to_le_bytes());
        bytes.extend_from_slice(&6553u16.to_le_bytes());
        let (hz, peaks) = decode_waveform_peaks(&bytes);
        assert_eq!(hz, 100.0);
        assert_eq!(peaks.len(), 2);
        assert!((peaks[0] - 32768.0 / 65535.0).abs() < 1e-6);
        assert!((peaks[1] - 58982.0 / 65535.0).abs() < 1e-6);
        assert!(decode_waveform_peaks(b"bad").1.is_empty());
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

//! CompressO GPUI migration spike — application entry and root view.
//!
//! Boot pattern from gpui-kit 0.13.0 docs (crate page):
//! `gpui_kit::application().with_assets(...).run(|cx| { gpui_kit::init(cx);
//! gpui_kit::open_window(...) })`. The window content is wrapped in
//! gpui-component's `Root` (pattern from its root.rs tests) so Dialog and
//! Notification overlays work.
//!
//! COMPILE STATUS: GREEN 2026-12-10 01:13:20 — `cargo check` exit 0 and
//! `cargo build` exit 0 (01:21:29) on nightly 1.102 (this crate's own
//! rust-toolchain.toml; repo-root 1.95.0 pin for src-tauri untouched),
//! gpui-fast backend with trimmed features. Stable 1.95.0 cannot compile
//! either gpui-kit backend (unstable `drop_guard`, rust#144426).
//! See docs/gpui-migration/progress.md (v4 ladder log) and README.md
//! for build commands (incl. the local-libs RUSTFLAGS link workaround).

mod adapter;
mod app;
mod bridge;
#[cfg(target_os = "macos")]
mod macos;
mod components;
pub mod core;
mod gallery;
mod i18n;
mod pdf;
mod queue;
mod screens;
mod settings;
mod stream;
pub mod sys;
mod theme;
mod timeline;
mod ui;
pub mod utils;

use gpui_kit::component::input::InputState;
use gpui_kit::component::label::Label;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::calendar::CalendarState;
use gpui_kit::component::color_picker::ColorPickerState;
use gpui_kit::component::input::EditorState;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::menu::AppMenuBar;
use gpui_kit::component::time_field::TimeFieldState;
use gpui_kit::component::combobox::ComboboxState;
use gpui_kit::component::date_picker::DatePickerState;
use gpui_kit::component::select::SelectState;
use gpui_kit::component::table::TableState;
use gpui_kit::component::IndexPath;
use gpui_kit::component::slider::SliderState;
use gpui_kit::component::button::Button;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::Root;
use gpui_kit::prelude::*;
use gpui_kit::*;

use adapter::DummyAdapter;

actions!(compresso_spike, [Quit]);

/// Top-level screens (sensible default, v2): one window, TabBar switcher.
/// Real app has separate windows (main/tray/preparation) — spike keeps one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Components,
    Settings,
    Queue,
    Timeline,
    Pdf,
}

impl Screen {
    pub fn all() -> [Screen; 6] {
        [
            Screen::Main,
            Screen::Components,
            Screen::Settings,
            Screen::Queue,
            Screen::Timeline,
            Screen::Pdf,
        ]
    }
    pub fn label(self) -> &'static str {
        match self {
            Screen::Main => "Compress",
            Screen::Components => "Components",
            Screen::Settings => "Settings",
            Screen::Queue => "Queue / History",
            Screen::Timeline => "Timeline spike",
            Screen::Pdf => "PDF spike",
        }
    }
    fn index(self) -> usize {
        Screen::all().iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// v49 product shell mode: COMPRESSO_GPUI_PRODUCT=1 hides the
/// proof chrome (tab bar + tray toggle, spike header label,
/// prep box) launching straight into the Main screen.
///
/// v56 packaged-layout default: an explicit env value always
/// wins ("1"/"true" = product, "0"/"false" = spike). With the
/// env unset, the mode defaults by exe layout: product when
/// the exe sits in the packaged layout (a sibling `compressO`
/// backend next to current_exe — the v41+ deb layout, where
/// the .desktop Exec also sets the env), spike otherwise.
/// Dev runs (target/debug, no sibling backend) are unchanged.
pub fn product_mode() -> bool {
    static PRODUCT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PRODUCT.get_or_init(|| {
        match std::env::var("COMPRESSO_GPUI_PRODUCT").as_deref().map(str::trim) {
            Ok("1") | Ok("true") | Ok("TRUE") => true,
            Ok("0") | Ok("false") | Ok("FALSE") => false,
            _ => packaged_layout(),
        }
    })
}

/// Packaged layout = backend sibling `compressO` next to the exe.
fn packaged_layout() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("compressO")))
        .map(|p| p.is_file())
        .unwrap_or(false)
}

/// v55 window-close true-exit: gpui-fast 0.1.22's loop keeps
/// running with zero windows in this build (v52 evidence; nested
/// repro 18:24: WM_DELETE delivers should_close, cx.quit() ->
/// platform.quit() -> calloop stop, but an externally destroyed
/// X window never reaches app-level removal at all — the linux
/// x11 client has no DestroyNotify handling, so the window leaks
/// in cx.windows and QuitMode::LastWindowClosed never fires).
/// Cleanup therefore runs once from whichever path fires first
/// (should_close / on_window_closed / watchdog / Ctrl+Q):
/// stream-kill -> reap spawned backend -> save bounds, THEN
/// cx.quit() plus a 1s backstop thread that process::exit(0)s
/// if the loop still has not stopped. Tradeoff (accepted,
/// documented in HANDOVER v55): exit() skips destructors, but
/// reap+save already happened, so no orphan backend/state loss.
static CLOSE_CLEANUP_DONE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn run_close_cleanup(source: &str) -> bool {
    if CLOSE_CLEANUP_DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    eprintln!("lifecycle: close cleanup ({source})");
    crate::stream::kill_registered_stream_child();
    crate::bridge::reap_spawned_backend();
    match crate::bridge::last_bounds() {
        Some(b) => {
            if let Err(e) = crate::bridge::save_window_state(&b) {
                eprintln!("window-state save on close failed: {e}");
            }
        }
        None => eprintln!("lifecycle: no bounds snapshot to save ({source})"),
    }
    true
}

fn schedule_exit_backstop() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(1));
        eprintln!("lifecycle: exit backstop firing (loop did not stop after quit)");
        std::process::exit(0);
    });
}

/// v55 Linux watchdog: polls _NET_CLIENT_LIST for our own pid
/// (kwin sets _NET_WM_PID). Covers the destroy-without-delete
/// leak where neither should_close nor app-level window removal
/// fires. Arms only after first sighting; exits the process
/// (after cleanup) only after 2 consecutive absences. Inert
/// without a WM/X11 (never arms -> thread ends after deadline).
#[cfg(target_os = "linux")]
fn spawn_close_watchdog() {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    std::thread::spawn(|| {
        let me = std::process::id();
        let Ok((conn, screen)) = x11rb::rust_connection::RustConnection::connect(None) else {
            eprintln!("lifecycle: close watchdog disabled (no X11 connection)");
            return;
        };
        let root = conn.setup().roots[screen].root;
        let intern = |name: &[u8]| -> Option<u32> {
            conn.intern_atom(false, name)
                .ok()
                .and_then(|h| h.reply().ok())
                .map(|r| r.atom)
        };
        let Some(pid_atom) = intern(b"_NET_WM_PID") else {
            eprintln!("lifecycle: close watchdog disabled (no _NET_WM_PID atom)");
            return;
        };
        // Presence = any window in the tree carrying our
        // _NET_WM_PID. (v55 nested evidence: kwin's
        // _NET_CLIENT_LIST stayed empty there AND kwin
        // reparents clients under frame windows, so a bounded
        // tree walk is the reliable source.)
        let present = || -> Option<bool> {
            let mut stack: Vec<(u32, u32)> = vec![(root, 0)];
            let mut visited = 0u32;
            while let Some((xid, depth)) = stack.pop() {
                visited += 1;
                if visited > 512 {
                    break;
                }
                if xid != root {
                    if let Some(ph) = conn
                        .get_property(false, xid, pid_atom, AtomEnum::CARDINAL, 0, 1)
                        .ok()
                        .and_then(|h| h.reply().ok())
                    {
                        if ph.value32().and_then(|mut it| it.next()) == Some(me) {
                            return Some(true);
                        }
                    }
                }
                if depth < 4 {
                    if let Some(tree) =
                        conn.query_tree(xid).ok().and_then(|h| h.reply().ok())
                    {
                        for c in tree.children {
                            stack.push((c, depth + 1));
                        }
                    }
                }
            }
            Some(false)
        };
        let mut armed = false;
        let mut absent = 0u32;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if !armed && std::time::Instant::now() > deadline {
                eprintln!("lifecycle: close watchdog never armed (own pid never sighted)");
                return;
            }
            match present() {
                Some(true) => {
                    armed = true;
                    absent = 0;
                }
                Some(false) => {
                    if armed {
                        absent += 1;
                        if absent >= 2 {
                            eprintln!(
                                "lifecycle: watchdog saw own windows gone (root children)"
                            );
                            run_close_cleanup("watchdog");
                            std::process::exit(0);
                        }
                    }
                }
                None => {}
            }
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn spawn_close_watchdog() {}

/// Simulated compression state machine (v2 item 1). Transitions are driven
/// by buttons (Compress → running; Pause/Resume toggle; Tick advances;
/// at 100% → completed). No timer/process: dummy data only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressState {
    Idle,
    Running,
    Paused,
    Completed,
}

impl CompressState {
    pub fn label(self) -> &'static str {
        match self {
            CompressState::Idle => "idle",
            CompressState::Running => "running",
            CompressState::Paused => "paused",
            CompressState::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DummyFile {
    pub name: String,
    pub kind: String, // video | image | audio | document
    pub size: String,
    pub checked: bool,
    /// Real filesystem path (v29: filled by bridge inspect import;
    /// empty for the built-in dummy rows).
    pub path: String,
    /// Probe summary from bridge inspect (v29), e.g. "320x180 · h264 · 1.0s".
    pub detail: String,
    /// Spike-local thumbnail PNG from inspect extraction (v30).
    pub thumb_path: String,
    /// Serialized bridge-inspect file object (v32 full-info panel).
    pub probe_json: String,
}

/// One finished job output tracked for the save-flow UI (v30 item 4).
#[derive(Debug, Clone)]
pub struct LastOutput {
    pub name: String,
    pub source_path: String,
    pub saved_path: String,
    pub cached_path: String,
    pub orig_size: u64,
    pub out_size: u64,
    pub larger: bool,
    pub saved: bool,
    /// v36: split-clip outputs when the job used clips.
    pub clip_paths: Vec<String>,
    pub clip_thumbs: Vec<String>,
    /// Extracted still from the saved output (compare parity).
    pub out_thumb: String,
}

pub struct AppView {
    pub adapter: DummyAdapter,
    /// Read-only bridge probe result from startup (see bridge.rs):
    /// proves live-app reachability or explains the dummy fallback.
    /// Filled asynchronously by a background thread (v8): starts as
    /// "probing…", channel polled in render.
    pub backend_status: String,
    pub bridge_rx: Option<std::sync::mpsc::Receiver<bridge::BridgeData>>,
    /// In-flight bridge write op result channel (v10 async writes).
    pub bridge_op_rx: Option<std::sync::mpsc::Receiver<bridge::BridgeOpResult>>,
    /// Preparation surface (v44): latest hello tools snapshot.
    /// Panel shows while prep_known && !prep_ready; clears on ready.
    pub prep_phase: String,
    pub prep_message: String,
    pub prep_progress: f32,
    pub prep_ready: bool,
    pub prep_known: bool,
    /// Last settings-write outcome text for the Settings screen.
    pub settings_write_status: String,
    /// Last settings-read outcome text (live vs fallback, v11).
    pub settings_read_status: String,
    /// Debounced write-back state (v12): set by switch toggles,
    /// flushed by the render poll after 600ms quiet.
    pub settings_dirty: bool,
    pub settings_write_at: Option<std::time::Instant>,
    /// Live bridge rows once fetched (Some only when the real app
    /// answered); None → Queue screen uses DummyAdapter rows.
    pub bridge_history_rows: Option<Vec<String>>,
    pub bridge_queue_rows: Option<Vec<String>>,
    pub screen: Screen,
    // Hello-window / proof state (Milestone 2 + 4)
    pub switch_on: bool,
    pub check_on: bool,
    pub text_input: Entity<InputState>,
    pub slider: Entity<SliderState>,
    pub choice_idx: usize,
    /// Components-batch radio group selection (v8 item 5).
    pub radio_idx: usize,
    // Batch3 (v10) component states
    pub table_state: Entity<TableState<components::BatchTableDelegate>>,
    pub combo_state: Entity<ComboboxState<Vec<String>>>,
    pub date_state: Entity<DatePickerState>,
    pub color_state: Entity<ColorPickerState>,
    pub stepper_idx: usize,
    // Batch4 (v11) states
    pub calendar_state: Entity<CalendarState>,
    pub pagination_page: usize,
    // Batch5 (v12) states
    pub time_state: Entity<TimeFieldState>,
    pub textarea_state: Entity<TextareaState>,
    pub number_state: Entity<InputState>,
    pub app_menu_bar: Entity<AppMenuBar>,
    // Batch6/compare/viewer/office state (v13)
    pub anim_count: i32,
    pub unit_mb: bool,
    pub glide_on: bool,
    pub boundary_tripped: bool,
    pub toggle_open: bool,
    pub pop_count: u32,
    pub compare_x: f32,
    pub iv_zoom_w: f32,
    pub iv_x: f32,
    pub iv_y: f32,
    pub iv_last: Option<(f32, f32)>,
    pub editor_state: Entity<EditorState>,
    pub office_status: String,
    pub office_img_path: Option<std::path::PathBuf>,
    pub office_paras: Vec<String>,
    pub about_update_status: String,
    // v52 window-state: last polled bounds + debounce bookkeeping.
    pub window_last: Option<crate::bridge::SavedWindowBounds>,
    pub window_saved: Option<crate::bridge::SavedWindowBounds>,
    pub window_dirty_since: Option<std::time::Instant>,
    pub autostart_on: bool,
    // SlidingPanels (v14)
    pub sliding_idx: usize,
    pub sliding_from: f32,
    pub sliding_seq: u32,
    // GlidingToggle thumb + AnimatedNumber tween (v15)
    pub glide_from: f32,
    pub glide_seq: u32,
    pub anim_from: f32,
    pub anim_tween_seq: u32,
    // AnimatedLabel slide + UnitSwitch thumb + Code chip + ScrollShadow (v16)
    pub anim_label_idx: usize,
    pub al_from: f32,
    pub al_seq: u32,
    pub unit_from: f32,
    pub unit_seq: u32,
    pub code_copied: bool,
    pub ss_handle: gpui_kit::ScrollHandle,
    pub snap_on: bool,
    pub audio_ring: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
    pub audio_out_stream: Option<cpal::Stream>,
    // v18 stream buffer-return + waveform viewer state
    pub stream_buf_tx: Option<std::sync::mpsc::Sender<Vec<u8>>>,
    pub timeline_focus: gpui_kit::FocusHandle,
    pub stream_buf_returned: u64,
    pub single_proc: bool,
    pub wv_zoom: f32,
    pub wv_off: f32,
    pub wv_last: Option<(f32, f32)>,
    pub layout_collapsed: bool,
    pub dashed_active: bool,
    pub dashed_flow: bool,
    /// Real gpui-component Select state for the components proof page
    /// (choices list). Selection read back via selected_value() in render.
    pub choice_select: Entity<SelectState<Vec<String>>>,
    /// Real Select state for the main screen's Extension control.
    pub extension_select: Entity<SelectState<Vec<String>>>,
    /// Real dropdowns (v42 item 2) for single-view Codec/Resolution;
    /// change-tracked sync into cfg_codec/cfg_resolution.
    pub codec_select: Entity<SelectState<Vec<String>>>,
    pub resolution_select: Entity<SelectState<Vec<String>>>,
    pub codec_select_prev: String,
    pub resolution_select_prev: String,
    pub hdr_select: Entity<SelectState<Vec<String>>>,
    pub speed_select: Entity<SelectState<Vec<String>>>,
    pub fps_select: Entity<SelectState<Vec<String>>>,
    pub audio_codec_select: Entity<SelectState<Vec<String>>>,
    pub audio_bitrate_select: Entity<SelectState<Vec<String>>>,
    pub channels_select: Entity<SelectState<Vec<String>>>,
    pub hdr_select_prev: String,
    pub speed_select_prev: String,
    pub fps_select_prev: String,
    pub audio_codec_select_prev: String,
    pub audio_bitrate_select_prev: String,
    pub channels_select_prev: String,
    pub progress: f32, // 0..100 for Progress::value
    // Main screen (Milestone 5 + v2 item 1)
    pub files: Vec<DummyFile>,
    pub selected_file: Option<usize>,
    pub extension_idx: usize,
    pub quality_slider: Entity<SliderState>,
    pub compress: CompressState,
    // Settings screen (v2 item 2; v29 item 3: ALL DomainSettings
    // switches live, not just the original five)
    pub hw_accel: bool,
    pub completion_sound: bool,
    pub preserve_folders: bool,
    pub skip_larger: bool,
    pub replace_original: bool,
    pub copy_output_clipboard: bool,
    pub copy_batch_clipboard: bool,
    pub show_menu_bar_icon: bool,
    pub watch_clipboard: bool,
    pub enable_waveforms: bool,
    pub auto_compress: bool,
    pub retry_target_size_cpu: bool,
    pub enable_video_previews: bool,
    pub prevent_sleep: bool,
    pub keep_screen_on: bool,
    pub open_menu_bar_only: bool,
    pub preset_idx: usize,
    /// Live preset list from the backend probe (v29); empty → dummy strip.
    pub bridge_presets: Vec<bridge::BridgePreset>,
    /// Preset-strip selection verified via getPreset (v29), used as
    /// the video preset id for live compress jobs.
    pub selected_preset_id: Option<String>,
    /// Media type of the applied preset (ids are shared across
    /// types; only a video preset feeds the compress job — v29).
    pub selected_preset_media: Option<String>,
    pub selected_preset_label: String,
    /// Settings screen scroll handle (v29: 16 rows overflow 1080p).
    pub settings_scroll: gpui_kit::ScrollHandle,
    /// Main right-column scroll handle (v32).
    pub batch_scroll: gpui_kit::ScrollHandle,
    pub batch_left_scroll: gpui_kit::ScrollHandle,
    // Settings dialog parity (v35): page/search/preset/watch/history state
    pub settings_page: usize,
    pub settings_preset_tab: usize,
    pub save_location: String,
    pub save_folder_str: String,
    pub cfg_template: String,
    pub template_input: Entity<InputState>,
    pub hist_input: Entity<InputState>,
    pub history_entries: Vec<serde_json::Value>,
    pub hist_loaded: bool,
    pub watch_folders_list: Vec<serde_json::Value>,
    pub preset_detail: String,
    pub accent_idx: usize,
    pub theme_idx: usize,
    pub cfg_cpu_cores: i32,
    // Per-file config (v30 item 2): contract patch state. Values
    // are spike UI state; job_contracts() folds them into the
    // fetched base preset contract for the selected file type.
    // v32 parity state:
    pub batch_filter: usize,
    pub batch_acc: usize,
    pub single_open: bool,
    pub completed: bool,
    pub completed_single: bool,
    pub compare_on: bool,
    pub info_open: bool,
    pub info_tab: usize,
    pub just_removed: bool,
    pub cfg_lossless: bool,
    pub cfg_trim_on: bool,
    // Single-view trimmer (v42): seconds; trim_end <= 0 means unset (= duration).
    pub trim_start: f64,
    pub trim_end: f64,
    pub trim_drag: Option<bool>,
    pub trim_last: Option<(f32, f64)>,
    pub feat_codec: bool,
    pub feat_hdr: bool,
    pub feat_res: bool,
    pub feat_speed: bool,
    pub feat_fps: bool,
    pub feat_acodec: bool,
    pub feat_abitrate: bool,
    pub feat_channels: bool,
    pub cfg_channels: String,
    pub cfg_tab: usize,
    pub cfg_quality: f32,
    pub cfg_target: bool,
    pub cfg_target_mb: f32,
    pub cfg_codec: String,
    pub cfg_resolution: String,
    pub cfg_fps: String,
    pub cfg_hdr: String,
    pub cfg_audio_codec: String,
    pub cfg_audio_bitrate: String,
    pub cfg_volume: i32,
    /// v43 item 3c: explicit audio-track selection (indexes into
    /// probed audioStreams); None = default (all tracks).
    pub cfg_tracks: Option<Vec<usize>>,
    pub cfg_speed: String,
    pub cfg_metadata: String,
    pub cfg_clips: String,
    pub cfg_clips_count: i32,
    pub cfg_clips_seconds: f32,
    pub lang_idx: usize,
    pub pdf_dpi: u32,
    pub pdf_grayscale: bool,
    pub pdf_modify: bool,
    pub pdf_hayro_page: u32,
    pub pdf_hayro_pending: u32,
    pub cfg_subs_preserve: bool,
    pub cfg_thumbnail: bool,
    pub cfg_base: Option<serde_json::Value>,
    pub cfg_validated: bool,
    pub cfg_status: String,
    // MediaTransformer basics (v30 item 3)
    pub tf_open: bool,
    pub tf_rotate: u32,
    pub tf_fliph: bool,
    pub tf_flipv: bool,
    pub tf_crop_idx: usize,
    /// Crop rect as fractions (x, y, w, h) of the preview box.
    pub tf_rect: (f32, f32, f32, f32),
    pub tf_full: bool,
    pub tf_drag_mode: u8,
    pub tf_straighten: f32,
    pub straighten_slider: Entity<SliderState>,
    /// Drag snapshot: (win_x, win_y, base_x, base_y, base_w, base_h).
    pub tf_drag: Option<(f32, f32, f32, f32, f32, f32)>,
    pub tf_preview_path: String,
    pub tf_status: String,
    // Save flows (v30 item 4)
    pub last_outputs: Vec<LastOutput>,
    pub save_status: String,
    // Import/probe + live compress progress (v29 items 1-2)
    pub import_status: String,
    pub portal_pick_dirs: bool,
    pub portal_pending: bool,
    pub portal_timeout_rx: Option<std::sync::mpsc::Receiver<()>>,
    pub portal_result_rx:
        Option<std::sync::mpsc::Receiver<Result<Option<Vec<String>>, String>>>,
    pub single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    pub single_focus_pending: bool,
    /// Open-with argv paths awaiting auto-inspect (v46 item 2).
    pub argv_import_pending: Vec<String>,
    pub compress_status: String,
    pub compress_progress_rx: Option<std::sync::mpsc::Receiver<String>>,
    pub compress_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Parallel queue-op channel (v29 item 4): refresh/pause/clear
    /// while a compress op occupies the main channel.
    pub queue_op_rx: Option<std::sync::mpsc::Receiver<bridge::BridgeOpResult>>,
    // Queue screen (v2 item 3)
    pub queue_paused: bool,
    /// Last bridge write-op result shown in the Queue header (v9).
    pub queue_action_status: String,
    /// Tray queue popover (v45): compact in-window queue panel,
    /// header-toggle; Linux spike has no system tray icon.
    pub show_tray_queue: bool,
    pub tray_focus: gpui_kit::FocusHandle,
    // v52: root focus so the root on_key_down shortcut handler
    // receives keys even before any pane is clicked/focused.
    pub root_focus: gpui_kit::FocusHandle,
    // Timeline spike (v2 item 6; v6 real-canvas state)
    pub playhead: f32, // 0.0..=1.0 fraction of the dummy timeline
    pub selected_block: usize,
    /// Mutable block starts (seconds) for timeline::BLOCK_KINDS; lengths
    /// and rows are constants in timeline.rs.
    pub block_starts: [f32; 5],
    /// Mutable block lengths (seconds); starts are block_starts above.
    pub block_lens: [f32; 5],
    /// Index of the block currently being dragged with the mouse, if any.
    pub block_drag: Option<usize>,
    /// Edge-resize in progress: (block index, is_right_edge).
    pub block_resize: Option<(usize, bool)>,
    /// (start, len) captured when an edge grab began.
    pub block_resize_orig: (f32, f32),
    /// Seconds between the grab point and the dragged block's start.
    pub block_grab_offset: f32,
    /// VideoPlayer spike (v6): frame PNGs extracted offline by the bundled
    /// ffmpeg from /tmp/opencode/vf/testsrc.mp4, in timestamp order.
    pub video_frames: Vec<std::path::PathBuf>,
    // Streaming video prototype state (stream.rs, v8 item 3)
    pub stream_frame: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    pub stream_playing: bool,
    pub stream_started: bool,
    pub stream_timer_started: bool,
    pub stream_decoded: u64,
    pub stream_fps: f64,
    pub stream_displayed: u64,
    /// Audio-probe position/drift from latest StreamMsg (v10 visual clock).
    pub stream_audio_secs: f64,
    pub stream_drift_ms: f64,
    /// Stage-2 visual counters (v17): segment drift extremes + audio chunks.
    pub stream_drift_min: f64,
    pub stream_drift_max: f64,
    pub stream_audio_chunks: u64,
    /// v21 audio-out position (OUT_FRAMES/device rate), seconds.
    pub stream_out_secs: f64,
    /// v21 out-position value at last segment-loop boundary.
    pub stream_out_epoch: f64,
    /// Master-clock presentation state (v10 item 3): held frame
    /// awaiting its PTS, last presented PTS, held/dropped polls.
    pub stream_queue: std::collections::VecDeque<(std::sync::Arc<gpui_kit::RenderImage>, f64)>,
    pub stream_queue_max: usize,
    pub stream_last_push_pts: f64,
    pub stream_out_epoch_pending: bool,
    pub pdf_focus: gpui_kit::FocusHandle,
    pub stream_pts: f64,
    pub stream_held: u64,
    pub stream_dropped: u64,
    /// Polls (40ms) that found no new frame while playing (v10 measurement).
    pub stream_blank: u64,
    pub stream_last_present: Option<std::time::Instant>,
    pub stream_error: Option<String>,
    pub stream_rx: Option<std::sync::mpsc::Receiver<stream::StreamMsg>>,
    pub stream_ctrl: Option<std::sync::mpsc::Sender<stream::StreamCtrl>>,
    // PDF spike (v8 item 4): hayro-rendered page path + button status
    pub pdf_hayro_path: Option<std::path::PathBuf>,
    /// v43 item 2: hayro is the PDF-tab default (auto-requested
    /// once); GS spike render only via explicit fallback toggle.
    pub pdf_hayro_auto: bool,
    pub pdf_show_gs: bool,
    pub pdf_status: String,
    /// PDF tab sidebar/zoom state (v9 item 4): selected page
    /// (1-based) and rendered-page display width in px.
    pub pdf_page: usize,
    /// Per-page zoom widths (v12): index by 1-based page (slot 0 unused).
    pub pdf_zoom: [f32; 4],
}

pub const EXTENSIONS: [&str; 6] = ["Same as input", "mp4", "mkv", "webm", "mp3", "gif"];
pub const VIDEO_CODECS_SEL: [&str; 6] = ["default", "h264", "hevc", "vp9", "av1", "mpeg4"];
pub const RESOLUTIONS_SEL: [&str; 6] = ["default", "480p", "720p", "1080p", "2k", "4k"];
// v43 item 1: remaining dropdown selects (mirror v42 pattern).
pub const HDR_SEL: [&str; 3] = ["keep", "boost", "remove"];
pub const SPEED_SEL: [&str; 4] = ["default", "0.5", "1.5", "2"];
pub const FPS_SEL: [&str; 4] = ["default", "24", "30", "60"];
pub const AUDIO_CODECS_SEL: [&str; 9] = ["default", "aac", "mp3", "opus", "vorbis", "ac3", "alac", "flac", "pcm"];
pub const AUDIO_BITRATES_SEL: [&str; 8] = ["default", "64", "96", "128", "160", "192", "256", "320"];
pub const CHANNELS_SEL: [&str; 4] = ["default", "mono-mix", "mono-left", "mono-right"];
pub const CHOICES: [&str; 4] = ["Same format as input", "mp4", "webm", "mp3"];
pub const PRESETS: [&str; 3] = ["Standard", "Small (chat apps)", "High quality"];

impl AppView {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        single_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    ) -> Self {
        let text_input = cx.new(|cx| InputState::new(window, cx).default_value(""));
        let slider = cx.new(|_| SliderState::new());
        let quality_slider = cx.new(|_| SliderState::new().default_value(50.0));
        let extension_select = cx.new(|cx| {
            SelectState::new(
                EXTENSIONS.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let codec_select = cx.new(|cx| {
            SelectState::new(
                VIDEO_CODECS_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let resolution_select = cx.new(|cx| {
            SelectState::new(
                RESOLUTIONS_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let hdr_select = cx.new(|cx| {
            SelectState::new(
                HDR_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let speed_select = cx.new(|cx| {
            SelectState::new(
                SPEED_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let fps_select = cx.new(|cx| {
            SelectState::new(
                FPS_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let audio_codec_select = cx.new(|cx| {
            SelectState::new(
                AUDIO_CODECS_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let audio_bitrate_select = cx.new(|cx| {
            SelectState::new(
                AUDIO_BITRATES_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let channels_select = cx.new(|cx| {
            SelectState::new(
                CHANNELS_SEL.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let choice_select = cx.new(|cx| {
            SelectState::new(
                CHOICES.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let table_state = cx.new(|cx| {
            TableState::new(
                components::BatchTableDelegate::default(),
                window,
                cx,
            )
        });
        let combo_state = cx.new(|cx| {
            ComboboxState::new(
                CHOICES.iter().map(|s| s.to_string()).collect::<Vec<String>>(),
                vec![IndexPath::new(0)],
                window,
                cx,
            )
        });
        let calendar_state = cx.new(|cx| CalendarState::new(window, cx));
        let time_state = cx.new(|cx| TimeFieldState::new(window, cx));
        let textarea_state = cx.new(|cx| TextareaState::new(window, cx));
        let number_state = cx.new(|cx| InputState::new(window, cx).default_value("42"));
        let app_menu_bar = AppMenuBar::new(cx);
        let editor_state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .default_value("fn main() {\n    println!(\"gpui editor\");\n}");
            // v14: Rust syntax highlighter + cursor at document start so
            // the first paint shows line 1 (default cursor sat at EOF,
            // scrolling line 1 above the editor viewport).
            state.set_highlighter("rust", cx);
            state.set_selected_range(0..0, cx);
            state
        });
        let date_state = cx.new(|cx| DatePickerState::new(window, cx));
        let color_state = cx.new(|cx| ColorPickerState::new(window, cx));
        // Background bridge probe (v8): never block the UI thread on
        // the socket; result arrives over mpsc and is polled in render.
        let (bridge_tx, bridge_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = bridge_tx.send(bridge::probe_and_fetch());
            // v41: this thread spawned the backend via
            // ensure_backend; PR_SET_PDEATHSIG ties the backend
            // to THIS thread, so park forever instead of letting
            // thread exit SIGTERM it right after the probe.
            loop {
                std::thread::park();
            }
        });
        Self {
            adapter: DummyAdapter::new(),
            backend_status: "probing backend bridge…".into(),
            bridge_rx: Some(bridge_rx),
            bridge_op_rx: None,
            prep_phase: String::new(),
            prep_message: String::new(),
            prep_progress: 0.0,
            prep_ready: false,
            prep_known: false,
            settings_write_status: String::new(),
            settings_read_status: String::new(),
            settings_dirty: false,
            settings_write_at: None,
            bridge_history_rows: None,
            bridge_queue_rows: None,
            screen: Screen::Main,
            switch_on: true,
            check_on: false,
            text_input,
            slider,
            choice_idx: 0,
            radio_idx: 0,
            table_state,
            combo_state,
            date_state,
            color_state,
            stepper_idx: 1,
            calendar_state,
            pagination_page: 2,
            time_state,
            textarea_state,
            number_state,
            app_menu_bar,
            anim_count: 0,
            unit_mb: true,
            glide_on: false,
            boundary_tripped: false,
            toggle_open: true,
            pop_count: 0,
            compare_x: 0.5,
            iv_zoom_w: 320.0,
            iv_x: 0.0,
            iv_y: 0.0,
            iv_last: None,
            editor_state,
            office_status: String::new(),
            office_img_path: None,
            office_paras: Vec::new(),
            about_update_status: String::new(),
            window_last: None,
            window_saved: None,
            window_dirty_since: None,
            autostart_on: crate::bridge::autostart_enabled(),
            sliding_idx: 0,
            sliding_from: 0.0,
            sliding_seq: 0,
            glide_from: 0.0,
            glide_seq: 0,
            anim_from: 0.0,
            anim_tween_seq: 0,
            anim_label_idx: 0,
            al_from: 0.0,
            al_seq: 0,
            unit_from: 0.0,
            unit_seq: 0,
            code_copied: false,
            ss_handle: gpui_kit::ScrollHandle::new(),
            snap_on: false,
            audio_ring: std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            audio_out_stream: None,
            stream_buf_tx: None,
            timeline_focus: cx.focus_handle(),
            stream_buf_returned: 0,
            single_proc: false,
            wv_zoom: 1.0,
            wv_off: 0.0,
            wv_last: None,
            layout_collapsed: false,
            dashed_active: false,
            dashed_flow: false,
            choice_select,
            extension_select,
            codec_select,
            resolution_select,
            codec_select_prev: "default".into(),
            resolution_select_prev: "default".into(),
            hdr_select,
            speed_select,
            fps_select,
            audio_codec_select,
            audio_bitrate_select,
            channels_select,
            hdr_select_prev: "keep".into(),
            speed_select_prev: "default".into(),
            fps_select_prev: "default".into(),
            audio_codec_select_prev: "default".into(),
            audio_bitrate_select_prev: "default".into(),
            channels_select_prev: "default".into(),
            progress: 35.0,
            files: vec![
                DummyFile { name: "clip.mp4".into(), kind: "video".into(), size: "42.0 MB".into(), checked: true, path: String::new(), detail: String::new(), thumb_path: String::new(), probe_json: String::new() },
                DummyFile { name: "portrait.mp4".into(), kind: "video".into(), size: "18.5 MB".into(), checked: true, path: String::new(), detail: String::new(), thumb_path: String::new(), probe_json: String::new() },
                DummyFile { name: "photo.jpg".into(), kind: "image".into(), size: "6.2 MB".into(), checked: false, path: String::new(), detail: String::new(), thumb_path: String::new(), probe_json: String::new() },
                DummyFile { name: "song.mp3".into(), kind: "audio".into(), size: "3.1 MB".into(), checked: false, path: String::new(), detail: String::new(), thumb_path: String::new(), probe_json: String::new() },
                DummyFile { name: "report.pdf".into(), kind: "document".into(), size: "1.4 MB".into(), checked: false, path: String::new(), detail: String::new(), thumb_path: String::new(), probe_json: String::new() },
            ],
            selected_file: Some(0),
            extension_idx: 0,
            quality_slider,
            compress: CompressState::Idle,
            hw_accel: true,
            completion_sound: true,
            preserve_folders: true,
            skip_larger: true,
            replace_original: false,
            copy_output_clipboard: false,
            copy_batch_clipboard: false,
            show_menu_bar_icon: false,
            watch_clipboard: false,
            enable_waveforms: true,
            auto_compress: false,
            retry_target_size_cpu: false,
            enable_video_previews: false,
            prevent_sleep: false,
            keep_screen_on: false,
            open_menu_bar_only: false,
            preset_idx: 0,
            bridge_presets: Vec::new(),
            selected_preset_id: None,
            selected_preset_media: None,
            selected_preset_label: String::new(),
            settings_scroll: gpui_kit::ScrollHandle::new(),
            batch_scroll: gpui_kit::ScrollHandle::new(),
            batch_left_scroll: gpui_kit::ScrollHandle::new(),
            settings_page: 0,
            settings_preset_tab: 0,
            save_location: String::new(),
            save_folder_str: String::new(),
            cfg_template: String::new(),
            template_input: cx.new(|cx| InputState::new(window, cx).default_value("")),
            hist_input: cx.new(|cx| InputState::new(window, cx).default_value("")),
            history_entries: Vec::new(),
            hist_loaded: false,
            watch_folders_list: Vec::new(),
            preset_detail: String::new(),
            accent_idx: 0,
            theme_idx: 0,
            cfg_cpu_cores: 0,
            batch_filter: 0,
            batch_acc: 1,
            single_open: false,
            completed: false,
            completed_single: false,
            compare_on: false,
            info_open: false,
            info_tab: 0,
            just_removed: false,
            cfg_lossless: false,
            cfg_trim_on: false,
            trim_start: 0.0,
            trim_end: 0.0,
            trim_drag: None,
            trim_last: None,
            feat_codec: false,
            feat_hdr: false,
            feat_res: false,
            feat_speed: false,
            feat_fps: false,
            feat_acodec: false,
            feat_abitrate: false,
            feat_channels: false,
            cfg_channels: "default".into(),
            cfg_tab: 0,
            cfg_quality: 50.0,
            cfg_target: false,
            cfg_target_mb: 5.0,
            cfg_codec: "default".into(),
            cfg_resolution: "default".into(),
            cfg_fps: "default".into(),
            cfg_hdr: "keep".into(),
            cfg_audio_codec: "default".into(),
            cfg_audio_bitrate: "default".into(),
            cfg_volume: 100,
            cfg_tracks: None,
            cfg_speed: "default".into(),
            cfg_metadata: "strip".into(),
            cfg_clips: "none".into(),
            cfg_clips_count: 2,
            cfg_clips_seconds: 5.0,
            lang_idx: 0,
            pdf_dpi: 150,
            pdf_grayscale: false,
            pdf_modify: false,
            pdf_hayro_page: 0,
            pdf_hayro_pending: 0,
            cfg_subs_preserve: false,
            cfg_thumbnail: false,
            cfg_base: None,
            cfg_validated: false,
            cfg_status: String::new(),
            tf_open: false,
            tf_rotate: 0,
            tf_fliph: false,
            tf_flipv: false,
            tf_crop_idx: 0,
            tf_rect: (0.1, 0.1, 0.8, 0.8),
            tf_full: false,
            tf_drag_mode: 0,
            tf_straighten: 0.0,
            straighten_slider: cx.new(|_| {
                SliderState::new()
                    .min(-45.0)
                    .max(45.0)
                    .step(1.0)
                    .default_value(0.0)
            }),
            tf_drag: None,
            tf_preview_path: String::new(),
            tf_status: String::new(),
            last_outputs: Vec::new(),
            save_status: String::new(),
            import_status: String::new(),
            portal_pick_dirs: false,
            portal_pending: false,
            portal_timeout_rx: None,
            portal_result_rx: None,
            single_rx,
            single_focus_pending: false,
            argv_import_pending: crate::bridge::argv_import_paths(),
            compress_status: String::new(),
            compress_progress_rx: None,
            compress_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            queue_op_rx: None,
            queue_paused: false,
            queue_action_status: String::new(),
            show_tray_queue: false,
            tray_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            playhead: 0.25,
            selected_block: 0,
            block_starts: [0.0, 12.0, 35.0, 5.0, 55.0],
            block_lens: timeline::BLOCK_LENS,
            block_drag: None,
            block_resize: None,
            block_resize_orig: (0.0, 0.0),
            block_grab_offset: 0.0,
            video_frames: (0..3)
                .map(|i| std::path::PathBuf::from(format!("/tmp/opencode/vf/frame{i}.png")))
                .filter(|p| p.exists())
                .collect(),
            stream_frame: None,
            stream_playing: false,
            stream_started: false,
            stream_timer_started: false,
            stream_decoded: 0,
            stream_fps: 0.0,
            stream_displayed: 0,
            stream_audio_secs: 0.0,
            stream_drift_ms: 0.0,
            stream_drift_min: 0.0,
            stream_drift_max: 0.0,
            stream_audio_chunks: 0,
            stream_out_secs: 0.0,
            stream_out_epoch: 0.0,
            stream_queue: std::collections::VecDeque::new(),
            stream_queue_max: 0,
            stream_last_push_pts: 0.0,
            stream_out_epoch_pending: false,
            pdf_focus: cx.focus_handle(),
            stream_pts: 0.0,
            stream_held: 0,
            stream_dropped: 0,
            stream_blank: 0,
            stream_last_present: None,
            stream_error: None,
            stream_rx: None,
            stream_ctrl: None,
            pdf_hayro_path: None,
            pdf_hayro_auto: false,
            pdf_show_gs: false,
            pdf_status: "hayro: not rendered yet (press the button; needs the real app running)".into(),
            pdf_page: 1,
            pdf_zoom: [360.0; 4],
        }
    }

    /// Apply backend domain-settings values to the dummy switch
    /// state (v11 settings read). Keys are camelCase DomainSettings
    /// fields; saveLargerOutputs inverts our skip-larger switch.
    pub fn apply_domain_settings(&mut self, v: &serde_json::Value) {
        let b = |k: &str| v.get(k).and_then(|x| x.as_bool());
        if let Some(x) = b("useHardwareAcceleration") {
            self.hw_accel = x;
        }
        if let Some(x) = b("playCompletionSound") {
            self.completion_sound = x;
        }
        if let Some(x) = b("preserveFolderStructure") {
            self.preserve_folders = x;
        }
        if let Some(x) = b("saveLargerOutputs") {
            self.skip_larger = !x;
        }
        if let Some(x) = b("replaceOriginalFiles") {
            self.replace_original = x;
        }
        // v29 item 3: remaining DomainSettings switches.
        if let Some(x) = b("copyOutputToClipboard") {
            self.copy_output_clipboard = x;
        }
        if let Some(x) = b("copyBatchOutputToClipboard") {
            self.copy_batch_clipboard = x;
        }
        if let Some(x) = b("showMenuBarIcon") {
            self.show_menu_bar_icon = x;
        }
        if let Some(x) = b("watchClipboard") {
            self.watch_clipboard = x;
        }
        if let Some(x) = b("enableAudioWaveforms") {
            self.enable_waveforms = x;
        }
        if let Some(x) = b("autoCompress") {
            self.auto_compress = x;
        }
        if let Some(x) = b("retryTargetSizeOnCpu") {
            self.retry_target_size_cpu = x;
        }
        if let Some(x) = b("enableVideoPreviews") {
            self.enable_video_previews = x;
        }
        if let Some(x) = b("preventSleepWhileCompressing") {
            self.prevent_sleep = x;
        }
        if let Some(x) = b("keepScreenOnWhileCompressing") {
            self.keep_screen_on = x;
        }
        if let Some(x) = b("openInMenuBarOnly") {
            self.open_menu_bar_only = x;
        }
        if let Some(x) = v.get("saveLocation").and_then(|s| s.as_str()) {
            self.save_location = x.to_string();
        }
        if let Some(x) = v.get("saveFolder").and_then(|s| s.as_str()) {
            self.save_folder_str = x.to_string();
        }
        if let Some(x) = v.get("outputFileNameTemplate").and_then(|s| s.as_str()) {
            self.cfg_template = x.to_string();
        }
        if let Some(a) = v.get("watchedFolders").and_then(|a| a.as_array()) {
            self.watch_folders_list = a.clone();
        }
    }

    /// Typed domain-settings apply (v12 full read): all five
    /// Settings-screen switches from the typed mirror struct.
    pub fn apply_domain_typed(&mut self, d: &bridge::BridgeDomainSettings) {
        self.hw_accel = d.use_hardware_acceleration;
        self.completion_sound = d.play_completion_sound;
        self.preserve_folders = d.preserve_folder_structure;
        self.skip_larger = !d.save_larger_outputs;
        self.replace_original = d.replace_original_files;
        self.copy_output_clipboard = d.copy_output_to_clipboard;
        self.copy_batch_clipboard = d.copy_batch_output_to_clipboard;
        self.show_menu_bar_icon = d.show_menu_bar_icon;
        self.watch_clipboard = d.watch_clipboard;
        self.enable_waveforms = d.enable_audio_waveforms;
        self.auto_compress = d.auto_compress;
        self.retry_target_size_cpu = d.retry_target_size_on_cpu;
        self.enable_video_previews = d.enable_video_previews;
        self.prevent_sleep = d.prevent_sleep_while_compressing;
        self.keep_screen_on = d.keep_screen_on_while_compressing;
        self.open_menu_bar_only = d.open_in_menu_bar_only;
        if !d.save_location.is_empty() {
            self.save_location = d.save_location.clone();
        }
        if let Some(sf) = &d.save_folder {
            self.save_folder_str = sf.clone();
        }
        if !d.output_file_name_template.is_empty() {
            self.cfg_template = d.output_file_name_template.clone();
        }
        self.watch_folders_list = d.watched_folders.clone();
    }

    /// Mark settings dirty for debounced write-back (v12).
    pub fn queue_settings_write(&mut self) {
        self.settings_dirty = true;
        self.settings_write_at = Some(std::time::Instant::now());
    }

    /// Full switch-state patch for updateSettingsConfig (v29: all
    /// 16 DomainSettings switches the spike exposes).
    pub fn settings_patch(&self) -> serde_json::Value {
        let patch = serde_json::json!({
            "playCompletionSound": self.completion_sound,
            "useHardwareAcceleration": self.hw_accel,
            "preserveFolderStructure": self.preserve_folders,
            "saveLargerOutputs": !self.skip_larger,
            "replaceOriginalFiles": self.replace_original,
            "copyOutputToClipboard": self.copy_output_clipboard,
            "copyBatchOutputToClipboard": self.copy_batch_clipboard,
            "showMenuBarIcon": self.show_menu_bar_icon,
            "watchClipboard": self.watch_clipboard,
            "enableAudioWaveforms": self.enable_waveforms,
            "autoCompress": self.auto_compress,
            "retryTargetSizeOnCpu": self.retry_target_size_cpu,
            // Preview stays OFF in the spike (directive: Mac-first check) —
            // never written true regardless of local switch state.
            "enableVideoPreviews": false,
            "preventSleepWhileCompressing": self.prevent_sleep,
            "keepScreenOnWhileCompressing": self.keep_screen_on,
            "openInMenuBarOnly": self.open_menu_bar_only,
        });
        // Conditional keys: only sent once a backend read populated them,
        // so a pre-read debounced write cannot clear them.
        let mut patch = patch;
        if !self.save_location.is_empty() {
            patch["saveLocation"] = serde_json::Value::String(self.save_location.clone());
        }
        if !self.cfg_template.is_empty() {
            patch["outputFileNameTemplate"] =
                serde_json::Value::String(self.cfg_template.clone());
        }
        patch
    }

    /// Reset per-file config to (v32) preset defaults; the reset
    /// icon in Output Settings calls this.
    pub fn reset_cfg(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cfg_quality = 50.0;
        self.cfg_target = false;
        self.cfg_target_mb = 5.0;
        self.cfg_codec = "default".into();
        self.cfg_resolution = "default".into();
        self.cfg_fps = "default".into();
        self.cfg_hdr = "keep".into();
        self.cfg_audio_codec = "default".into();
        self.cfg_audio_bitrate = "default".into();
        self.cfg_volume = 100;
        self.cfg_tracks = None;
        self.cfg_speed = "default".into();
        self.cfg_metadata = "strip".into();
        self.cfg_clips = "none".into();
        self.cfg_channels = "default".into();
        self.cfg_lossless = false;
        self.cfg_trim_on = false;
        self.cfg_subs_preserve = false;
        self.cfg_thumbnail = false;
        self.feat_codec = false;
        self.feat_hdr = false;
        self.feat_res = false;
        self.feat_speed = false;
        self.feat_fps = false;
        self.feat_acodec = false;
        self.feat_abitrate = false;
        self.feat_channels = false;
        self.tf_rotate = 0;
        self.tf_fliph = false;
        self.tf_flipv = false;
        self.tf_crop_idx = 0;
        self.tf_rect = (0.1, 0.1, 0.8, 0.8);
        self.tf_preview_path = String::new();
        self.cfg_validated = false;
        self.cfg_status = "config reset to preset defaults".into();
        // v43 fix: also move the Select displays (and prev trackers,
        // and the quality slider) back to defaults, so the visible
        // dropdowns match the reset cfg.
        let resets: [(Entity<SelectState<Vec<String>>>, &str, &mut String); 8] = [
            (self.codec_select.clone(), "default", &mut self.codec_select_prev),
            (self.resolution_select.clone(), "default", &mut self.resolution_select_prev),
            (self.hdr_select.clone(), "keep", &mut self.hdr_select_prev),
            (self.speed_select.clone(), "default", &mut self.speed_select_prev),
            (self.fps_select.clone(), "default", &mut self.fps_select_prev),
            (self.audio_codec_select.clone(), "default", &mut self.audio_codec_select_prev),
            (self.audio_bitrate_select.clone(), "default", &mut self.audio_bitrate_select_prev),
            (self.channels_select.clone(), "default", &mut self.channels_select_prev),
        ];
        for (entity, default, prev) in resets {
            *prev = default.to_string();
            let value = default.to_string();
            entity.update(cx, |s, cx| {
                s.set_selected_value(&value, window, cx);
            });
        }
        self.quality_slider.update(cx, |s, cx| {
            s.set_value(
                gpui_kit::component::slider::SliderValue::Single(50.0),
                window,
                cx,
            );
        });
    }

    /// Fold per-file config UI state (v30 item 2) into the fetched
    /// base preset contract for the selected file's media type.
    /// Returns {} when nothing validated — the job then uses
    /// preset defaults exactly as before.
    pub fn job_contracts(&self) -> serde_json::Value {
        self.build_contract(false)
    }

    /// force=true builds regardless of validation state (used by
    /// the Validate/Apply buttons); false gates on cfg_validated.
    pub fn build_contract(&self, force: bool) -> serde_json::Value {
        let (Some(base), true) = (&self.cfg_base, force || self.cfg_validated) else {
            return serde_json::json!({});
        };
        let kind = self
            .files
            .get(self.selected_file.unwrap_or(0))
            .map(|f| f.kind.clone())
            .unwrap_or_else(|| "video".into());
        let mut c = base.clone();
        let Some(settings) = c.get_mut("settings").and_then(|s| s.as_object_mut()) else {
            return serde_json::json!({});
        };
        // format (extension select: idx 0 = same as input -> null)
        let fmt = if self.extension_idx == 0 {
            serde_json::Value::Null
        } else {
            serde_json::Value::String(EXTENSIONS[self.extension_idx].to_string())
        };
        settings.insert("format".into(), fmt);
        // compression mode (lossless forces quality 100 — v32:
        // the contract has no lossless key; logged in UI)
        let comp = if self.cfg_lossless {
            serde_json::json!({ "mode": "quality", "quality": 100 })
        } else if self.cfg_target {
            serde_json::json!({ "mode": "targetSize", "targetSizeMB": self.cfg_target_mb })
        } else {
            serde_json::json!({ "mode": "quality", "quality": self.cfg_quality })
        };
        settings.insert("compression".into(), comp);
        // video.* (present on video contracts; harmless elsewhere —
        // validator would flag unknown keys, so gate by kind)
        if kind == "video" {
            let v = settings
                .entry("video")
                .or_insert_with(|| serde_json::json!({}));
            if let Some(vo) = v.as_object_mut() {
                let null_or = |s: &str| {
                    if s == "default" {
                        serde_json::Value::Null
                    } else {
                        serde_json::Value::String(s.to_string())
                    }
                };
                vo.insert(
                    "codec".into(),
                    if self.feat_codec {
                        null_or(&self.cfg_codec)
                    } else {
                        serde_json::Value::Null
                    },
                );
                vo.insert(
                    "resolution".into(),
                    if self.feat_res {
                        null_or(&self.cfg_resolution)
                    } else {
                        serde_json::Value::Null
                    },
                );
                vo.insert(
                    "fps".into(),
                    if self.feat_fps {
                        self.cfg_fps
                            .parse::<i64>()
                            .map(serde_json::Value::from)
                            .unwrap_or(serde_json::Value::Null)
                    } else {
                        serde_json::Value::Null
                    },
                );
                let hdr = match self.cfg_hdr.as_str() {
                    _ if !self.feat_hdr => serde_json::Value::Null,
                    "boost" => serde_json::json!({ "mode": "boost", "intensity": 2 }),
                    "remove" => serde_json::json!({ "mode": "remove" }),
                    _ => serde_json::Value::Null,
                };
                vo.insert("hdr".into(), hdr);
                // transform (item 3): only when touched
                if self.tf_rotate != 0 || self.tf_fliph || self.tf_flipv || self.tf_crop_idx != 0 {
                    const CROPS: [&str; 11] = [
                        "", "1:1", "16:9", "9:16", "4:3", "3:4", "4:5", "5:4", "3:2",
                        "2:3", "21:9",
                    ];
                    let crop = CROPS[self.tf_crop_idx % CROPS.len()];
                    vo.insert(
                        "transform".into(),
                        serde_json::json!({
                            "rotate": self.tf_rotate,
                            "flipHorizontal": self.tf_fliph,
                            "flipVertical": self.tf_flipv,
                            "crop": if crop.is_empty() {
                                serde_json::Value::Null
                            } else {
                                serde_json::Value::String(crop.to_string())
                            },
                        }),
                    );
                }
                // custom thumbnail (one-shot contract key)
                let thumb = if self.cfg_thumbnail {
                    self.files
                        .get(self.selected_file.unwrap_or(0))
                        .map(|f| f.thumb_path.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                vo.insert(
                    "thumbnail".into(),
                    if thumb.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::Value::String(thumb)
                    },
                );
            }
        }
        if kind == "image" {
            // image transform lives under settings.image.transform
            if self.tf_rotate != 0 || self.tf_fliph || self.tf_flipv || self.tf_crop_idx != 0 {
                const CROPS: [&str; 11] = [
                    "", "1:1", "16:9", "9:16", "4:3", "3:4", "4:5", "5:4", "3:2", "2:3",
                    "21:9",
                ];
                let crop = CROPS[self.tf_crop_idx % CROPS.len()];
                let im = settings
                    .entry("image")
                    .or_insert_with(|| serde_json::json!({}));
                if let Some(io) = im.as_object_mut() {
                    io.insert(
                        "transform".into(),
                        serde_json::json!({
                            "rotate": self.tf_rotate,
                            "flipHorizontal": self.tf_fliph,
                            "flipVertical": self.tf_flipv,
                            "crop": if crop.is_empty() {
                                serde_json::Value::Null
                            } else {
                                serde_json::Value::String(crop.to_string())
                            },
                        }),
                    );
                }
            }
        }
        // audio.*
        if let Some(ao) = settings.get_mut("audio").and_then(|a| a.as_object_mut()) {
            let null_or = |s: &str| {
                if s == "default" {
                    serde_json::Value::Null
                } else {
                    serde_json::Value::String(s.to_string())
                }
            };
            ao.insert(
                "codec".into(),
                if self.feat_acodec {
                    null_or(&self.cfg_audio_codec)
                } else {
                    serde_json::Value::Null
                },
            );
            ao.insert(
                "bitrateKbps".into(),
                if self.feat_abitrate {
                    self.cfg_audio_bitrate
                        .parse::<i64>()
                        .map(serde_json::Value::from)
                        .unwrap_or(serde_json::Value::Null)
                } else {
                    serde_json::Value::Null
                },
            );
            let channels = if self.feat_channels {
                match self.cfg_channels.as_str() {
                    "mono-mix" => serde_json::json!({ "layout": "mono", "source": "mix" }),
                    "mono-left" => serde_json::json!({ "layout": "mono", "source": "left" }),
                    "mono-right" => serde_json::json!({ "layout": "mono", "source": "right" }),
                    _ => serde_json::Value::Null,
                }
            } else {
                serde_json::Value::Null
            };
            ao.insert("channels".into(), channels);
            ao.insert(
                "volumePercent".into(),
                serde_json::Value::from(self.cfg_volume),
            );
            // v43 item 3c: selectedAudioTracks is NOT a preset-
            // contract field (validator: Unknown field) — it rides
            // the job as CliJob.selectedAudioTracks instead (see
            // screens.rs job assembly).
        }
        // speed / metadata / clips / subtitles
        settings.insert(
            "speed".into(),
            if self.feat_speed {
                self.cfg_speed
                    .parse::<f64>()
                    .map(|x| serde_json::json!(x))
                    .unwrap_or(serde_json::Value::Null)
            } else {
                serde_json::Value::Null
            },
        );
        settings.insert(
            "metadata".into(),
            serde_json::json!({ "mode": self.cfg_metadata }),
        );
        let clips = match self.cfg_clips.as_str() {
            "count" => serde_json::json!({ "mode": "count", "count": self.cfg_clips_count.max(2) }),
            "duration" => {
                serde_json::json!({ "mode": "duration", "seconds": self.cfg_clips_seconds.max(1.0) })
            }
            _ => serde_json::Value::Null,
        };
        settings.insert("clips".into(), clips);
        settings.insert(
            "subtitles".into(),
            serde_json::json!({
                "preserveExisting": self.cfg_subs_preserve,
                "tracks": [],
            }),
        );
        serde_json::json!({ kind: c })
    }

    fn screen_tabs(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = TabBar::new("screen-tabs")
            .selected_index(self.screen.index())
            .on_click(cx.listener(|this, ix: &usize, _window, cx| {
                if let Some(s) = Screen::all().get(*ix) {
                    this.screen = *s;
                    cx.notify();
                }
            }));
        for s in Screen::all() {
            bar = bar.child(Tab::new().label(s.label()));
        }
        bar
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // v47 single-instance: raise/focus when a second launch
        // forwarded its argv (Window::activate_window exists).
        if self.single_focus_pending {
            self.single_focus_pending = false;
            window.activate_window();
        }
        // v19: kill streaming ffmpeg children on window close so
        // quitting never orphans them (PDEATHSIG is the backstop).
        window.on_window_should_close(cx, |window, cx| {
            eprintln!("lifecycle: on_window_should_close fired");
            // Freshest bounds into the static mirror first, then
            // the shared once-only cleanup (v55: kill + reap +
            // save), quit, and arm the exit backstop.
            crate::bridge::store_last_bounds(saved_from_window_bounds(
                window.window_bounds(),
            ));
            run_close_cleanup("should_close");
            cx.quit();
            schedule_exit_backstop();
            true
        });
        // v52 window-state debounce poll: track bounds changes in
        // render (settings-flush pattern); persist 600ms after the
        // last change so drags/resizes coalesce into one write.
        {
            let cur = saved_from_window_bounds(window.window_bounds());
            if self.window_last.as_ref() != Some(&cur) {
                // v55: mirror for off-loop cleanup paths.
                crate::bridge::store_last_bounds(cur.clone());
                self.window_last = Some(cur.clone());
                self.window_dirty_since = Some(std::time::Instant::now());
            }
            if let Some(since) = self.window_dirty_since {
                if since.elapsed() >= std::time::Duration::from_millis(600)
                    && self.window_saved.as_ref() != Some(&cur)
                {
                    let _ = crate::bridge::save_window_state(&cur);
                    self.window_saved = Some(cur);
                    self.window_dirty_since = None;
                }
            }
        }
        // v25 frame-driven presentation: while playing, poll the
        // stream here and request the next animation frame (vsync)
        // to sustain redraws. request_animation_frame docs
        // (window.rs) call out video players for exactly this.
        if self.stream_playing {
            let _ = self.poll_stream();
            window.request_animation_frame();
        }
        // Live compress progress drain (v29 item 2): while a compress
        // op runs, keep frames coming so progress text/bar update
        // live; drain all queued status strings each render.
        if self.compress == CompressState::Running {
            window.request_animation_frame();
        }
        // v44: keep frames coming while tools prepare so the
        // preparation panel progress tracks the hello payload.
        if self.prep_known && !self.prep_ready {
            window.request_animation_frame();
        }
        if let Some(rx) = &self.compress_progress_rx {
            let mut dirty = false;
            while let Ok(msg) = rx.try_recv() {
                dirty = true;
                if let Some(pct) = msg.strip_prefix("pct:") {
                    if let Ok(p) = pct.parse::<f32>() {
                        self.progress = p;
                        self.compress_status =
                            format!("live compress progress {p:.0}% via bridge");
                    }
                } else if let Some(job) = msg.strip_prefix("job:") {
                    self.compress_status = format!("live compress {job} via bridge");
                } else if let Some(st) = msg.strip_prefix("file:") {
                    self.compress_status = format!("live compress file {st} via bridge");
                } else {
                    self.compress_status = msg.clone();
                }
            }
            if dirty {
                cx.notify();
            }
        }
        // Poll the background bridge probe (once): apply rows/status.
        let arrived = self
            .bridge_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(data) = arrived {
            self.backend_status = data.status.clone();
            if data.live {
                self.bridge_history_rows = Some(data.history_rows);
                self.bridge_queue_rows = Some(data.queue_rows);
                if !data.presets.is_empty() {
                    self.bridge_presets = data.presets.clone();
                }
                if let Some(p) = data.queue_paused {
                    self.queue_paused = p;
                }
                if let Some(dt) = &data.domain_typed {
                    self.apply_domain_typed(dt);
                    self.settings_read_status =
                        "live values from backend (typed getSettingsConfig)".into();
                } else if let Some(ds) = &data.domain_settings {
                    self.apply_domain_settings(ds);
                    self.settings_read_status =
                        "live values from backend (getSettingsConfig)".into();
                }
            }
            self.bridge_rx = None;
            cx.notify();
        }
        // Poll a finished background bridge write op (v10).
        let op_done = self
            .bridge_op_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(op) = op_done {
            self.bridge_op_rx = None;
            use bridge::BridgeOpKind;
            match (op.kind, op.outcome) {
                (BridgeOpKind::QueuePause, Ok(v)) => {
                    if let Some(p) = v.get("paused").and_then(serde_json::Value::as_bool) {
                        self.queue_paused = p;
                    }
                    self.queue_action_status = "bridge queue pause/resume ok".into();
                }
                (BridgeOpKind::QueuePause, Err(e)) => {
                    self.queue_action_status = format!("bridge queue action failed: {e}");
                }
                (BridgeOpKind::QueueClear, Ok(_)) => {
                    self.queue_action_status = "bridge queue clear ok".into();
                }
                (BridgeOpKind::QueueClear, Err(e)) => {
                    self.queue_action_status = format!("bridge queue clear failed: {e}");
                }
                (BridgeOpKind::SettingsSound, Ok(v)) => {
                    let keys = v
                        .get("updatedKeys")
                        .and_then(serde_json::Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .unwrap_or_default();
                    self.settings_write_status =
                        format!("bridge settings write ok (updated: {keys})");
                }
                (BridgeOpKind::SettingsSound, Err(e)) => {
                    self.settings_write_status =
                        format!("bridge settings write unavailable: {e} — dummy fallback");
                }
                (BridgeOpKind::SettingsRead, Ok(v)) => {
                    self.apply_domain_settings(&v);
                    self.settings_read_status = "live values refreshed via bridge".into();
                }
                (BridgeOpKind::SettingsRead, Err(e)) => {
                    self.settings_read_status =
                        format!("settings read unavailable: {e} — dummy fallback");
                }
                (BridgeOpKind::SettingsWriteAll, Ok(v)) => {
                    let keys = v
                        .get("updatedKeys")
                        .and_then(serde_json::Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .unwrap_or_default();
                    self.settings_write_status =
                        format!("bridge settings write ok (updated: {keys})");
                }
                (BridgeOpKind::SettingsWriteAll, Err(e)) => {
                    self.settings_write_status =
                        format!("bridge settings write unavailable: {e} — dummy fallback");
                }
                (BridgeOpKind::PdfHayro, Ok(v)) => {
                    self.pdf_hayro_page = self.pdf_hayro_pending;
                    if let Some(p) = v.get("path").and_then(serde_json::Value::as_str) {
                        self.pdf_hayro_path = Some(std::path::PathBuf::from(p));
                        self.pdf_status = format!("hayro rendered: {p}");
                    }
                }
                (BridgeOpKind::PdfHayro, Err(e)) => {
                    self.pdf_status = format!("hayro unavailable: {e}");
                }
                (BridgeOpKind::OfficeConvert, Ok(v)) => {
                    if let Some(p) = v.get("path").and_then(serde_json::Value::as_str) {
                        self.office_img_path = Some(std::path::PathBuf::from(p));
                    }
                    let pdf = v
                        .get("pdf")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("?");
                    self.office_status = format!(
                        "spike converter: LibreOffice headless DOCX->PDF ({pdf}) -> backend hayro page 1"
                    );
                }
                (BridgeOpKind::OfficeConvert, Err(e)) => {
                    self.office_status = format!("office convert unavailable: {e}");
                }
                (BridgeOpKind::UpdateCheck, Ok(v)) => {
                    let u = v.get("update");
                    let cur = u
                        .and_then(|u| u.get("currentVersion"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("?");
                    let avail = u
                        .and_then(|u| u.get("isUpdateAvailable"))
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    self.about_update_status = if avail {
                        let latest = u
                            .and_then(|u| u.get("latestVersion"))
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("?");
                        format!("Update available: {cur} -> {latest} (checked via bridge)")
                    } else {
                        format!("Up to date: {cur} is the latest version (checked via bridge)")
                    };
                }
                (BridgeOpKind::UpdateCheck, Err(e)) => {
                    self.about_update_status = format!("Update check failed: {e}");
                }
                (BridgeOpKind::PrepPoll, Ok(v)) => {
                    self.prep_known = true;
                    self.prep_ready =
                        v.get("ready").and_then(serde_json::Value::as_bool).unwrap_or(false);
                    self.prep_phase = v
                        .get("phase")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("checking")
                        .to_string();
                    self.prep_progress =
                        v.get("progress").and_then(serde_json::Value::as_f64).unwrap_or(0.0)
                            as f32;
                    let msg = v.get("message").and_then(serde_json::Value::as_str).unwrap_or("");
                    let err = v.get("error").and_then(serde_json::Value::as_str).unwrap_or("");
                    self.prep_message = if err.is_empty() {
                        msg.to_string()
                    } else {
                        format!("{msg} — {err}")
                    };
                }
                (BridgeOpKind::PrepPoll, Err(_)) => {
                    // Backend not answering yet; respawn below keeps
                    // polling until the lifecycle probe spawns it.
                }
                (BridgeOpKind::CompressFile, Ok(v)) => {
                    self.compress_progress_rx = None;
                    let files = v
                        .get("files")
                        .and_then(serde_json::Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    // v30 item 4: track outputs for the save-flow UI.
                    self.last_outputs = files
                        .iter()
                        .map(|it| {
                            let saved_path = it
                                .get("savedPath")
                                .and_then(|s| s.as_str())
                                .unwrap_or_default()
                                .to_string();
                            // Backend item shape: outputPaths[] holds
                            // the app-cache outputs (savedPath null
                            // when unsaved-larger). Never fall back to
                            // the SOURCE path — that would copy the
                            // original instead of the cached output.
                            let cached = it
                                .get("outputPaths")
                                .and_then(|a| a.as_array())
                                .and_then(|a| a.first())
                                .and_then(|s| s.as_str())
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .unwrap_or_else(|| saved_path.clone());
                            let orig = it
                                .get("originalSize")
                                .and_then(|s| s.as_u64())
                                .unwrap_or(0);
                            let out = it
                                .get("outputSize")
                                .and_then(|s| s.as_u64())
                                .unwrap_or(0);
                            let src = if !saved_path.is_empty() {
                                &saved_path
                            } else if !cached.is_empty() {
                                &cached
                            } else {
                                it.get("path").and_then(|s| s.as_str()).unwrap_or("")
                            };
                            let name = std::path::Path::new(src)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| src.to_string());
                            let clip_count = it
                                .get("clipCount")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as u32;
                            let mut clip_paths: Vec<String> = Vec::new();
                            if clip_count > 1 && saved_path.contains(" - Clip 1") {
                                for ci in 1..=clip_count {
                                    let cand = saved_path
                                        .replace(" - Clip 1", &format!(" - Clip {ci}"));
                                    if std::path::Path::new(&cand).exists() {
                                        clip_paths.push(cand);
                                    }
                                }
                            } else if clip_count > 0 && !saved_path.is_empty() {
                                clip_paths.push(saved_path.clone());
                            }
                            let mut clip_thumbs: Vec<String> = Vec::new();
                            for (ci, cp) in clip_paths.iter().enumerate() {
                                let out = format!("/tmp/opencode/thumbs/clipout-{ci}.png");
                                if bridge::extract_still(cp, &out) {
                                    clip_thumbs.push(out);
                                } else {
                                    clip_thumbs.push(String::new());
                                }
                            }
                            let out_thumb = if !saved_path.is_empty() {
                                let out = "/tmp/opencode/thumbs/out-main.png".to_string();
                                if bridge::extract_still(&saved_path, &out) {
                                    out
                                } else {
                                    String::new()
                                }
                            } else {
                                String::new()
                            };
                            LastOutput {
                                name,
                                clip_paths,
                                clip_thumbs,
                                out_thumb,
                                source_path: it
                                    .get("path")
                                    .and_then(|s| s.as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                                saved: !saved_path.is_empty(),
                                saved_path: saved_path.clone(),
                                cached_path: cached,
                                orig_size: orig,
                                out_size: out,
                                larger: orig > 0 && out > orig,
                            }
                        })
                        .collect();
                    let unsaved_larger = self
                        .last_outputs
                        .iter()
                        .filter(|o| !o.saved && o.larger)
                        .count();
                    self.completed = !files.is_empty();
                    if self.completed {
                        self.completed_single = false;
                        self.compare_on = false;
                    }
                    self.save_status = if unsaved_larger > 0 {
                        format!(
                            "{unsaved_larger} output(s) larger than original — left unsaved in app cache (bridge exposes no cache path; Retry recompresses+saves)"
                        )
                    } else {
                        "all outputs saved by job (or none larger)".into()
                    };
                    let cancelled = files.iter().any(|it| {
                        it.get("status")
                            .and_then(|s| s.as_str())
                            .map(|s| s.to_lowercase().contains("cancel"))
                            .unwrap_or(false)
                    });
                    let saved: Vec<String> = files
                        .iter()
                        .filter_map(|it| {
                            it.get("savedPath").and_then(|s| s.as_str()).map(str::to_string)
                        })
                        .collect();
                    if cancelled && saved.is_empty() {
                        self.compress = CompressState::Idle;
                        self.compress_status =
                            "live compress cancelled via bridge (no output saved)".into();
                        self.settings_write_status =
                            "live compress cancelled via bridge".into();
                    } else {
                        self.compress = CompressState::Completed;
                        self.progress = 100.0;
                        let joined = if saved.is_empty() {
                            "(no savedPath in reply)".to_string()
                        } else {
                            saved.join(", ")
                        };
                        self.compress_status = format!("live compress done: {joined}");
                        self.settings_write_status =
                            format!("live compress done: {joined}");
                        window.push_notification(
                            gpui_kit::component::notification::Notification::info(format!(
                                "Live compress done: {joined}"
                            )),
                            cx,
                        );
                    }
                }
                (BridgeOpKind::CompressFile, Err(e)) => {
                    self.compress_progress_rx = None;
                    self.compress = CompressState::Idle;
                    self.compress_status =
                        format!("live compress unavailable: {e} — dummy fallback");
                    self.settings_write_status =
                        format!("live compress unavailable: {e} — dummy fallback");
                }
                (BridgeOpKind::InspectFiles, Ok(v)) => {
                    // v29 item 1: replace dummy rows with real probe rows.
                    let files = v
                        .get("files")
                        .and_then(|f| f.as_array())
                        .cloned()
                        .unwrap_or_default();
                    if !files.is_empty() {
                        self.files = files
                            .iter()
                            .map(|f| {
                                let path = f
                                    .get("path")
                                    .and_then(|p| p.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                                let name = std::path::Path::new(&path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| path.clone());
                                let kind = f
                                    .get("mediaType")
                                    .and_then(|k| k.as_str())
                                    .unwrap_or("video")
                                    .to_string();
                                let size = f
                                    .get("metadata")
                                    .and_then(|m| m.get("size"))
                                    .and_then(|s| s.as_u64())
                                    .map(|b| {
                                        if b >= 1_000_000 {
                                            format!("{:.1} MB", b as f64 / 1_000_000.0)
                                        } else {
                                            format!("{} KB", b / 1000)
                                        }
                                    })
                                    .unwrap_or_default();
                                DummyFile {
                                    name,
                                    kind,
                                    size,
                                    checked: true,
                                    path,
                                    detail: bridge::probe_detail(f),
                                    thumb_path: f
                                        .get("thumbPath")
                                        .and_then(|t| t.as_str())
                                        .unwrap_or_default()
                                        .to_string(),
                                    probe_json: serde_json::to_string(f)
                                        .unwrap_or_default(),
                                }
                            })
                            .collect();
                        self.selected_file = Some(0);
                    }
                    let unsupported = v
                        .get("unsupported")
                        .and_then(|u| u.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    self.import_status = format!(
                        "bridge inspect ok: {} file(s) probed live ({} unsupported) — dummy rows replaced",
                        self.files.len(),
                        unsupported
                    );
                }
                (BridgeOpKind::InspectFiles, Err(e)) => {
                    self.import_status =
                        format!("bridge inspect unavailable: {e} — dummy rows kept");
                }
                (BridgeOpKind::PresetApply, Ok(v)) => {
                    // v29 item 3: preset applied + verified by re-read.
                    let preset = v.get("preset").cloned().unwrap_or(v.clone());
                    let name = preset
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("(unnamed)")
                        .to_string();
                    let media = preset
                        .get("mediaType")
                        .and_then(|n| n.as_str())
                        .unwrap_or("?")
                        .to_string();
                    let id = preset
                        .get("id")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string();
                    self.selected_preset_id = if id.is_empty() { None } else { Some(id.clone()) };
                    self.selected_preset_media =
                        if media == "?" { None } else { Some(media.clone()) };
                    self.selected_preset_label =
                        format!("preset applied+verified via bridge: {name} ({media}, id {id})");
                    self.settings_write_status = self.selected_preset_label.clone();
                    // Summary line like the real Presets page.
                    let settings = preset.get("contract").and_then(|c| c.get("settings"));
                    let fmt_txt = settings
                        .and_then(|s| s.get("format"))
                        .and_then(|f| f.as_str())
                        .map(|f| f.to_string())
                        .unwrap_or_else(|| "Same format as input".to_string());
                    let comp = settings.and_then(|s| s.get("compression"));
                    let comp_txt = comp
                        .and_then(|c| c.get("mode"))
                        .and_then(|m| m.as_str())
                        .map(|mode| {
                            if mode == "targetSize" {
                                let mb = comp
                                    .and_then(|c| c.get("targetSizeMB"))
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                format!("Target size {mb:.1} MB")
                            } else {
                                let q = comp
                                    .and_then(|c| c.get("quality"))
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                format!("Quality {q:.0}%")
                            }
                        })
                        .unwrap_or_default();
                    let meta_txt = settings
                        .and_then(|s| s.get("metadata"))
                        .and_then(|m| m.get("mode"))
                        .and_then(|m| m.as_str())
                        .map(|m| if m == "keep" { "Metadata kept" } else { "Metadata removed" })
                        .unwrap_or("");
                    self.preset_detail =
                        format!("{fmt_txt} · {comp_txt} · {meta_txt}");
                }
                (BridgeOpKind::PresetApply, Err(e)) => {
                    self.selected_preset_label =
                        format!("preset apply unavailable: {e} — dummy strip kept");
                }
                // QueueRefresh normally arrives on the queue channel;
                // arm kept here for match exhaustiveness.
                (BridgeOpKind::QueueRefresh, Ok(_)) => {}
                (BridgeOpKind::QueueRefresh, Err(_)) => {}
                (BridgeOpKind::ClearCache, Ok(_)) => {
                    self.settings_write_status =
                        "clear cache ok via bridge (temp files freed)".into();
                }
                (BridgeOpKind::ClearCache, Err(e)) => {
                    self.settings_write_status =
                        format!("clear cache unavailable: {e}");
                }
                (BridgeOpKind::PresetCreate, Ok(_)) => {
                    self.preset_detail = "duplicated preset created via bridge".into();
                    crate::bridge::spawn_bridge_op(
                        self,
                        BridgeOpKind::PresetsReload,
                        || {
                            bridge::fetch_presets_via_bridge().map(|list| {
                                serde_json::to_value(list)
                                    .unwrap_or(serde_json::Value::Null)
                            })
                        },
                    );
                }
                (BridgeOpKind::PresetCreate, Err(e)) => {
                    self.preset_detail = format!("duplicate unavailable: {e}");
                }
                (BridgeOpKind::PresetDelete, Ok(_)) => {
                    self.preset_detail = "preset deleted via bridge".into();
                    crate::bridge::spawn_bridge_op(
                        self,
                        BridgeOpKind::PresetsReload,
                        || {
                            bridge::fetch_presets_via_bridge().map(|list| {
                                serde_json::to_value(list)
                                    .unwrap_or(serde_json::Value::Null)
                            })
                        },
                    );
                }
                (BridgeOpKind::PresetDelete, Err(e)) => {
                    self.preset_detail = format!("delete unavailable: {e}");
                }
                (BridgeOpKind::PresetDefault, Ok(_)) => {
                    self.preset_detail = "default preset set via bridge".into();
                }
                (BridgeOpKind::PresetDefault, Err(e)) => {
                    self.preset_detail = format!("set-default unavailable: {e}");
                }
                (BridgeOpKind::PresetsReload, Ok(v)) => {
                    if let Ok(list) =
                        serde_json::from_value::<Vec<bridge::BridgePreset>>(v.clone())
                    {
                        self.bridge_presets = list;
                    }
                }
                (BridgeOpKind::PresetsReload, Err(e)) => {
                    self.preset_detail = format!("preset reload unavailable: {e}");
                }
                (BridgeOpKind::WatchAdd, Ok(_)) => {
                    self.settings_write_status =
                        "watched folder added via bridge — refreshing settings…".into();
                    crate::bridge::spawn_bridge_op(
                        self,
                        BridgeOpKind::SettingsRead,
                        bridge::fetch_domain_settings_via_bridge,
                    );
                }
                (BridgeOpKind::WatchAdd, Err(e)) => {
                    self.settings_write_status =
                        format!("add watched folder unavailable: {e}");
                }
                (BridgeOpKind::HistoryLoad, Ok(v)) => {
                    self.history_entries =
                        v.as_array().cloned().unwrap_or_default();
                    self.hist_loaded = true;
                }
                (BridgeOpKind::HistoryLoad, Err(e)) => {
                    self.hist_loaded = true;
                    self.settings_write_status =
                        format!("history load unavailable: {e}");
                }
                (BridgeOpKind::HistoryClear, Ok(_)) => {
                    self.history_entries.clear();
                    self.settings_write_status = "history cleared via bridge".into();
                }
                (BridgeOpKind::HistoryClear, Err(e)) => {
                    self.settings_write_status =
                        format!("clear history unavailable: {e}");
                }
                (BridgeOpKind::PdfCompress, Ok(v)) => {
                    let saved = v
                        .get("files")
                        .and_then(|f| f.as_array())
                        .and_then(|a| a.first())
                        .and_then(|it| it.get("savedPath"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("(no savedPath)");
                    self.pdf_status =
                        format!("document compressed via bridge: {saved}");
                    self.settings_write_status =
                        format!("document compressed via bridge: {saved}");
                }
                (BridgeOpKind::PdfCompress, Err(e)) => {
                    self.pdf_status = format!("document compress unavailable: {e}");
                }
                (BridgeOpKind::CfgLoad, Ok(v)) => {
                    // v30 item 2: base contract for the selected type.
                    let preset = v.get("preset").cloned().unwrap_or(v.clone());
                    if let Some(c) = preset.get("contract").cloned() {
                        self.cfg_base = Some(c);
                        self.cfg_validated = false;
                        self.cfg_status =
                            "base contract loaded via bridge (getPreset) — tune, then Validate"
                                .into();
                    } else {
                        self.cfg_status =
                            format!("contract load reply has no contract: {v}");
                    }
                }
                (BridgeOpKind::CfgLoad, Err(e)) => {
                    self.cfg_status =
                        format!("contract load unavailable: {e} — defaults only");
                }
                (BridgeOpKind::CfgValidate, Ok(v)) => {
                    // Tolerant: backend verdict shapes vary; treat an
                    // explicit errors[] non-empty or valid:false as
                    // invalid, everything else as valid.
                    let errs = v
                        .get("errors")
                        .and_then(|e| e.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let valid_flag = v.get("valid").and_then(|x| x.as_bool());
                    if errs > 0 || valid_flag == Some(false) {
                        self.cfg_validated = false;
                        self.cfg_status =
                            format!("contract INVALID per bridge: {v}");
                    } else {
                        self.cfg_validated = true;
                        self.cfg_status =
                            "contract valid via bridge (validateContract) — job will send it"
                                .into();
                    }
                }
                (BridgeOpKind::CfgValidate, Err(e)) => {
                    self.cfg_validated = false;
                    self.cfg_status =
                        format!("contract validation unavailable: {e}");
                }
            }
            cx.notify();
        }
        // Poll the parallel queue channel (v29 item 4): refresh/
        // pause/clear results arrive here even during a compress op.
        if let Some(qop) = self
            .queue_op_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.queue_op_rx = None;
            use bridge::BridgeOpKind;
            match (qop.kind, qop.outcome) {
                (BridgeOpKind::QueuePause, Ok(v)) => {
                    if let Some(p) = v.get("paused").and_then(serde_json::Value::as_bool) {
                        self.queue_paused = p;
                    }
                    self.queue_action_status = "bridge queue pause/resume ok".into();
                }
                (BridgeOpKind::QueuePause, Err(e)) => {
                    self.queue_action_status = format!("bridge queue action failed: {e}");
                }
                (BridgeOpKind::QueueClear, Ok(_)) => {
                    self.queue_action_status = "bridge queue clear ok".into();
                }
                (BridgeOpKind::QueueClear, Err(e)) => {
                    self.queue_action_status = format!("bridge queue clear failed: {e}");
                }
                (BridgeOpKind::QueueRefresh, Ok(v)) => {
                    if let Some(p) = v.get("paused").and_then(serde_json::Value::as_bool) {
                        self.queue_paused = p;
                    }
                    let rows = |k: &str| -> Option<Vec<String>> {
                        v.get(k).and_then(|a| a.as_array()).map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                    };
                    if let Some(q) = rows("queueRows") {
                        self.bridge_queue_rows = Some(q);
                    }
                    if let Some(h) = rows("historyRows") {
                        self.bridge_history_rows = Some(h);
                    }
                    self.queue_action_status =
                        "queue/history refreshed via bridge (live)".into();
                }
                (BridgeOpKind::QueueRefresh, Err(e)) => {
                    self.queue_action_status =
                        format!("bridge queue refresh failed: {e} — dummy fallback");
                }
                _ => {}
            }
            cx.notify();
        }
        // Open-with argv auto-import (v46 item 2): first free
        // single-op slot (before PrepPoll so it is not starved),
        // but only once tools are ready (v48): draining into a
        // not-yet-ready backend fails the inspect handshake and
        // the taken paths were lost (packaged-run gap, reproduced
        // 16:52). PrepPoll result above sets prep_ready in this
        // same poll, so the drain fires the same cycle.
        if !self.argv_import_pending.is_empty()
            && self.bridge_op_rx.is_none()
            && self.prep_ready
        {
            let paths = std::mem::take(&mut self.argv_import_pending);
            self.import_status =
                format!("pending import (argv/portal-fallback): inspecting {} path(s) via bridge…", paths.len());
            crate::bridge::spawn_bridge_op(
                self,
                crate::bridge::BridgeOpKind::InspectFiles,
                move || crate::bridge::inspect_via_bridge(paths),
            );
            cx.notify();
        }
        // Preparation surface (v44): keep polling hello tools
        // status until ready (single-slot op; the 8ms timer wakes
        // renders while an op is in flight, this respawns it).
        if !self.prep_ready && self.bridge_op_rx.is_none() {
            crate::bridge::spawn_bridge_op(
                self,
                crate::bridge::BridgeOpKind::PrepPoll,
                crate::bridge::prep_poll_via_bridge,
            );
        }
        // Debounced settings write-back (v12): flush 600ms after
        // the last toggle, on a background bridge thread.
        if self.settings_dirty && self.bridge_op_rx.is_none() {
            if let Some(t) = self.settings_write_at {
                if t.elapsed() >= std::time::Duration::from_millis(600) {
                    let patch = self.settings_patch();
                    crate::bridge::spawn_bridge_op(
                        self,
                        crate::bridge::BridgeOpKind::SettingsWriteAll,
                        move || crate::bridge::update_settings_via_bridge(patch),
                    );
                    self.settings_dirty = false;
                    self.settings_write_at = None;
                    self.settings_write_status =
                        "bridge settings write\\u{2026} (debounced, background)".into();
                    cx.notify();
                }
            }
        }
        let body: AnyElement = match self.screen {
            Screen::Main => screens::main_screen(self, cx),
            Screen::Components => components::proof_page(self, cx),
            Screen::Settings => settings::settings_screen(self, cx),
            Screen::Queue => queue::queue_screen(self, cx),
            Screen::Timeline => timeline::timeline_screen(self, cx),
            Screen::Pdf => pdf::pdf_screen(self, cx),
        };
        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(gpui_kit::component::Theme::global(cx).colors.background)
            .track_focus(&self.root_focus)
            // v52 shortcuts (React audit): Ctrl/Cmd+, → Settings
            // (Setting.tsx SettingsDialogHost + macOS CmdOrCtrl+,);
            // Ctrl/Cmd+Q → save window bounds + quit (the cmd-q
            // binding was inert — no Quit handler existed);
            // Esc closes the Settings screen (React overlay-Esc
            // pattern). Bubbles from any focused pane.
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                let ks = &ev.keystroke;
                let ctrl_or_cmd = ks.modifiers.control || ks.modifiers.platform;
                if ctrl_or_cmd && (ks.key == "," || ks.key == "comma") {
                    this.screen = Screen::Settings;
                    cx.notify();
                } else if ctrl_or_cmd && ks.key == "q" {
                    // v55: same cleanup+quit+backstop as WM close.
                    run_close_cleanup("ctrl+q");
                    cx.quit();
                    schedule_exit_backstop();
                } else if ks.key == "escape" && this.screen == Screen::Settings {
                    this.screen = Screen::Main;
                    cx.notify();
                }
            }))
            .when(!product_mode(), |d| {
                d.child(div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.screen_tabs(cx)))
                    // v45 tray queue popover toggle (header button).
                    // Linux spike: in-window panel, no system tray icon.
                    .child(
                        Button::new("tray-queue-toggle")
                            .label(if self.show_tray_queue {
                                "Tray queue ▲"
                            } else {
                                "Tray queue ▼"
                            })
                            .on_click(cx.listener(|this, _e, window, cx| {
                                this.show_tray_queue = !this.show_tray_queue;
                                if this.show_tray_queue {
                                    this.tray_focus.focus(window, cx);
                                    crate::bridge::spawn_queue_op(
                                        this,
                                        crate::bridge::BridgeOpKind::QueueRefresh,
                                        crate::bridge::fetch_queue_via_bridge,
                                    );
                                    this.queue_action_status =
                                        "tray queue refresh… (background)".into();
                                }
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(theme::PAD_OUTER))
                    .when(!product_mode(), |d| {
                        d.child(Label::new(
                            "CompressO — GPUI migration spike (dummy data, no backend)",
                        ))
                    })
                    .when(self.prep_known && !self.prep_ready && !product_mode(), |d| {
                        // v44 Preparation surface: hello tools
                        // phase/progress while setup runs; clears
                        // on ready. Non-blocking: other tabs stay
                        // usable underneath.
                        let pct = (self.prep_progress.clamp(0.0, 1.0) * 100.0).round() as i32;
                        let phase = if self.prep_phase.is_empty() {
                            "checking"
                        } else {
                            self.prep_phase.as_str()
                        };
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .mt(px(8.0))
                                .mb(px(8.0))
                                .border_1()
                                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                                .rounded(px(8.0))
                                .p(px(10.0))
                                .w(px(560.0))
                                .child(Label::new(format!(
                                    "Preparing CompressO — {phase} ({pct}%)"
                                )))
                                .child(Label::new(self.prep_message.clone()))
                                .child(
                                    div()
                                        .w(px(420.0))
                                        .h(px(8.0))
                                        .rounded(px(4.0))
                                        .bg(gpui_kit::hsla(0.0, 0.0, 0.22, 1.0))
                                        .child(
                                            div()
                                                .w(px(
                                                    420.0
                                                        * self.prep_progress.clamp(0.0, 1.0),
                                                ))
                                                .h_full()
                                                .rounded(px(4.0))
                                                .bg(gpui_kit::hsla(0.08, 0.9, 0.5, 1.0)),
                                        ),
                                ),
                        )
                    })
                    // v57 product header row: tray queue popover
                    // opener duplicated from the spike-header toggle
                    // above (only one of the two renders at a time;
                    // spike header unchanged). Popover renderer +
                    // Esc/outside-close already mode-independent.
                    .when(product_mode(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .child(
                                    Button::new("tray-queue-toggle")
                                        .label(if self.show_tray_queue {
                                            "Tray queue ▲"
                                        } else {
                                            "Tray queue ▼"
                                        })
                                        .on_click(cx.listener(|this, _e, window, cx| {
                                            this.show_tray_queue = !this.show_tray_queue;
                                            if this.show_tray_queue {
                                                this.tray_focus.focus(window, cx);
                                                crate::bridge::spawn_queue_op(
                                                    this,
                                                    crate::bridge::BridgeOpKind::QueueRefresh,
                                                    crate::bridge::fetch_queue_via_bridge,
                                                );
                                                this.queue_action_status =
                                                    "tray queue refresh… (background)".into();
                                            }
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    // v49 product mode: tab bar hidden, so non-Main
                    // screens (Settings via gear) need a way back.
                    // Default mode unchanged (no back row).
                    .when(product_mode() && self.screen != Screen::Main, |d| {
                        d.child(
                            Button::new("product-back")
                                .label("← Back to Compress")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.screen = Screen::Main;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(body));
        // v45 tray queue popover: absolute overlay (outside-click
        // closes) + panel (clicks stop propagation; Escape closes
        // via tracked focus). Linux spike: no system tray icon.
        if self.show_tray_queue {
            let mut panel = div()
                .absolute()
                .top(px(52.0))
                .right(px(12.0))
                .w(px(440.0))
                .flex()
                .flex_col()
                .gap_2()
                .border_1()
                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                .rounded(px(10.0))
                .p(px(12.0))
                .bg(gpui_kit::component::Theme::global(cx).colors.background)
                .track_focus(&self.tray_focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                    if ev.keystroke.key == "escape" {
                        this.show_tray_queue = false;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|_this, _e, _w, cx| {
                    cx.stop_propagation();
                }))
                .child(Label::new(format!(
                    "Drop queue — tray popover ({})",
                    if self.queue_paused { "Paused" } else { "Running / idle" }
                )))
                .child(Label::new(
                    "Linux spike: in-window panel (no system tray icon). Esc / outside click closes.",
                ));
            match &self.bridge_queue_rows {
                Some(rows) if !rows.is_empty() => {
                    for row in rows.iter().take(8) {
                        panel = panel.child(Label::new(row.clone()));
                    }
                    if rows.len() > 8 {
                        panel = panel.child(Label::new(format!("… +{} more", rows.len() - 8)));
                    }
                }
                Some(_) => {
                    panel = panel.child(Label::new("Queue empty (live)"));
                }
                None => {
                    panel = panel.child(Label::new("No live queue rows yet — Refresh"));
                }
            }
            panel = panel
                .child(
                    div().flex().flex_row().gap_2().items_center()
                        .child(
                            Button::new("tray-queue-pause-toggle")
                                .label(if self.queue_paused { "Resume" } else { "Pause" })
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    if this.bridge_queue_rows.is_some() {
                                        let action =
                                            if this.queue_paused { "resume" } else { "pause" };
                                        crate::bridge::spawn_queue_op(
                                            this,
                                            crate::bridge::BridgeOpKind::QueuePause,
                                            move || {
                                                crate::bridge::queue_action_via_bridge(action)
                                            },
                                        );
                                        this.queue_action_status =
                                            "bridge queue action… (background)".into();
                                    } else {
                                        this.queue_paused = !this.queue_paused;
                                        this.queue_action_status =
                                            "queue paused toggled (dummy fallback)".into();
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tray-queue-refresh")
                                .label("Refresh via bridge (live)")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    crate::bridge::spawn_queue_op(
                                        this,
                                        crate::bridge::BridgeOpKind::QueueRefresh,
                                        crate::bridge::fetch_queue_via_bridge,
                                    );
                                    this.queue_action_status =
                                        "bridge queue refresh… (background)".into();
                                    cx.notify();
                                })),
                        ),
                )
                .child(Label::new(self.queue_action_status.clone()));
            root = root.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .bg(gpui_kit::hsla(0.0, 0.0, 0.0, 0.35))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                        this.show_tray_queue = false;
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(panel),
            );
        }
        root
    }
}

/// Convert gpui WindowBounds to the persisted plain form (v52).
fn saved_from_window_bounds(wb: WindowBounds) -> crate::bridge::SavedWindowBounds {
    let (b, maximized, fullscreen) = match wb {
        WindowBounds::Windowed(b) => (b, false, false),
        WindowBounds::Maximized(b) => (b, true, false),
        WindowBounds::Fullscreen(b) => (b, false, true),
    };
    crate::bridge::SavedWindowBounds {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        w: f32::from(b.size.width),
        h: f32::from(b.size.height),
        maximized,
        fullscreen,
    }
}

fn main() {
    // Dev Component Parity Gallery mode (`--gallery button --theme light|dark`).
    if let Some(opts) = gallery::parse_args() {
        gallery::run(opts);
        return;
    }

    // Production native GPUI CompressO app is the default entry point.
    // Pass `--legacy-spike` to run the old skeleton spike if ever needed.
    if !std::env::args().any(|a| a == "--legacy-spike") {
        app::run();
        return;
    }

    // v47 single-instance: forward argv imports to a running
    // instance and exit quickly; otherwise listen for forwards.
    let forward_paths = crate::bridge::argv_import_paths();
    if crate::bridge::try_forward_to_running_instance(&forward_paths) {
        eprintln!(
            "compresso-gpui: forwarded {} path(s) to the running instance; exiting",
            forward_paths.len()
        );
        return;
    }
    let single_rx = crate::bridge::start_single_instance_listener();
    gpui_kit::application()
        .with_assets(ui::CompressoAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            ui::fonts::register(cx);
            // Platform menus for the AppMenuBar spike (v12 batch5):
            // unnamed-action items reuse Quit (harmless in spike).
            cx.set_menus(vec![
                Menu::new("File").items(vec![MenuItem::action("Quit spike", Quit)]),
                Menu::new("View").items(vec![MenuItem::action("About (spike)", Quit)]),
            ]);
            theme::apply(cx);
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            // v55: app-level window-closed observer (fires on
            // app-level removal even when should_close did not);
            // subscription leaked on purpose (drop unregisters).
            std::mem::forget(cx.on_window_closed(|cx, _window_id| {
                eprintln!("lifecycle: on_window_closed fired");
                run_close_cleanup("window_closed");
                cx.quit();
                schedule_exit_backstop();
            }));
            spawn_close_watchdog();
            // gpui-kit 0.13 open_window returns Task<Result<..>> (lib.rs);
            // detach_and_log_err is the documented pattern (component example).
            // v49: sane window title in product mode only; the
            // default spike path keeps WindowOptions::default().
            let mut window_options = WindowOptions::default();
            // Minimum window size: below this the two-panel layout
            // (fixed 330px settings panel + preview/timeline) breaks
            // up. Deliberately much smaller than Tauri's 1080x800
            // (users found that too large): 780 wide still leaves
            // ~360px for the preview/timeline column, 480 tall keeps
            // ~200px of preview above the timeline.
            window_options.window_min_size = Some(size(px(crate::app::MIN_WINDOW_W), px(crate::app::MIN_WINDOW_H)));
            if product_mode() {
                if let Some(tb) = window_options.titlebar.as_mut() {
                    tb.title = Some("CompressO".into());
                }
            }
            // v52: restore last window bounds when present; with
            // no saved state this stays WindowOptions::default().
            if let Some(saved) = crate::bridge::load_window_state() {
                let bounds = Bounds::new(
                    point(px(saved.x), px(saved.y)),
                    size(px(saved.w.max(crate::app::MIN_WINDOW_W)), px(saved.h.max(crate::app::MIN_WINDOW_H))),
                );
                window_options.window_bounds = Some(if saved.fullscreen {
                    WindowBounds::Fullscreen(bounds)
                } else if saved.maximized {
                    WindowBounds::Maximized(bounds)
                } else {
                    WindowBounds::Windowed(bounds)
                });
            }
            // Default size when nothing was saved. Applied in spike
            // mode too: gpui's own default (~555x315) is below the
            // minimum above, and AppKit's setContentMinSize (called
            // at window creation) does not grow an initially smaller
            // window — only explicit bounds >= the minimum do.
            if window_options.window_bounds.is_none() {
                window_options.window_bounds = Some(WindowBounds::Windowed(Bounds::new(
                    point(px(100.0), px(80.0)),
                    size(px(1280.0), px(800.0)),
                )));
            }
            gpui_kit::open_window(window_options, cx, |window, cx| {
                let view = cx.new(|cx| AppView::new(window, cx, single_rx));
                view.update(cx, |v, cx| v.start_stream_timer(cx));
                // v52: focus root so global shortcut handler gets keys.
                view.update(cx, |v, cx| v.root_focus.focus(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

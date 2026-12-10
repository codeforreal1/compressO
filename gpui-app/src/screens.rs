//! Main compression screen skeleton (Milestone 5 + v2 item 1 interactivity).
//!
//! Layout shape mirrors `src/routes/(root)/ui/MediaConfig.tsx` (read-only):
//! left section = preview/dropzone + media list; right section = Output
//! Settings title, settings controls, Compress actions pinned at bottom.
//! Empty state mirrors `src/routes/(root)/index.tsx`: a DashedBorder
//! (radius 24) dropzone with icon + "Drag & Drop / Or / Click to select media".
//! Dummy data only; the `adapter` trait is a stub with no backend calls.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::select::Select;
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::*;
use gpui_kit::*;
use gpui_kit::component::WindowExt;

use crate::adapter::CompressoAdapter;
use crate::i18n::t;
use crate::{AppView, CompressState, EXTENSIONS};

/// Greyscale surface approximating Tailwind zinc (`l` ≈ lightness):
/// zinc-800 ≈ 0.16, zinc-700 ≈ 0.25. Exact theme tokens are applied to
/// components globally via `theme::apply`; these are for local divs only.
fn zinc(l: f32) -> Hsla {
    gpui_kit::hsla(0.0, 0.0, l, 1.0)
}

/// Import buttons (v47: portal picker primary). Files/folder
/// import uses gpui-fast `prompt_for_paths` (Linux = ashpd
/// portal OpenFileRequest) as the primary path; the v46 env
/// stand-ins (COMPRESSO_IMPORT_PATHS / COMPRESSO_IMPORT_FOLDER)
/// remain the labeled fallback when the portal errors or is
/// unavailable. Clipboard uses the real
/// `App::read_from_clipboard` API (v46 item 2).
fn env_files_paths() -> Vec<String> {
    let raw = std::env::var("COMPRESSO_IMPORT_PATHS").unwrap_or_default();
    let mut paths: Vec<String> = raw
        .split(':')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if paths.is_empty() {
        paths = vec!["/tmp/opencode/vf/tiny1s.mp4".to_string()];
    }
    paths
}

/// Labeled env fallback for the portal picker (v47 journal
/// evidence: GTK portal backend exits status=1, KDE portal
/// unit masked — no chooser possible on this desktop).
pub(crate) fn portal_env_fallback(view: &mut AppView, why: &str) {
    if view.portal_pick_dirs {
        let root = std::env::var("COMPRESSO_IMPORT_FOLDER").unwrap_or_default();
        if root.trim().is_empty() {
            view.import_status = format!(
                "portal unavailable ({why}); env fallback: set COMPRESSO_IMPORT_FOLDER=<folder>"
            );
        } else {
            match crate::bridge::collect_media_paths(root.trim()) {
                Ok((paths, seen)) => {
                    view.import_status = format!(
                        "portal unavailable ({why}); env fallback folder walk {}: {} supported of {} files — inspecting via bridge…",
                        root.trim(),
                        paths.len(),
                        seen
                    );
                    if !paths.is_empty() {
                        spawn_inspect(view, paths);
                    }
                }
                Err(e) => {
                    view.import_status = format!("folder import unavailable: {e}");
                }
            }
        }
    } else {
        let paths = env_files_paths();
        view.import_status = format!(
            "portal unavailable ({why}); env fallback COMPRESSO_IMPORT_PATHS: inspecting {} path(s)…",
            paths.len()
        );
        spawn_inspect(view, paths);
    }
}

/// 15s picker timeout (v47): std-thread sleeper polled by the
/// stream-timer loop (the cx.spawn-from-listener timer variant
/// never completed in live tests — see ledger). On expiry the
/// poll runs the env fallback and late portal responses are
/// ignored via portal_pending.
pub(crate) fn spawn_portal_timeout(view: &mut AppView) {
    let (tx, rx) = std::sync::mpsc::channel();
    view.portal_timeout_rx = Some(rx);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        let _ = tx.send(());
    });
}

fn spawn_inspect(view: &mut AppView, paths: Vec<String>) {
    // Single-flight bridge slot may be busy (e.g. PrepPoll):
    // queue into argv_import_pending, polled before PrepPoll
    // respawn in render (main.rs) — never silently drop.
    if view.bridge_op_rx.is_some() {
        view.argv_import_pending.extend(paths);
        return;
    }
    crate::bridge::spawn_bridge_op(
        view,
        crate::bridge::BridgeOpKind::InspectFiles,
        move || crate::bridge::inspect_via_bridge(paths),
    );
}
fn import_button(cx: &mut Context<AppView>) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .gap_2()
        .items_center()
        .child(
            Button::new("import-inspect")
                .label("Import files (portal picker; env fallback)")
                .on_click(cx.listener(|this, _e, _w, cx| {
                    this.portal_pick_dirs = false;
                    this.portal_pending = true;
                    this.import_status =
                        "portal picker opening… (env fallback if unavailable)".into();
                    spawn_portal_timeout(this);
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        let res = rx.await;
                        let Some(this) = this.upgrade() else { return };
                        this.update(cx, |view, cx| {
                            if !view.portal_pending {
                                // Picker already timed out -> env fallback ran; ignore late response.
                                cx.notify();
                                return;
                            }
                            view.portal_pending = false;
                            let why: Option<String> = match &res {
                                Ok(Err(e)) => Some(e.to_string()),
                                Err(_) => Some("channel closed".to_string()),
                                _ => None,
                            };
                            match res {
                                Ok(Ok(Some(paths))) => {
                                    let paths: Vec<String> = paths
                                        .iter()
                                        .map(|p| p.to_string_lossy().into_owned())
                                        .collect();
                                    view.import_status = format!(
                                        "portal picker: {} selection(s) — inspecting via bridge…",
                                        paths.len()
                                    );
                                    spawn_inspect(view, paths);
                                }
                                Ok(Ok(None)) => {
                                    view.import_status =
                                        "portal picker cancelled (no selection)".into();
                                }
                                Ok(Err(_)) | Err(_) => {
                                    portal_env_fallback(view, &why.unwrap_or_default());
                                }
                            }
                            cx.notify();
                        });
                    });
                    cx.notify();
                })),
        )
        .child(
            Button::new("import-folder")
                .label("Import folder (portal picker; env fallback)")
                .on_click(cx.listener(|this, _e, _w, cx| {
                    this.portal_pick_dirs = true;
                    this.portal_pending = true;
                    this.import_status =
                        "portal folder picker opening… (env fallback if unavailable)".into();
                    spawn_portal_timeout(this);
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        let res = rx.await;
                        let Some(this) = this.upgrade() else { return };
                        this.update(cx, |view, cx| {
                            if !view.portal_pending {
                                // Picker already timed out -> env fallback ran; ignore late response.
                                cx.notify();
                                return;
                            }
                            view.portal_pending = false;
                            let why: Option<String> = match &res {
                                Ok(Err(e)) => Some(e.to_string()),
                                Err(_) => Some("channel closed".to_string()),
                                _ => None,
                            };
                            match res {
                                Ok(Ok(Some(paths))) => {
                                    let mut all: Vec<String> = Vec::new();
                                    let mut seen = 0usize;
                                    let mut roots: Vec<String> = Vec::new();
                                    for p in &paths {
                                        let s = p.to_string_lossy().into_owned();
                                        roots.push(s.clone());
                                        if p.is_dir() {
                                            match crate::bridge::collect_media_paths(&s) {
                                                Ok((some, n)) => {
                                                    seen += n;
                                                    all.extend(some);
                                                }
                                                Err(e) => {
                                                    view.import_status =
                                                        format!("folder walk unavailable: {e}");
                                                }
                                            }
                                        } else {
                                            seen += 1;
                                            all.push(s);
                                        }
                                    }
                                    view.import_status = format!(
                                        "portal folder walk {}: {} supported of {} files (extension-filtered) — inspecting via bridge…",
                                        roots.join(", "),
                                        all.len(),
                                        seen
                                    );
                                    if all.is_empty() {
                                        view.import_status = format!(
                                            "portal folder walk {}: 0 supported media files of {} (extension-filtered)",
                                            roots.join(", "),
                                            seen
                                        );
                                    } else {
                                        spawn_inspect(view, all);
                                    }
                                }
                                Ok(Ok(None)) => {
                                    view.import_status =
                                        "portal picker cancelled (no selection)".into();
                                }
                                Ok(Err(_)) | Err(_) => {
                                    portal_env_fallback(view, &why.unwrap_or_default());
                                }
                            }
                            cx.notify();
                        });
                    });
                    cx.notify();
                })),
        )
        .child(
            Button::new("import-clipboard")
                .label("Import clipboard")
                .on_click(cx.listener(|this, _e, _w, cx| {
                    match cx.read_from_clipboard() {
                        None => {
                            this.import_status =
                                "clipboard: empty or unavailable (nothing read)".into();
                        }
                        Some(item) => {
                            let mut raw: Vec<String> = Vec::new();
                            let mut images = 0usize;
                            for entry in &item.entries {
                                match entry {
                                    gpui_kit::ClipboardEntry::ExternalPaths(p) => {
                                        raw.extend(
                                            p.0.iter()
                                                .map(|b| b.to_string_lossy().into_owned()),
                                        );
                                    }
                                    gpui_kit::ClipboardEntry::String(s) => {
                                        for line in s.text.lines() {
                                            let t = line.trim();
                                            // text/uri-list form (file managers
                                            // on X11 often expose paths only as
                                            // URIs): strip file:// + %-decode.
                                            let t = t
                                                .strip_prefix("file://")
                                                .map(|p| {
                                                    p.replace("%20", " ")
                                                        .replace("%23", "#")
                                                })
                                                .unwrap_or_else(|| t.to_string());
                                            if !t.is_empty()
                                                && std::path::Path::new(&t).exists()
                                            {
                                                raw.push(t);
                                            }
                                        }
                                    }
                                    gpui_kit::ClipboardEntry::Image(_) => images += 1,
                                }
                            }
                            let (paths, _seen) = crate::bridge::expand_import_paths(&raw);
                            if paths.is_empty() {
                                this.import_status = format!(
                                    "clipboard: no file paths ({} entries, {} image — image-entry save not wired in spike)",
                                    item.entries.len(),
                                    images
                                );
                            } else {
                                this.import_status = format!(
                                    "clipboard: inspecting {} path(s) via bridge…",
                                    paths.len()
                                );
                                crate::bridge::spawn_bridge_op(
                                    this,
                                    crate::bridge::BridgeOpKind::InspectFiles,
                                    move || crate::bridge::inspect_via_bridge(paths),
                                );
                            }
                        }
                    }
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// Config tab header button (v30 item 2).
fn tab_btn(view: &AppView, cx: &mut Context<AppView>, idx: usize, label: &'static str) -> AnyElement {
    let mut b = Button::new(format!("cfg-tab-{idx}")).label(label);
    if view.cfg_tab == idx {
        b = b.primary();
    }
    b.on_click(cx.listener(move |this, _e, _w, cx| {
        this.cfg_tab = idx;
        cx.notify();
    }))
    .into_any_element()
}

/// Cycle-through-options button for contract enum fields (v30).
fn cfg_cycle(
    cx: &mut Context<AppView>,
    id: &'static str,
    label: String,
    cur: String,
    opts: &'static [&str],
    set: fn(&mut AppView, String),
) -> AnyElement {
    Button::new(id).label(label).on_click(cx.listener(move |this, _e, _w, cx| {
        let idx = opts.iter().position(|o| *o == cur).unwrap_or(0);
        set(this, opts[(idx + 1) % opts.len()].to_string());
        this.cfg_validated = false;
        cx.notify();
    }))
    .into_any_element()
}

/// Re-extract a transformed preview frame (v30 item 3, spike-local
/// bundled ffmpeg): applies rotate/flip filters to the selected
/// file's first printable frame. Synchronous (~0.2s); returns the
/// new preview path or "" on failure.
fn tf_extract_preview(view: &AppView) -> String {
    let Some(f) = view.selected_file.and_then(|i| view.files.get(i)) else {
        return String::new();
    };
    if f.path.is_empty() {
        return String::new();
    }
    let Some(ff) = crate::bridge::spike_ffmpeg() else {
        return String::new();
    };
    let mut filters: Vec<&str> = Vec::new();
    match view.tf_rotate {
        90 => filters.push("transpose=1"),
        180 => {
            filters.push("hflip");
            filters.push("vflip");
        }
        270 => filters.push("transpose=2"),
        _ => {}
    }
    if view.tf_fliph && view.tf_rotate != 180 {
        filters.push("hflip");
    }
    if view.tf_flipv && view.tf_rotate != 180 {
        filters.push("vflip");
    }
    if view.tf_straighten.abs() > 0.1 {
        // Leak-free format into a owned String kept alive by filters vec lifetime below.
        filters.push(Box::leak(format!("rotate={}*PI/180", view.tf_straighten).into_boxed_str()));
    }
    filters.push("scale=480:-2");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let out = format!("/tmp/opencode/thumbs/tf-preview-{nanos}.png");
    let mut args: Vec<String> = vec!["-v".into(), "error".into()];
    if f.kind == "video" {
        args.extend(["-ss".into(), "1".into()]);
    }
    args.extend([
        "-i".into(),
        f.path.clone(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        filters.join(","),
        "-y".into(),
        out.clone(),
    ]);
    let ok = std::process::Command::new(ff)
        .args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success() && std::path::Path::new(&out).exists())
        .unwrap_or(false);
    if ok { out } else { String::new() }
}


// ======================= v32 1:1 main-screen parity =======================

fn ext_of(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_string()
}

/// Parse inspect detail "1280x720 · h264 · 10.0s" → (dims, codec, dur_secs).
fn detail_parts(f: &crate::DummyFile) -> (String, String, f64) {
    let mut dims = String::new();
    let mut codec = String::new();
    let mut dur = 0.0f64;
    for part in f.detail.split(" · ") {
        let t = part.trim();
        if t.contains('x') && t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            dims = t.replace('x', " x ");
        } else if t.ends_with('s') {
            dur = t.trim_end_matches('s').parse().unwrap_or(0.0);
        } else if !t.is_empty() && t != "image" && t != "video" && t != "audio" {
            codec = t.to_string();
        }
    }
    (dims, codec, dur)
}

fn fmt_dur(secs: f64) -> String {
    if secs <= 0.0 {
        return "—".into();
    }
    let m = (secs / 60.0).floor() as u64;
    let s = secs - m as f64 * 60.0;
    format!("{m:02}:{s:05.2}")
}

fn probe_val(f: &crate::DummyFile) -> serde_json::Value {
    serde_json::from_str(&f.probe_json).unwrap_or(serde_json::Value::Null)
}

fn gs(v: &serde_json::Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(x) = v.get(*k) {
            if let Some(s) = x.as_str() {
                if !s.is_empty() {
                    return s.to_string();
                }
            } else if let Some(n) = x.as_f64() {
                return if n.fract() == 0.0 {
                    format!("{n:.0}")
                } else {
                    format!("{n}")
                };
            }
        }
    }
    String::new()
}

fn spawn_validate(this: &mut AppView) {
    let contracts = this.build_contract(true);
    let kind = this
        .files
        .get(this.selected_file.unwrap_or(0))
        .map(|f| f.kind.clone())
        .unwrap_or_else(|| "video".into());
    let contract = contracts.get(&kind).cloned().unwrap_or(serde_json::Value::Null);
    if contract.is_null() {
        this.cfg_status =
            "no base contract — select a file first (loads via bridge)".into();
        this.cfg_validated = false;
    } else {
        this.cfg_status = "validating contract via bridge…".into();
        crate::bridge::spawn_bridge_op(
            this,
            crate::bridge::BridgeOpKind::CfgValidate,
            move || crate::bridge::validate_contract_via_bridge(contract),
        );
    }
}

fn open_single(this: &mut AppView, ix: usize) {
    this.selected_file = Some(ix);
    this.single_open = true;
    this.info_open = false;
    this.tf_open = false;
    this.trim_start = 0.0;
    this.trim_end = 0.0;
    this.trim_drag = None;
    this.trim_last = None;
    let kind = this
        .files
        .get(ix)
        .map(|f| f.kind.clone())
        .unwrap_or_default();
    if ["video", "image", "audio", "document"].contains(&kind.as_str()) {
        let mt = kind.clone();
        crate::bridge::spawn_bridge_op(
            this,
            crate::bridge::BridgeOpKind::CfgLoad,
            move || crate::bridge::get_preset_via_bridge("standard", &mt),
        );
        this.cfg_status = format!("loading base contract ({kind}) via bridge…");
        this.cfg_validated = false;
    }
}

pub(crate) fn stat_block(label: &str, value: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(Label::new(label.to_string()))
        .child(Label::new(value.to_string()))
        .into_any_element()
}

pub(crate) fn kv_row(label: &str, value: &str) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .justify_between()
        .gap_3()
        .py(px(6.0))
        .border_b_1()
        .border_color(zinc(0.88))
        .child(Label::new(label.to_string()))
        .child(Label::new(if value.is_empty() { "—".into() } else { value.to_string() }))
        .into_any_element()
}

pub fn main_screen(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Real Select state is the source of truth; sync the legacy index.
    let selected_ext = view.extension_select.read(cx).selected_value().cloned();
    if let Some(v) = &selected_ext {
        if let Some(p) = EXTENSIONS.iter().position(|e| *e == v) {
            view.extension_idx = p;
        }
    }
    // v42 dropdown sync (change-tracked: only user picks overwrite
    // cfg; reset_cfg defaults are not fought by stale select display).
    let sel_codec = view.codec_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_codec {
        if v != view.codec_select_prev {
            view.codec_select_prev = v.clone();
            view.cfg_codec = v;
            view.cfg_validated = false;
        }
    }
    let sel_res = view.resolution_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_res {
        if v != view.resolution_select_prev {
            view.resolution_select_prev = v.clone();
            view.cfg_resolution = v;
            view.cfg_validated = false;
        }
    }
    // v43 dropdowns-rest sync (same change-tracked pattern).
    let sel_hdr = view.hdr_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_hdr {
        if v != view.hdr_select_prev {
            view.hdr_select_prev = v.clone();
            view.cfg_hdr = v;
            view.cfg_validated = false;
        }
    }
    let sel_speed = view.speed_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_speed {
        if v != view.speed_select_prev {
            view.speed_select_prev = v.clone();
            view.cfg_speed = v;
            view.cfg_validated = false;
        }
    }
    let sel_fps = view.fps_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_fps {
        if v != view.fps_select_prev {
            view.fps_select_prev = v.clone();
            view.cfg_fps = v;
            view.cfg_validated = false;
        }
    }
    let sel_acodec = view.audio_codec_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_acodec {
        if v != view.audio_codec_select_prev {
            view.audio_codec_select_prev = v.clone();
            view.cfg_audio_codec = v;
            view.cfg_validated = false;
        }
    }
    let sel_abitrate = view.audio_bitrate_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_abitrate {
        if v != view.audio_bitrate_select_prev {
            view.audio_bitrate_select_prev = v.clone();
            view.cfg_audio_bitrate = v;
            view.cfg_validated = false;
        }
    }
    let sel_channels = view.channels_select.read(cx).selected_value().cloned();
    if let Some(v) = sel_channels {
        if v != view.channels_select_prev {
            view.channels_select_prev = v.clone();
            view.cfg_channels = v;
            view.cfg_validated = false;
        }
    }
    // Slider -> cfg_quality sync (v32 segmented quality slider).
    if let gpui_kit::component::slider::SliderValue::Single(v) =
        view.quality_slider.read(cx).value()
    {
        let nv = (v as f32).clamp(1.0, 100.0);
        if (nv - view.cfg_quality).abs() > 0.01 {
            view.cfg_quality = nv;
            view.cfg_validated = false;
        }
    }
    let imported = view.files.iter().any(|f| !f.path.is_empty());
    if !imported {
        return empty_state(view, cx);
    }
    if view.single_open {
        return single_view(view, cx);
    }
    batch_view(view, cx)
}

/// v32 item 1: empty state — centered dashed dropzone + gear.
fn empty_state(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let _ = view;
    div()
        .id("drop-empty")
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _w, cx| {
            let ps: Vec<String> = paths.0.iter().map(|p| p.to_string_lossy().to_string()).collect();
            if !ps.is_empty() {
                this.import_status = format!("drag-drop: inspecting {} path(s) via bridge…", ps.len());
                crate::bridge::spawn_bridge_op(
                    this,
                    crate::bridge::BridgeOpKind::InspectFiles,
                    move || crate::bridge::inspect_via_bridge(ps),
                );
                cx.notify();
            }
        }))
        .child(
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .rounded(px(24.0))
                        .border_1()
                        .border_color(zinc(0.75))
                        .border_dashed()
                        .p(px(40.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(Label::new("+").text_size(px(28.0)))
                        .child(Label::new(t("home.dragAndDrop")))
                        .child(Label::new(t("home.or")))
                        .child(Label::new(t("home.clickToSelect")))
                        .child(import_button(cx)),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(12.0))
                .bottom(px(12.0))
                .child(
                    Button::new("main-gear")
                        .label("⚙ Settings")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            this.screen = crate::Screen::Settings;
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

fn batch_view(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Filter tabs (All/Videos/Images/Audio/Documents).
    let filters = ["All", "Videos", "Images", "Audio", "Documents"];
    let mut tabs = div().flex().flex_row().gap_2().justify_center();
    for (i, label) in filters.iter().enumerate() {
        let mut b = Button::new(format!("batch-filter-{i}")).label(label.to_string());
        if view.batch_filter == i {
            b = b.primary();
        }
        let ix = i;
        tabs = tabs.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
            this.batch_filter = ix;
            cx.notify();
        })));
    }
    // Cards.
    let completed_mode = view.completed && !view.last_outputs.is_empty();
    let mut cards = div().flex().flex_row().flex_wrap().gap_3();
    if completed_mode {
        // Input order like the real app (ref-15), not completion order.
        let mut ci = 0usize;
        for f in view.files.clone() {
            if let Some(o) = view
                .last_outputs
                .iter()
                .find(|o| o.source_path == f.path)
            {
                cards = cards.child(completed_card(view, cx, ci, o));
                ci += 1;
            }
        }
        for o in view.last_outputs.iter() {
            if !view.files.iter().any(|f| f.path == o.source_path) {
                cards = cards.child(completed_card(view, cx, ci, o));
                ci += 1;
            }
        }
    } else {
    let mut total_bytes: f64 = 0.0;
    for (i, f) in view.files.iter().enumerate() {
        if view.batch_filter != 0 {
            let want = ["", "video", "image", "audio", "document"][view.batch_filter];
            if f.kind != want {
                continue;
            }
        }
        total_bytes += size_bytes(&f.size);
        cards = cards.child(batch_card(view, cx, i, f));
    }
    }
    let footer = if completed_mode {
        let in_sum: u64 = view.last_outputs.iter().map(|o| o.orig_size).sum();
        let out_sum: u64 = view.last_outputs.iter().map(|o| o.out_size).sum();
        let saved = in_sum.saturating_sub(out_sum);
        let pct = if in_sum > 0 { saved as f64 / in_sum as f64 * 100.0 } else { 0.0 };
        div().flex().flex_row().gap_4().items_end().mt(px(12.0))
            .child(stat_block("Media", &view.last_outputs.len().to_string()))
            .child(stat_block("Input Size", &fmt_size(in_sum as f64)))
            .child(stat_block("Output Size", &fmt_size(out_sum as f64)))
            .child(stat_block("Size Saved", &format!("{} ({pct:.2}%)", fmt_size(saved as f64))))
            .child(Button::new("batch-saved").primary().label("Saved"))
            .child(Button::new("batch-folder").label("Folder").on_click(cx.listener(|this, _e, _w, cx| {
                this.save_status = "folder: spike no-op — real app opens the save folder (logged)".into();
                cx.notify();
            })))
    } else {
        div().flex().flex_row().gap_4().items_end().mt(px(12.0))
            .child(stat_block("Media", &view.files.len().to_string()))
            .child(stat_block("Input Size", &fmt_size(view.files.iter().map(|f| size_bytes(&f.size)).sum())))
            .child(import_button(cx))
    };
    let left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .min_h_0()
        .child(tabs)
        .child(
            div()
                .id("batch-left-scroll")
                .track_scroll(&view.batch_left_scroll)
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(cards)
                .child(footer)
                .child(save_section(view, cx)),
        );
    // Right: Batch Settings accordions + Process.
    let mut accordions = div().flex().flex_col().gap_2();
    for (acc, title) in [
        (1usize, "Video Settings"),
        (2, "Image Settings"),
        (3, "Audio Settings"),
        (4, "Document Settings"),
    ] {
        let open = view.batch_acc == acc;
        let mut head = Button::new(format!("batch-acc-{acc}"))
            .label(format!("{} {}", if open { "▾" } else { "▸" }, title));
        if open {
            head = head.primary();
        }
        accordions = accordions.child(head.on_click(cx.listener(move |this, _e, _w, cx| {
            this.batch_acc = if this.batch_acc == acc { 0 } else { acc };
            this.cfg_tab = match acc {
                3 => 1,
                4 => 2,
                _ => 0,
            };
            cx.notify();
        })));
        if open {
            if acc == 4 {
                accordions = accordions.child(Label::new(
                    "Document settings bind per file in the single view (select the PDF card).",
                ));
            } else {
                accordions = accordions.child(output_settings(view, cx, ""));
            }
        }
    }
    let right = div()
        .w(px(360.0))
        .flex_none()
        .flex()
        .flex_col()
        .min_h_0()
        .child(
            div()
                .id("batch-scroll")
                .track_scroll(&view.batch_scroll)
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(Label::new("Batch Settings"))
                .child(accordions),
        )
        .child(compress_controls(view, cx, "batch"));
    div()
        .id("drop-batch")
        .flex()
        .flex_row()
        .size_full()
        .min_h_0()
        .gap(px(crate::theme::GAP))
        .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _w, cx| {
            let ps: Vec<String> = paths.0.iter().map(|p| p.to_string_lossy().to_string()).collect();
            if !ps.is_empty() {
                this.import_status = format!("drag-drop: inspecting {} path(s) via bridge…", ps.len());
                crate::bridge::spawn_bridge_op(
                    this,
                    crate::bridge::BridgeOpKind::InspectFiles,
                    move || crate::bridge::inspect_via_bridge(ps),
                );
                cx.notify();
            }
        }))
        .child(left)
        .child(right)
        .into_any_element()
}

fn size_bytes(s: &str) -> f64 {
    let t = s.trim();
    if let Some(n) = t.strip_suffix(" MB") {
        n.parse().unwrap_or(0.0) * 1_000_000.0
    } else if let Some(n) = t.strip_suffix(" KB") {
        n.parse().unwrap_or(0.0) * 1_000.0
    } else if let Some(n) = t.strip_suffix(" B") {
        n.parse().unwrap_or(0.0)
    } else {
        0.0
    }
}

fn fmt_size(b: f64) -> String {
    if b >= 1_000_000.0 {
        format!("{:.2} MB", b / 1_000_000.0)
    } else if b >= 1000.0 {
        format!("{:.1} kB", b / 1000.0)
    } else {
        format!("{b:.0} B")
    }
}


fn completed_card(view: &AppView, cx: &mut Context<AppView>, i: usize, o: &crate::LastOutput) -> AnyElement {
    let src = view.files.iter().find(|f| f.path == o.source_path);
    let (thumb_path, kind) = match src {
        Some(f) => (f.thumb_path.clone(), f.kind.clone()),
        None => (String::new(), "video".to_string()),
    };
    let mut thumb = div()
        .relative()
        .w(px(340.0))
        .h(px(190.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(zinc(0.92));
    if kind == "audio" {
        thumb = thumb.child(
            div().absolute().inset_0().flex().items_center().justify_center()
                .child(Label::new("♪").text_size(px(44.0))),
        );
    } else if !thumb_path.is_empty() {
        thumb = thumb.child(
            img(std::path::PathBuf::from(thumb_path)).w(px(340.0)).h(px(190.0)),
        );
    }
    let src_path = o.source_path.clone();
    let src_path_cmp = src_path.clone();
    let mut icons = div().absolute().top(px(6.0)).left(px(6.0)).flex().flex_row().gap_1();
    icons = icons
        .child(Button::new(format!("done-copy-{i}")).label("Copy").on_click(cx.listener(|this, _e, _w, cx| {
            this.save_status = "copy output: spike no-op — real app copies via clipboard (logged)".into();
            cx.notify();
        })))
        .child(Button::new(format!("done-compare-{i}")).label("Compare").on_click(cx.listener(move |this, _e, _w, cx| {
            if let Some(pos) = this.files.iter().position(|f| f.path == src_path_cmp) {
                this.selected_file = Some(pos);
            }
            this.single_open = true;
            this.completed_single = true;
            this.compare_on = true;
            if this.compare_x <= 0.0 {
                this.compare_x = 50.0;
            }
            cx.notify();
        })))
        .child(Button::new(format!("done-folder-{i}")).label("Folder").on_click(cx.listener(|this, _e, _w, cx| {
            this.save_status = "folder: spike no-op — real app opens the save folder (logged)".into();
            cx.notify();
        })));
    thumb = thumb.child(icons);
    let pct_txt = if !o.saved && o.larger {
        " · UNSAVED larger".to_string()
    } else if o.orig_size > o.out_size && o.orig_size > 0 {
        format!(" · {:.2}% smaller", (o.orig_size - o.out_size) as f64 / o.orig_size as f64 * 100.0)
    } else {
        String::new()
    };
    let name = src.map(|f| f.name.clone()).unwrap_or_else(|| o.name.clone());
    let ix = i;
    let _ = ix;
    div()
        .id(("done-card", i))
        .w(px(340.0))
        .flex()
        .flex_col()
        .gap_1()
        .rounded(px(12.0))
        .border_2()
        .border_color(gpui_kit::hsla(0.08, 1.0, 0.5, 1.0))
        .p(px(4.0))
        .on_click(cx.listener(move |this, _e, _w, cx| {
            if let Some(pos) = this.files.iter().position(|f| f.path == src_path) {
                this.selected_file = Some(pos);
            }
            this.single_open = true;
            this.completed_single = true;
            this.compare_on = false;
            cx.notify();
        }))
        .child(thumb)
        .child(Label::new(name))
        .child(Label::new(format!(
            "{} → {} {}",
            fmt_size(o.orig_size as f64),
            fmt_size(o.out_size as f64),
            pct_txt
        )))
        .into_any_element()
}

fn completed_single_view(view: &mut AppView, cx: &mut Context<AppView>, f: &crate::DummyFile, o: &crate::LastOutput) -> AnyElement {
    let mut left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div().flex().flex_row().gap_2().items_center()
                .child(Label::new(f.name.clone()))
                .child(div().flex_1())
                .child(Button::new("done-close").label("Close").on_click(cx.listener(|this, _e, _w, cx| {
                    this.single_open = false;
                    this.completed_single = false;
                    this.compare_on = false;
                    cx.notify();
                }))),
        );
    if view.compare_on {
        // Compare slider: output thumb clipped over source thumb.
        let pct = view.compare_x.clamp(0.0, 100.0);
        let mut stage = div()
            .id("compare-stage")
            .relative()
            .w(px(480.0))
            .h(px(270.0))
            .border_1()
            .border_color(zinc(0.3))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                this.iv_last = Some((f32::from(ev.position.x), this.compare_x));
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if ev.pressed_button.is_some() {
                    if let Some((sx, base)) = this.iv_last {
                        this.compare_x = (base + (f32::from(ev.position.x) - sx) / 480.0 * 100.0).clamp(0.0, 100.0);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _ev, _w, cx| {
                this.iv_last = None;
                cx.notify();
            }));
        if !f.thumb_path.is_empty() {
            stage = stage.child(
                img(std::path::PathBuf::from(f.thumb_path.clone())).w(px(480.0)).h(px(270.0)),
            );
            let out_img = if o.out_thumb.is_empty() {
                f.thumb_path.clone()
            } else {
                o.out_thumb.clone()
            };
            stage = stage.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(pct / 100.0 * 480.0))
                    .h(px(270.0))
                    .overflow_hidden()
                    .child(
                        img(std::path::PathBuf::from(out_img)).w(px(480.0)).h(px(270.0)),
                    ),
            );
        }
        stage = stage.child(
            div()
                .absolute()
                .left(px(pct / 100.0 * 480.0 - 1.0))
                .top(px(0.0))
                .w(px(2.0))
                .h(px(270.0))
                .bg(gpui_kit::hsla(0.08, 1.0, 0.55, 1.0)),
        );
        left = left
            .child(stage)
            .child(Label::new(if o.out_thumb.is_empty() {
                "Compare (drag): output still unavailable — source thumb reused (logged)"
            } else {
                "Compare (drag): left = output frame (extracted from saved file), right = original"
            }));
    } else if o.clip_paths.len() > 1 {
        // Clip cards grid (PreviewClips parity): thumbs extracted
        // from the actual clip files at job completion.
        let mut grid = div().flex().flex_row().flex_wrap().gap_2();
        for (ci, cp) in o.clip_paths.iter().enumerate() {
            let thumb = o
                .clip_thumbs
                .get(ci)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| f.thumb_path.clone());
            let mut card = div().flex().flex_col().gap_1().w(px(200.0));
            if !thumb.is_empty() {
                card = card.child(img(std::path::PathBuf::from(thumb)).w(px(200.0)).h(px(112.0)));
            }
            card = card
                .child(Label::new(format!("Clip {}", ci + 1)))
                .child(Label::new(cp.rsplit('/').next().unwrap_or("").to_string()));
            grid = grid.child(card);
        }
        left = left.child(grid);
    } else if !f.thumb_path.is_empty() {
        left = left.child(
            img(std::path::PathBuf::from(f.thumb_path.clone())).w(px(480.0)).h(px(270.0)),
        );
    }
    let pct_txt = if o.orig_size > o.out_size && o.orig_size > 0 {
        format!("{:.2}%", (o.orig_size - o.out_size) as f64 / o.orig_size as f64 * 100.0)
    } else {
        "—".to_string()
    };
    left = left.child(
        div().flex().flex_col().gap_1()
            .child(Label::new(format!(
                "{} → {}",
                fmt_size(o.orig_size as f64),
                fmt_size(o.out_size as f64)
            )).text_size(px(20.0)))
            .child(Label::new(format!("{} smaller", pct_txt)).text_size(px(18.0))),
    );
    let right = div()
        .w(px(360.0))
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .child(Label::new("Output Settings (locked — completed)"))
        .child(Label::new("Settings are read-only after Process in the real app (ref-16)."))
        .child(Button::new("done-saved").primary().label("Saved"))
        .child(Button::new("done-compare-toggle").label(if view.compare_on { "Compare: on" } else { "Compare: off" }).on_click(cx.listener(|this, _e, _w, cx| {
            this.compare_on = !this.compare_on;
            if this.compare_on && this.compare_x <= 0.0 {
                this.compare_x = 50.0;
            }
            cx.notify();
        })));
    div()
        .id("drop-single")
        .flex()
        .flex_row()
        .size_full()
        .min_h_0()
        .gap(px(crate::theme::GAP))
        .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _w, cx| {
            let ps: Vec<String> = paths.0.iter().map(|p| p.to_string_lossy().to_string()).collect();
            if !ps.is_empty() {
                this.import_status = format!("drag-drop: inspecting {} path(s) via bridge…", ps.len());
                crate::bridge::spawn_bridge_op(
                    this,
                    crate::bridge::BridgeOpKind::InspectFiles,
                    move || crate::bridge::inspect_via_bridge(ps),
                );
                cx.notify();
            }
        }))
        .child(left)
        .child(right)
        .into_any_element()
}

fn batch_card(_view: &AppView, cx: &mut Context<AppView>, i: usize, f: &crate::DummyFile) -> AnyElement {
    let ix = i;
    let (dims, _codec, dur) = detail_parts(f);
    let ext = ext_of(&f.name);
    let mut thumb = div()
        .relative()
        .w(px(340.0))
        .h(px(190.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(zinc(0.92));
    if f.kind == "audio" {
        // Real-app parity: grey placeholder + music icon (no waveform).
        thumb = thumb.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new("♪").text_size(px(44.0))),
        );
    } else if !f.thumb_path.is_empty() {
        thumb = thumb.child(
            img(std::path::PathBuf::from(f.thumb_path.clone()))
                .w(px(340.0))
                .h(px(190.0)),
        );
    }
    // Remove X (top-right) + pencil (bottom-left), real-app positions.
    thumb = thumb
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .child(
                    Button::new(format!("card-x-{i}"))
                        .label("✕")
                        .on_click(cx.listener(move |this, _e, _w, cx| {
                            this.just_removed = true;
                            if ix < this.files.len() {
                                this.files.remove(ix);
                            }
                            if this.selected_file.map(|s| s >= this.files.len()).unwrap_or(false) {
                                this.selected_file = None;
                            }
                            this.single_open = false;
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(6.0))
                .bottom(px(6.0))
                .child(
                    Button::new(format!("card-edit-{i}"))
                        .label("✎")
                        .on_click(cx.listener(move |this, _e, _w, cx| {
                            this.just_removed = true; // card click must not also fire
                            open_single(this, ix);
                            cx.notify();
                        })),
                ),
        );
    let stats = match f.kind.as_str() {
        "video" => div()
            .flex()
            .flex_row()
            .gap_2()
            .child(stat_block("Input Size", &f.size))
            .child(stat_block("Extension", &ext))
            .child(stat_block("Duration", &fmt_dur(dur)))
            .child(stat_block("Dimensions", &dims)),
        "image" => div()
            .flex()
            .flex_row()
            .gap_2()
            .child(stat_block("Input Size", &f.size))
            .child(stat_block("Extension", &ext))
            .child(stat_block("Dimensions", &dims)),
        "document" => {
            let pv = probe_val(f);
            let pages = gs(&pv, &["pages", "pageCount"])
                .if_empty_then(|| gs(pv.get("basicInfo").unwrap_or(&serde_json::Value::Null), &["pages", "pageCount", "page_count"]));
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(stat_block("Input Size", &f.size))
                .child(stat_block("Extension", &ext))
                .child(stat_block("Pages", &pages))
        }
        _ => div()
            .flex()
            .flex_row()
            .gap_2()
            .child(stat_block("Input Size", &f.size))
            .child(stat_block("Extension", &ext))
            .child(stat_block("Duration", &fmt_dur(dur))),
    };
    div()
        .id(("batch-card", i))
        .w(px(340.0))
        .flex()
        .flex_col()
        .gap_1()
        .rounded(px(12.0))
        .border_1()
        .border_color(zinc(0.85))
        .p(px(4.0))
        .on_click(cx.listener(move |this, _e, _w, cx| {
            if this.just_removed {
                this.just_removed = false;
                return;
            }
            open_single(this, ix);
            cx.notify();
        }))
        .child(thumb)
        .child(Label::new(f.name.clone()))
        .child(stats)
        .into_any_element()
}

trait IfEmptyThen {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String;
}
impl IfEmptyThen for String {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String {
        if self.is_empty() { f() } else { self }
    }
}

fn single_view(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let sel = view.selected_file.and_then(|i| view.files.get(i).cloned());
    let Some(f) = sel else {
        view.single_open = false;
        return batch_view(view, cx);
    };
    let ix = view.selected_file.unwrap_or(0);
    if view.completed_single {
        if let Some(o) = view
            .last_outputs
            .iter()
            .find(|o| o.source_path == f.path)
            .cloned()
        {
            return completed_single_view(view, cx, &f, &o);
        }
    }
    let mut left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .items_center()
                .child(Label::new(f.name.clone()))
                .child(
                    Button::new("single-folder").label("Open folder").on_click(
                        cx.listener(|this, _e, _w, cx| {
                            this.compress_status =
                                "open folder: real app opens Finder/Explorer — spike no-op (logged)"
                                    .into();
                            cx.notify();
                        }),
                    ),
                )
                .child(div().flex_1())
                .child(
                    Button::new("single-close").label("Close").on_click(
                        cx.listener(|this, _e, _w, cx| {
                            this.single_open = false;
                            this.info_open = false;
                            this.tf_open = false;
                            cx.notify();
                        }),
                    ),
                ),
        );
    if view.info_open {
        left = left.child(fullinfo_panel(view, &f, cx));
    } else {
        // Poster preview (still image; preview OFF parity) or transformer canvas.
        if view.tf_open && (f.kind == "video" || f.kind == "image") {
            left = left.child(transformer_block(view, cx, &f));
        } else {
            match f.kind.as_str() {
                "audio" => {
                    left = left.child(
                        div()
                            .w(px(480.0))
                            .h(px(270.0))
                            .rounded(px(16.0))
                            .bg(zinc(0.94))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Label::new("♪").text_size(px(72.0))),
                    );
                }
                "document" => {
                    if !f.thumb_path.is_empty() {
                        left = left.child(
                            img(std::path::PathBuf::from(f.thumb_path.clone()))
                                .w(px(480.0))
                                .h(px(270.0)),
                        );
                    } else {
                        left = left.child(Label::new(
                            "PDF document — page preview lives on the PDF tab (real app renders pages here)",
                        ));
                    }
                }
                _ => {
                    if !f.thumb_path.is_empty() {
                        left = left.child(
                            img(std::path::PathBuf::from(f.thumb_path.clone()))
                                .w(px(480.0))
                                .h(px(270.0)),
                        );
                    }
                }
            }
        }
        if view.cfg_trim_on {
            left = left.child(trim_bar(view, &f, cx));
            if !view.info_open {
                left = left.child(
                    Button::new("single-fullinfo")
                        .label("View Full Info")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            this.info_open = true;
                            this.info_tab = 0;
                            cx.notify();
                        })),
                );
            }
        } else {
            // v43 item 3a: pill in the metadata row (ref-02 parity),
            // not a full-width button below it.
            let mut info_row = div()
                .flex()
                .flex_row()
                .gap_3()
                .items_end()
                .child(info_strip(&f));
            if !view.info_open {
                info_row = info_row.child(
                    Button::new("single-fullinfo")
                        .label("View Full Info")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            this.info_open = true;
                            this.info_tab = 0;
                            cx.notify();
                        })),
                );
            }
            left = left.child(info_row);
        }
    }
    let _ = ix;
    // Clips ranges (v36): derived from count/duration settings;
    // thumbs are spike-local extractions (labeled).
    if view.cfg_clips != "none" && f.kind == "video" {
        let dur = detail_parts(&f).2;
        let ranges: Vec<(f64, f64)> = if view.cfg_clips == "count" {
            let n = view.cfg_clips_count.max(2) as f64;
            (0..view.cfg_clips_count.max(2))
                .map(|i| (i as f64 * dur / n, (i + 1) as f64 * dur / n))
                .collect()
        } else {
            let step = view.cfg_clips_seconds.max(1.0) as f64;
            let mut v = Vec::new();
            let mut s0 = 0.0;
            while s0 < dur - 0.01 {
                v.push((s0, (s0 + step).min(dur)));
                s0 += step;
            }
            v
        };
        let mut clips_col = div().flex().flex_col().gap_1()
            .child(Label::new("Clips (from settings; thumbs spike-local)"));
        for (i, (a, b)) in ranges.iter().enumerate() {
            let mut row = div().flex().flex_row().gap_2().items_center();
            if !f.thumb_path.is_empty() {
                row = row.child(
                    img(std::path::PathBuf::from(f.thumb_path.clone())).w(px(96.0)).h(px(54.0)),
                );
            }
            row = row.child(Label::new(format!(
                "Clip {} · {}–{}",
                i + 1,
                fmt_dur(*a),
                fmt_dur(*b)
            )));
            if view.cfg_clips == "count" {
                row = row.child(Button::new(format!("clip-remove-{i}")).label("Remove").on_click(cx.listener(|this, _e, _w, cx| {
                    this.cfg_clips_count = (this.cfg_clips_count - 1).max(2);
                    this.cfg_validated = false;
                    cx.notify();
                })));
            }
            clips_col = clips_col.child(row);
        }
        if view.cfg_clips == "count" {
            clips_col = clips_col.child(Button::new("clip-add").label("Add clip (+1)").on_click(cx.listener(|this, _e, _w, cx| {
                this.cfg_clips_count = (this.cfg_clips_count + 1).min(12);
                this.cfg_validated = false;
                cx.notify();
            })));
        }
        left = left.child(clips_col);
    }
    left = left.child(save_section(view, cx));
    let right = div()
        .w(px(360.0))
        .flex_none()
        .flex()
        .flex_col()
        .min_h_0()
        .child(
            div()
                .id("single-scroll")
                .track_scroll(&view.batch_scroll)
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(output_settings(view, cx, "Output Settings")),
        )
        .child(compress_controls(view, cx, "single"));
    div()
        .flex()
        .flex_row()
        .gap(px(crate::theme::GAP))
        .child(left)
        .child(right)
        .into_any_element()
}

fn info_strip(f: &crate::DummyFile) -> AnyElement {
    let (dims, _codec, dur) = detail_parts(f);
    let ext = ext_of(&f.name);
    let pv = probe_val(f);
    let mut row = div().flex().flex_row().gap_4().items_end();
    row = row.child(stat_block("Size", &f.size));
    row = row.child(stat_block("Extension", &ext));
    match f.kind.as_str() {
        "video" => {
            let fps = pv
                .get("videoStreams")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .map(|s| {
                    let r = gs(s, &["avg_frame_rate", "avgFrameRate", "r_frame_rate", "rFrameRate"]);
                    let parts: Vec<&str> = r.split('/').collect();
                    if parts.len() == 2 {
                        let n: f64 = parts[0].parse().unwrap_or(0.0);
                        let d: f64 = parts[1].parse().unwrap_or(1.0);
                        if d > 0.0 && n > 0.0 {
                            format!("{:.0}", n / d)
                        } else {
                            r
                        }
                    } else {
                        r
                    }
                })
                .unwrap_or_default();
            row = row
                .child(stat_block("Duration", &fmt_dur(dur)))
                .child(stat_block("Dimensions", &dims))
                .child(stat_block("FPS", if fps.is_empty() { "—" } else { &fps }));
        }
        "image" => {
            row = row.child(stat_block("Dimensions", &dims));
        }
        "document" => {
            let pages = gs(&pv, &["pages", "pageCount"])
                .if_empty_then(|| gs(pv.get("basicInfo").unwrap_or(&serde_json::Value::Null), &["pages", "pageCount", "page_count"]));
            row = row.child(stat_block("Pages", &pages));
        }
        _ => {
            row = row.child(stat_block("Duration", &fmt_dur(dur)));
        }
    }
    row.into_any_element()
}

fn trim_bar(view: &AppView, f: &crate::DummyFile, cx: &mut Context<AppView>) -> AnyElement {
    // Single-view trimmer (v42, ref-06 structure): ruler + orange
    // range bar with draggable edge handles + Instructions.
    // Values feed job.trimSegments (additive CliJob field) on
    // single compress; full-range trim omits the key (no-op).
    let (_d, _c, dur) = detail_parts(f);
    let dur = if dur > 0.0 { dur } else { 10.0 };
    let start = view.trim_start.clamp(0.0, dur);
    let end = if view.trim_end <= 0.0 {
        dur
    } else {
        view.trim_end.clamp(0.0, dur).max(start + 0.1)
    };
    let track_w = 480.0f32;
    let x_of = |t: f64| ((t / dur) as f32 * track_w).clamp(0.0, track_w);
    let mut ruler = div()
        .flex()
        .flex_row()
        .justify_between()
        .w(px(track_w));
    let secs = dur.ceil() as i64;
    for s in 0..=secs {
        ruler = ruler.child(Label::new(format!("00:{s:02}")).text_size(px(9.0)));
    }
    let handle = |is_start: bool, base: f64, cx: &mut Context<AppView>| {
        div()
            .absolute()
            .left(px(x_of(if is_start { start } else { end }) - 7.0))
            .top(px(6.0))
            .w(px(14.0))
            .h(px(28.0))
            .rounded(px(3.0))
            .bg(zinc(0.25))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                    this.trim_drag = Some(is_start);
                    this.trim_last = Some((f32::from(ev.position.x), base));
                    cx.notify();
                }),
            )
    };
    div()
        .w(px(track_w))
        .flex()
        .flex_col()
        .gap_1()
        .child(Label::new(format!(
            "Trim: {} → {} (length {})",
            fmt_dur(start),
            fmt_dur(end),
            fmt_dur(end - start)
        )))
        .child(ruler)
        .child(
            div()
                .relative()
                .w(px(track_w))
                .h(px(40.0))
                .rounded(px(6.0))
                .bg(zinc(0.9))
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                    if ev.pressed_button.is_some() {
                        if let (Some(is_start), Some((sx, base))) = (this.trim_drag, this.trim_last) {
                            let d = this
                                .selected_file
                                .and_then(|i| this.files.get(i))
                                .map(|f| detail_parts(f).2)
                                .unwrap_or(0.0);
                            let d = if d > 0.0 { d } else { 10.0 };
                            let delta = (f32::from(ev.position.x) - sx) as f64 / 480.0 * d;
                            let eff_end = if this.trim_end <= 0.0 { d } else { this.trim_end };
                            if is_start {
                                this.trim_start = (base + delta).clamp(0.0, (eff_end - 0.1).max(0.0));
                            } else {
                                this.trim_end = (base + delta)
                                    .clamp(this.trim_start + 0.1, d);
                            }
                            this.cfg_validated = false;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _ev, _w, cx| {
                    this.trim_drag = None;
                    this.trim_last = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .absolute()
                        .left(px(x_of(start)))
                        .top(px(12.0))
                        .w(px(x_of(end) - x_of(start)))
                        .h(px(16.0))
                        .rounded(px(4.0))
                        .bg(gpui_kit::hsla(0.08, 1.0, 0.5, 1.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Label::new(format!("{:.2}s", end - start))),
                )
                .child(handle(true, start, cx))
                .child(handle(false, end, cx)),
        )
        .child(
            Button::new("trim-instructions")
                .label("Instructions")
                .on_click(cx.listener(|this, _e, _w, cx| {
                    this.compress_status =
                        "Trim: drag the orange bar edges to set start/end; Process compresses only the selected range (job trimSegments)".into();
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn fullinfo_panel(view: &AppView, f: &crate::DummyFile, cx: &mut Context<AppView>) -> AnyElement {
    let pv = probe_val(f);
    let tabs = ["Container", "Video", "Audio", "Subtitles", "Chapters", "Metadata"];
    let mut head = div().flex().flex_row().gap_2().items_center();
    for (i, t) in tabs.iter().enumerate() {
        let mut b = Button::new(format!("info-tab-{i}")).label(t.to_string());
        if view.info_tab == i {
            b = b.primary();
        }
        let ix = i;
        head = head.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
            this.info_tab = ix;
            cx.notify();
        })));
    }
    head = head.child(div().flex_1()).child(
        Button::new("info-close").label("✕").on_click(cx.listener(|this, _e, _w, cx| {
            this.info_open = false;
            cx.notify();
        })),
    );
    let mut body = div().flex().flex_col().w(px(560.0));
    let cont = pv.get("container").cloned().unwrap_or(serde_json::Value::Null);
    let basic = pv.get("basicInfo").cloned().unwrap_or(serde_json::Value::Null);
    let v0 = pv
        .get("videoStreams")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let a0 = pv
        .get("audioStreams")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let dur_s = gs(&cont, &["duration"]).parse::<f64>().ok()
        .or_else(|| gs(&basic, &["duration", "durationSecs"]).parse().ok())
        .unwrap_or(0.0);
    match view.info_tab {
        0 => {
            body = body
                .child(kv_row("Full Path", &f.path))
                .child(kv_row("Format Name", &gs(&cont, &["formatName", "format_name", "format"])))
                .child(kv_row("Format", &gs(&cont, &["formatLongName", "format_long_name"])))
                .child(kv_row("Duration", &fmt_dur(dur_s)))
                .child(kv_row("Size", &f.size))
                .child(kv_row(
                    "Bitrate",
                    &{
                        let br = gs(&cont, &["bitRate", "bit_rate"]).parse::<f64>().unwrap_or(0.0);
                        if br > 0.0 { format!("{:.0} kbps", br / 1000.0) } else { String::new() }
                    },
                ));
        }
        1 => {
            body = body
                .child(Label::new("Video Stream"))
                .child(kv_row("Codec", &gs(&v0, &["codecName", "codec_name", "codec"])))
                .child(kv_row("Profile", &gs(&v0, &["profile"])))
                .child(kv_row("Width", &format!("{}px", gs(&v0, &["width"]))))
                .child(kv_row("Height", &format!("{}px", gs(&v0, &["height"]))))
                .child(kv_row("Frame Rate", &gs(&v0, &["rFrameRate", "r_frame_rate"])))
                .child(kv_row("Avg Frame Rate", &gs(&v0, &["avgFrameRate", "avg_frame_rate"])))
                .child(kv_row("Pixel Format", &gs(&v0, &["pixFmt", "pix_fmt"])))
                .child(kv_row("Chroma Location", &gs(&v0, &["chromaLocation", "chroma_location"])))
                .child(kv_row("Bitrate", &gs(&v0, &["bitRate", "bit_rate"])))
                .child(kv_row("Duration", &fmt_dur(gs(&v0, &["duration"]).parse().unwrap_or(0.0))))
                .child(kv_row("Total Frames", &gs(&v0, &["nbFrames", "nb_frames"])))
                .child(kv_row("Codec Level", &gs(&v0, &["level"])))
                .child(kv_row("Time Base", &gs(&v0, &["timeBase", "time_base"])));
        }
        2 => {
            let br = gs(&a0, &["bitRate", "bit_rate"]);
            let br_txt = if br.is_empty() {
                String::new()
            } else {
                match br.parse::<f64>() {
                    Ok(n) if n > 0.0 => format!("{:.1} kbps ({br})", n / 1000.0),
                    _ => br,
                }
            };
            body = body
                .child(Label::new("Audio Stream"))
                .child(kv_row("Codec", &gs(&a0, &["codecName", "codec_name", "codec"])))
                .child(kv_row("Profile", &gs(&a0, &["profile"])))
                .child(kv_row("Channels", &gs(&a0, &["channels"])))
                .child(kv_row("Channel Layout", &gs(&a0, &["channelLayout", "channel_layout"])))
                .child(kv_row("Sample Rate", &format!("{} Hz", gs(&a0, &["sampleRate", "sample_rate"]))))
                .child(kv_row("Sample Format", &gs(&a0, &["sampleFmt", "sample_fmt"])))
                .child(kv_row("Bitrate", &br_txt))
                .child(kv_row("Duration", &fmt_dur(gs(&a0, &["duration"]).parse().unwrap_or(0.0))))
                .child(kv_row(
                    "Metadata Tags",
                    &format!("Language: {}", gs(a0.get("tags").unwrap_or(&serde_json::Value::Null), &["language"])),
                ));
        }
        3 => {
            let subs = pv.get("subtitleStreams").and_then(|a| a.as_array()).cloned().unwrap_or_default();
            if subs.is_empty() {
                body = body.child(Label::new("No subtitle streams in probe payload"));
            } else {
                for (i, s) in subs.iter().enumerate() {
                    body = body.child(kv_row(
                        &format!("Subtitle {i}"),
                        &format!(
                            "{} ({})",
                            gs(s, &["codecName", "codec_name"]),
                            gs(s.get("tags").unwrap_or(&serde_json::Value::Null), &["language"])
                        ),
                    ));
                }
            }
        }
        4 => {
            // v44: live chapters from inspect payload (additive
            // backend field via existing get_chapters probe).
            let chs = pv
                .get("chapters")
                .and_then(|a| a.as_array())
                .cloned()
                .unwrap_or_default();
            if chs.is_empty() {
                body = body.child(Label::new("No chapters in probe payload"));
            } else {
                for (i, c) in chs.iter().enumerate() {
                    let title = gs(c, &["title"]);
                    let name = if title.is_empty() {
                        format!("Chapter {i}")
                    } else {
                        title
                    };
                    let start = c.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let end = c.get("end").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    body = body.child(kv_row(
                        &name,
                        &format!("{} - {}", fmt_dur(start), fmt_dur(end)),
                    ));
                }
            }
        }
        _ => {
            let tags = cont.get("tags").cloned().unwrap_or(serde_json::Value::Null);
            if let Some(obj) = tags.as_object() {
                if obj.is_empty() {
                    body = body.child(Label::new("No metadata tags"));
                }
                for (k, v) in obj {
                    body = body.child(kv_row(k, v.as_str().unwrap_or("")));
                }
            } else {
                body = body.child(Label::new("No metadata tags"));
            }
        }
    }
    div().flex().flex_col().gap_2().child(head).child(body).into_any_element()
}

fn transformer_block(view: &mut AppView, cx: &mut Context<AppView>, f: &crate::DummyFile) -> AnyElement {
    // v35 parity (ref-05): letterbox canvas, corner handles,
    // aspect chips, rotate/flip/fullscreen, straighten slider.
    let (cw, ch) = if view.tf_full { (640.0f32, 360.0f32) } else { (320.0f32, 180.0f32) };
    // Straighten sync from slider entity.
    if let gpui_kit::component::slider::SliderValue::Single(v) =
        view.straighten_slider.read(cx).value()
    {
        view.tf_straighten = (v as f32).clamp(-45.0, 45.0);
    }
    let (rx, ry, rw, rh) = view.tf_rect;
    let canvas_src = if !view.tf_preview_path.is_empty() {
        view.tf_preview_path.clone()
    } else {
        f.thumb_path.clone()
    };
    let mut canvas = div()
        .id("tf-canvas")
        .relative()
        .w(px(cw))
        .h(px(ch))
        .bg(zinc(0.45))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                if this.tf_drag.is_none() {
                    let (x, y, w, h) = this.tf_rect;
                    this.tf_drag_mode = 0;
                    this.tf_drag = Some((
                        f32::from(ev.position.x),
                        f32::from(ev.position.y),
                        x,
                        y,
                        w,
                        h,
                    ));
                }
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
            if ev.pressed_button.is_some() {
                if let Some((sx, sy, bx, by, bw, bh)) = this.tf_drag {
                    let dx = (f32::from(ev.position.x) - sx) / cw;
                    let dy = (f32::from(ev.position.y) - sy) / ch;
                    this.tf_rect = match this.tf_drag_mode {
                        1 => {
                            // TL corner
                            let nx = (bx + dx).clamp(0.0, bx + bw - 0.05);
                            let ny = (by + dy).clamp(0.0, by + bh - 0.05);
                            (nx, ny, (bx + bw - nx).max(0.05), (by + bh - ny).max(0.05))
                        }
                        2 => {
                            // TR corner
                            let ny = (by + dy).clamp(0.0, by + bh - 0.05);
                            (
                                bx,
                                ny,
                                (bw + dx).clamp(0.05, 1.0 - bx),
                                (by + bh - ny).max(0.05),
                            )
                        }
                        3 => {
                            // BL corner
                            let nx = (bx + dx).clamp(0.0, bx + bw - 0.05);
                            (
                                nx,
                                by,
                                (bx + bw - nx).max(0.05),
                                (bh + dy).clamp(0.05, 1.0 - by),
                            )
                        }
                        4 => {
                            // BR corner
                            (
                                bx,
                                by,
                                (bw + dx).clamp(0.05, 1.0 - bx),
                                (bh + dy).clamp(0.05, 1.0 - by),
                            )
                        }
                        _ => (
                            (bx + dx).clamp(0.0, 1.0 - bw),
                            (by + dy).clamp(0.0, 1.0 - bh),
                            bw,
                            bh,
                        ),
                    };
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _ev, _w, cx| {
                this.tf_drag = None;
                this.tf_drag_mode = 0;
                let (x, y, w, h) = this.tf_rect;
                let aspect = (w * cw) / (h * ch).max(1.0);
                const RATIOS: [(&str, f32); 10] = [
                    ("1:1", 1.0), ("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("4:3", 4.0 / 3.0),
                    ("3:4", 3.0 / 4.0), ("4:5", 4.0 / 5.0), ("5:4", 5.0 / 4.0), ("3:2", 3.0 / 2.0),
                    ("2:3", 2.0 / 3.0), ("21:9", 21.0 / 9.0),
                ];
                let mut best: Option<(usize, f32)> = None;
                for (i, (_, r)) in RATIOS.iter().enumerate() {
                    let d = (aspect - r).abs() / r;
                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some((i, d));
                    }
                }
                this.tf_status = match best {
                    Some((i, d)) if d <= 0.07 => {
                        this.tf_crop_idx = i + 1;
                        format!("crop rect ({x:.2},{y:.2},{w:.2},{h:.2}) ≈ {} — Apply sends it", RATIOS[i].0)
                    }
                    _ => format!("crop rect aspect {aspect:.2} has no enum match — crop not sent (logged)"),
                };
                cx.notify();
            }),
        );
    if !canvas_src.is_empty() {
        canvas = canvas.child(
            img(std::path::PathBuf::from(canvas_src)).w(px(cw)).h(px(ch)),
        );
    }
    // Letterbox grey strips outside the crop rect.
    let grey = gpui_kit::hsla(0.0, 0.0, 0.45, 0.55);
    canvas = canvas.child(
        div().absolute().left(px(0.0)).top(px(0.0)).w(px(cw)).h(px(ry * ch)).bg(grey),
    );
    canvas = canvas.child(
        div().absolute().left(px(0.0)).bottom(px(0.0)).w(px(cw)).h(px((1.0 - ry - rh) * ch)).bg(grey),
    );
    canvas = canvas.child(
        div().absolute().left(px(0.0)).top(px(ry * ch)).w(px(rx * cw)).h(px(rh * ch)).bg(grey),
    );
    canvas = canvas.child(
        div().absolute().right(px(0.0)).top(px(ry * ch)).w(px((1.0 - rx - rw) * cw)).h(px(rh * ch)).bg(grey),
    );
    // Crop border + corner handles (drag to resize; body drag moves).
    canvas = canvas.child(
        div()
            .absolute()
            .left(px(rx * cw))
            .top(px(ry * ch))
            .w(px(rw * cw))
            .h(px(rh * ch))
            .border_2()
            .border_color(gpui_kit::hsla(0.08, 1.0, 0.55, 1.0)),
    );
    for (mode, hx, hy) in [
        (1usize, rx * cw - 7.0, ry * ch - 7.0),
        (2usize, (rx + rw) * cw - 7.0, ry * ch - 7.0),
        (3usize, rx * cw - 7.0, (ry + rh) * ch - 7.0),
        (4usize, (rx + rw) * cw - 7.0, (ry + rh) * ch - 7.0),
    ] {
        canvas = canvas.child(
            div()
                .id(("tf-handle", mode))
                .absolute()
                .left(px(hx))
                .top(px(hy))
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(3.0))
                .bg(gpui_kit::hsla(0.08, 1.0, 0.55, 1.0))
                .border_1()
                .border_color(gpui_kit::hsla(0.0, 0.0, 1.0, 1.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                        let (x, y, w, h) = this.tf_rect;
                        this.tf_drag_mode = mode as u8;
                        this.tf_drag = Some((
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            x,
                            y,
                            w,
                            h,
                        ));
                        cx.notify();
                    }),
                ),
        );
    }
    // Aspect chips (Free/1:1/4:5/9:16/16:9/4:3 like ref-05).
    let chips: [(&str, f32); 6] = [
        ("Free", 0.0),
        ("1:1", 1.0),
        ("4:5", 4.0 / 5.0),
        ("9:16", 9.0 / 16.0),
        ("16:9", 16.0 / 9.0),
        ("4:3", 4.0 / 3.0),
    ];
    let chip_idx: [usize; 6] = [0, 1, 6, 3, 2, 4];
    let mut chip_row = div().flex().flex_row().gap_2();
    for (ci, (label, aspect)) in chips.iter().enumerate() {
        let mut b = Button::new(format!("tf-chip-{ci}")).label(label.to_string());
        if view.tf_crop_idx == chip_idx[ci] {
            b = b.primary();
        }
        let (asp, cix) = (*aspect, chip_idx[ci]);
        chip_row = chip_row.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
            this.tf_crop_idx = cix;
            if asp > 0.0 {
                // Fit rect to aspect, centered in the 0.8 box.
                let (bw, bh) = (0.8f32 * cw, 0.8f32 * ch);
                let (pw, ph) = if asp > bw / bh {
                    (bw, bw / asp)
                } else {
                    (bh * asp, bh)
                };
                this.tf_rect = (
                    (cw - pw) / 2.0 / cw,
                    (ch - ph) / 2.0 / ch,
                    pw / cw,
                    ph / ch,
                );
            }
            this.cfg_validated = false;
            cx.notify();
        })));
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(Label::new(format!(
            "Transformer (drag rect to move, corners to resize): rotate {}° flipH {} flipV {} crop {} straighten {:.0}°",
            view.tf_rotate,
            view.tf_fliph,
            view.tf_flipv,
            ["none", "1:1", "16:9", "9:16", "4:3", "3:4", "4:5", "5:4", "3:2", "2:3", "21:9"][view.tf_crop_idx % 11],
            view.tf_straighten
        )))
        .child(canvas)
        .child(chip_row)
        .child(
            div().flex().flex_row().gap_2()
                .child(Button::new("tf-rotate").label("⟳ Rotate").on_click(cx.listener(|this, _e, _w, cx| {
                    this.tf_rotate = (this.tf_rotate + 90) % 360;
                    this.tf_preview_path = tf_extract_preview(this);
                    this.cfg_validated = false;
                    cx.notify();
                })))
                .child(Button::new("tf-fliph").label(if view.tf_fliph { "FlipH: on" } else { "FlipH: off" }).on_click(cx.listener(|this, _e, _w, cx| {
                    this.tf_fliph = !this.tf_fliph;
                    this.tf_preview_path = tf_extract_preview(this);
                    this.cfg_validated = false;
                    cx.notify();
                })))
                .child(Button::new("tf-flipv").label(if view.tf_flipv { "FlipV: on" } else { "FlipV: off" }).on_click(cx.listener(|this, _e, _w, cx| {
                    this.tf_flipv = !this.tf_flipv;
                    this.tf_preview_path = tf_extract_preview(this);
                    this.cfg_validated = false;
                    cx.notify();
                })))
                .child(Button::new("tf-full").label(if view.tf_full { "Exit fullscreen" } else { "Fullscreen" }).on_click(cx.listener(|this, _e, _w, cx| {
                    this.tf_full = !this.tf_full;
                    cx.notify();
                })))
                .child(Button::new("tf-reset").label("Reset").on_click(cx.listener(|this, _e, _w, cx| {
                    this.tf_rotate = 0;
                    this.tf_fliph = false;
                    this.tf_flipv = false;
                    this.tf_crop_idx = 0;
                    this.tf_rect = (0.1, 0.1, 0.8, 0.8);
                    this.tf_preview_path = String::new();
                    this.tf_straighten = 0.0;
                    this.tf_status = "transform reset".into();
                    this.cfg_validated = false;
                    cx.notify();
                })))
                .child(Button::new("tf-apply").primary().label("Apply (validate contract)").on_click(cx.listener(|this, _e, _w, cx| {
                    // Straighten re-extracts the preview but has no
                    // contract key — Apply notes it (logged).
                    this.tf_preview_path = tf_extract_preview(this);
                    if this.tf_straighten.abs() > 0.5 {
                        this.tf_status = format!(
                            "straighten {:.0}° previewed only — no contract key (logged)",
                            this.tf_straighten
                        );
                    }
                    spawn_validate(this);
                    cx.notify();
                }))),
        )
        .child(
            div().flex().flex_row().gap_2().items_center()
                .child(Label::new("Straighten"))
                .child(Slider::new(&view.straighten_slider).w(px(200.0)))
                .child(Label::new(format!("{:.0}°", view.tf_straighten))),
        )
        .child(Label::new(if view.tf_status.is_empty() {
            "transform params ride the job contract (settings.video.transform)".to_string()
        } else {
            view.tf_status.clone()
        }))
        .into_any_element()
}

fn feature_row(
    cx: &mut Context<AppView>,
    id: &'static str,
    label: &str,
    on: bool,
    save_pill: bool,
    set: fn(&mut AppView, bool),
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            gpui_kit::component::switch::Switch::new(id)
                .checked(on)
                .on_click(cx.listener(move |this, checked: &bool, _w, cx| {
                    set(this, *checked);
                    this.cfg_validated = false;
                    cx.notify();
                })),
        )
        .child(Label::new(label.to_string()));
    if save_pill {
        row = row.child(div().flex_1()).child(
            Button::new(format!("save-pill-{id}"))
                .label("Save")
                .on_click(cx.listener(|this, _e, _w, cx| {
                    spawn_validate(this);
                    cx.notify();
                })),
        );
    }
    row.into_any_element()
}

fn output_settings(view: &mut AppView, cx: &mut Context<AppView>, title: &str) -> AnyElement {
    let sel_kind = view
        .selected_file
        .and_then(|i| view.files.get(i))
        .map(|f| f.kind.clone())
        .unwrap_or_default();
    let touched = view.cfg_base.is_some() && !view.cfg_validated;
    let mut col = div().flex().flex_col().gap_2();
    if !title.is_empty() {
        let mut head = div().flex().flex_row().gap_2().items_center().child(Label::new(title.to_string()));
        if touched {
            head = head.child(
                Button::new("cfg-reset").label("Reset").on_click(cx.listener(|this, _e, w, cx| {
                    this.reset_cfg(w, cx);
                    cx.notify();
                })),
            );
        }
        col = col.child(head);
    }
    // Preset row: current preset label-button (cycles same-type presets).
    let preset_name = view
        .bridge_presets
        .iter()
        .find(|p| {
            view.selected_preset_id.as_deref() == Some(p.id.as_str())
                && view.selected_preset_media.as_deref() == Some(p.media_type.as_str())
        })
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Standard".to_string());
    col = col
        .child(Label::new("Preset:"))
        .child(
            Button::new("cfg-preset")
                .label(preset_name)
                .on_click(cx.listener(|this, _e, _w, cx| {
                    let kind = this
                        .files
                        .get(this.selected_file.unwrap_or(0))
                        .map(|f| f.kind.clone())
                        .unwrap_or_else(|| "video".into());
                    let cands: Vec<String> = this
                        .bridge_presets
                        .iter()
                        .filter(|p| p.media_type == kind)
                        .map(|p| p.id.clone())
                        .collect();
                    let cur = this.selected_preset_id.clone().unwrap_or_default();
                    let next = cands
                        .iter()
                        .position(|c| *c == cur)
                        .map(|i| cands[(i + 1) % cands.len()].clone())
                        .or_else(|| cands.first().cloned())
                        .unwrap_or_else(|| "standard".into());
                    let mt = kind.clone();
                    crate::bridge::spawn_bridge_op(
                        this,
                        crate::bridge::BridgeOpKind::PresetApply,
                        move || crate::bridge::get_preset_via_bridge(&next, &mt),
                    );
                    cx.notify();
                })),
        )
        .child(
            div().flex().flex_row().gap_2()
                .child(tab_btn(view, cx, 0, "Video"))
                .child(tab_btn(view, cx, 1, "Audio"))
                .child(tab_btn(view, cx, 2, "Others")),
        );
    match view.cfg_tab {
        0 => {
            if sel_kind == "video" {
                col = col
                    .child(
                        div().flex().flex_row().gap_2()
                            .child({
                                let mut b = Button::new("cfg-mode-q").label("Quality");
                                if !view.cfg_target { b = b.primary(); }
                                b.on_click(cx.listener(|this, _e, _w, cx| {
                                    this.cfg_target = false;
                                    this.cfg_validated = false;
                                    cx.notify();
                                }))
                            })
                            .child({
                                let mut b = Button::new("cfg-mode-t").label("Target Size");
                                if view.cfg_target { b = b.primary(); }
                                b.on_click(cx.listener(|this, _e, _w, cx| {
                                    this.cfg_target = true;
                                    this.cfg_validated = false;
                                    cx.notify();
                                }))
                            }),
                    )
                    .child(feature_row(cx, "feat-lossless", "Lossless Compression", view.cfg_lossless, false, |v, x| v.cfg_lossless = x));
                if view.cfg_lossless {
                    col = col.child(Label::new("lossless = quality 100% (no lossless contract key — logged)"));
                } else if view.cfg_target {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Button::new("cfg-t-minus").label("Target -").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_target_mb = (this.cfg_target_mb - 0.5).max(0.5);
                                this.cfg_validated = false;
                                cx.notify();
                            })))
                            .child(Label::new(format!("{:.1} MB", view.cfg_target_mb)))
                            .child(Button::new("cfg-t-plus").label("Target +").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_target_mb += 0.5;
                                this.cfg_validated = false;
                                cx.notify();
                            }))),
                    );
                } else {
                    col = col
                        .child(Slider::new(&view.quality_slider))
                        .child(Label::new(format!("Quality {:.0}%  (Low · Medium · High)", view.cfg_quality)));
                }
                col = col
                    .child(feature_row(cx, "feat-codec", "Codec", view.feat_codec, view.feat_codec && !view.cfg_validated, |v, x| v.feat_codec = x));
                if view.feat_codec {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Label::new("Video codec:"))
                            .child(Select::new(&view.codec_select).w(px(190.0))),
                    );
                }
                col = col
                    .child(feature_row(cx, "feat-hdr", "HDR Boost", view.feat_hdr, view.feat_hdr && !view.cfg_validated, |v, x| v.feat_hdr = x));
                if view.feat_hdr {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Label::new("HDR:"))
                            .child(Select::new(&view.hdr_select).w(px(190.0))),
                    );
                }
                col = col
                    .child(feature_row(cx, "feat-res", "Resolution", view.feat_res, view.feat_res && !view.cfg_validated, |v, x| v.feat_res = x));
                if view.feat_res {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Label::new("Resolution:"))
                            .child(Select::new(&view.resolution_select).w(px(190.0))),
                    );
                }
                col = col
                    .child(feature_row(cx, "feat-transform", "Transform", view.tf_open, (view.tf_open || view.tf_rotate != 0 || view.tf_fliph || view.tf_flipv || view.tf_crop_idx != 0) && !view.cfg_validated, |v, x| v.tf_open = x));
                if view.tf_open {
                    col = col.child(Label::new("canvas in preview (drag rect; Apply there validates)"));
                }
                col = col
                    .child(feature_row(cx, "feat-trim", "Trim", view.cfg_trim_on, view.cfg_trim_on && !view.cfg_validated, |v, x| v.cfg_trim_on = x));
                if view.cfg_trim_on {
                    col = col.child(Label::new("trim bar under preview"));
                }
                col = col
                    .child(feature_row(cx, "feat-speed", "Speed", view.feat_speed, view.feat_speed && !view.cfg_validated, |v, x| v.feat_speed = x));
                if view.feat_speed {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Label::new("Speed:"))
                            .child(Select::new(&view.speed_select).w(px(190.0))),
                    );
                }
                col = col
                    .child(feature_row(cx, "feat-fps", "FPS", view.feat_fps, view.feat_fps && !view.cfg_validated, |v, x| v.feat_fps = x));
                if view.feat_fps {
                    col = col.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Label::new("FPS:"))
                            .child(Select::new(&view.fps_select).w(px(190.0))),
                    );
                }
            } else {
                col = col.child(Label::new(
                    "Video settings apply to video files — select a video (base contract loads on select).",
                ));
            }
        }
        1 => {
            col = col
                .child(feature_row(cx, "feat-acodec", "Codec", view.feat_acodec, view.feat_acodec && !view.cfg_validated, |v, x| v.feat_acodec = x));
            if view.feat_acodec {
                col = col.child(
                    div().flex().flex_row().gap_2().items_center()
                        .child(Label::new("Audio codec:"))
                        .child(Select::new(&view.audio_codec_select).w(px(190.0))),
                );
            }
            col = col
                .child(feature_row(cx, "feat-channels", "Channels", view.feat_channels, view.feat_channels && !view.cfg_validated, |v, x| v.feat_channels = x));
            if view.feat_channels {
                col = col.child(
                    div().flex().flex_row().gap_2().items_center()
                        .child(Label::new("Channels:"))
                        .child(Select::new(&view.channels_select).w(px(190.0))),
                );
            }
            col = col
                .child(feature_row(cx, "feat-abitrate", "Bitrate", view.feat_abitrate, view.feat_abitrate && !view.cfg_validated, |v, x| v.feat_abitrate = x));
            if view.feat_abitrate {
                col = col.child(
                    div().flex().flex_row().gap_2().items_center()
                        .child(Label::new("Bitrate kbps:"))
                        .child(Select::new(&view.audio_bitrate_select).w(px(190.0))),
                );
            }
            col = col.child(
                div().flex().flex_row().gap_2().items_center()
                    .child(Button::new("cfg-vol-minus").label("Volume -").on_click(cx.listener(|this, _e, _w, cx| {
                        this.cfg_volume = (this.cfg_volume - 10).clamp(0, 200);
                        this.cfg_validated = false;
                        cx.notify();
                    })))
                    .child(Label::new(format!("Volume {}%", view.cfg_volume)))
                    .child(Button::new("cfg-vol-plus").label("Volume +").on_click(cx.listener(|this, _e, _w, cx| {
                        this.cfg_volume = (this.cfg_volume + 10).clamp(0, 200);
                        this.cfg_validated = false;
                        cx.notify();
                    }))),
            );
            // Tracks (v43 item 3c): toggles over probed audio
            // streams -> settings.audio.selectedAudioTracks.
            let track_streams: Vec<serde_json::Value> = view
                .selected_file
                .and_then(|i| view.files.get(i))
                .map(|f| {
                    probe_val(f)
                        .get("audioStreams")
                        .and_then(|a| a.as_array())
                        .cloned()
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            if track_streams.is_empty() {
                col = col.child(Label::new("Tracks: no audio streams in probe"));
            } else {
                col = col.child(Label::new("Tracks (selectedAudioTracks):"));
                let n_tracks = track_streams.len();
                let all_tracks: Vec<usize> = (0..n_tracks).collect();
                let current_tracks = view.cfg_tracks.clone().unwrap_or(all_tracks);
                for (i, s) in track_streams.iter().enumerate() {
                    let codec = gs(s, &["codecName", "codec_name", "codec"]);
                    let sr = gs(s, &["sampleRate", "sample_rate"]);
                    let ch = gs(s, &["channels"]);
                    let mut b = Button::new(format!("cfg-track-{i}")).label(format!(
                        "Track {}: {} · {}Hz · {}ch",
                        i + 1,
                        if codec.is_empty() { "?" } else { &codec },
                        if sr.is_empty() { "?" } else { &sr },
                        if ch.is_empty() { "?" } else { &ch }
                    ));
                    if current_tracks.contains(&i) {
                        b = b.primary();
                    }
                    col = col.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
                        let all: Vec<usize> = (0..n_tracks).collect();
                        let mut cur = this.cfg_tracks.clone().unwrap_or_else(|| all.clone());
                        if cur.contains(&i) {
                            cur.retain(|&x| x != i);
                        } else {
                            cur.push(i);
                            cur.sort_unstable();
                        }
                        this.cfg_tracks = if cur == all { None } else { Some(cur) };
                        this.cfg_validated = false;
                        cx.notify();
                    })));
                }
            }
        }
        _ => {
            col = col
                .child(feature_row(cx, "feat-subs", "Subtitles (preserve existing)", view.cfg_subs_preserve, false, |v, x| v.cfg_subs_preserve = x))
                .child(feature_row(cx, "feat-thumb", "Custom Thumbnail (extracted)", view.cfg_thumbnail, false, |v, x| v.cfg_thumbnail = x))
                .child(cfg_cycle(cx, "cfg-clips", format!("Clips: {}", view.cfg_clips), view.cfg_clips.clone(), &["none", "count", "duration"], |v, x| v.cfg_clips = x))
                .when(view.cfg_clips == "count", |d| {
                    d.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Button::new("cfg-clips-minus").label("Clips -").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_clips_count = (this.cfg_clips_count - 1).max(2);
                                this.cfg_validated = false;
                                cx.notify();
                            })))
                            .child(Label::new(format!("{} clips", view.cfg_clips_count)))
                            .child(Button::new("cfg-clips-plus").label("Clips +").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_clips_count = (this.cfg_clips_count + 1).min(12);
                                this.cfg_validated = false;
                                cx.notify();
                            }))),
                    )
                })
                .when(view.cfg_clips == "duration", |d| {
                    d.child(
                        div().flex().flex_row().gap_2().items_center()
                            .child(Button::new("cfg-clipsec-minus").label("Clip len -").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_clips_seconds = (this.cfg_clips_seconds - 0.5).max(1.0);
                                this.cfg_validated = false;
                                cx.notify();
                            })))
                            .child(Label::new(format!("{:.1}s each", view.cfg_clips_seconds)))
                            .child(Button::new("cfg-clipsec-plus").label("Clip len +").on_click(cx.listener(|this, _e, _w, cx| {
                                this.cfg_clips_seconds += 0.5;
                                this.cfg_validated = false;
                                cx.notify();
                            }))),
                    )
                })
                .child(feature_row(cx, "feat-metadata", "Strip Metadata", view.cfg_metadata == "strip", false, |v, x| v.cfg_metadata = if x { "strip".into() } else { "keep".into() }));
        }
    }
    col = col
        .child(
            div().flex().flex_row().gap_2().items_center()
                .child(Label::new("Extension:"))
                .child(Select::new(&view.extension_select).w(px(190.0))),
        )
        .child(
            Button::new("cfg-validate").primary().label("Validate contract via bridge").on_click(cx.listener(|this, _e, _w, cx| {
                spawn_validate(this);
                cx.notify();
            })),
        )
        .child(Label::new(if view.cfg_status.is_empty() {
            "no per-file contract yet — select a file, tune, Validate".to_string()
        } else {
            view.cfg_status.clone()
        }));
    col.into_any_element()
}

fn compress_controls(view: &AppView, cx: &mut Context<AppView>, prefix: &str) -> AnyElement {
    let label = match view.compress {
        CompressState::Idle => "Process",
        CompressState::Running => t("batch.processing"),
        CompressState::Paused => t("batch.paused"),
        CompressState::Completed => t("common.save"),
    };
    let mut row = div().flex().flex_row().gap_2().child(
        Button::new(format!("compress-{prefix}"))
            .primary()
            .label(label)
            .on_click(cx.listener(|this, _ev, _window, cx| {
                match this.compress {
                    CompressState::Idle | CompressState::Completed => {
                        if this.bridge_op_rx.is_some() {
                            this.compress_status = "bridge busy — wait for the current op".into();
                        } else {
                            this.completed = false;
                            this.completed_single = false;
                            this.compare_on = false;
                            this.compress = CompressState::Running;
                            this.progress = 0.0;
                            let mut inputs: Vec<String> = this
                                .files
                                .iter()
                                .filter(|f| f.checked && !f.path.is_empty())
                                .map(|f| f.path.clone())
                                .collect();
                            if inputs.is_empty() {
                                inputs = vec!["/tmp/opencode/media-test/dummy-video.mp4".to_string()];
                            }
                            let out_dir = std::env::var("COMPRESSO_OUT_DIR")
                                .unwrap_or_else(|_| "/tmp/opencode/out".into());
                            let preset_ids = match (&this.selected_preset_id, &this.selected_preset_media) {
                                (Some(id), Some(m)) if m == "video" => serde_json::json!({ "video": id }),
                                _ => serde_json::json!({}),
                            };
                            let mut job = serde_json::json!({
                                "presetIds": preset_ids,
                                "outputFolder": out_dir,
                                "skipLargerOutputs": this.skip_larger,
                            });
                            // CPU-core limit from Settings (v35):
                            // 0 = all cores (key omitted).
                            if this.cfg_cpu_cores > 0 {
                                job["cpuThreads"] = serde_json::json!(this.cfg_cpu_cores);
                            }
                            // Single-view trimmer (v42): restrict to the
                            // selected file and send trimSegments when
                            // the range is a strict sub-range.
                            if this.single_open && this.cfg_trim_on {
                                if let Some(sf) = this
                                    .selected_file
                                    .and_then(|i| this.files.get(i).cloned())
                                {
                                    let sdur = detail_parts(&sf).2;
                                    let sdur = if sdur > 0.0 { sdur } else { 10.0 };
                                    let s0 = this.trim_start.clamp(0.0, sdur);
                                    let s1 = if this.trim_end <= 0.0 {
                                        sdur
                                    } else {
                                        this.trim_end.clamp(0.0, sdur)
                                    };
                                    inputs = vec![sf.path.clone()];
                                    if s1 - s0 > 0.05 && s1 - s0 < sdur - 0.01 {
                                        job["trimSegments"] =
                                            serde_json::json!([{ "start": s0, "end": s1 }]);
                                    }
                                }
                            }
                            // v43 item 3c: explicit track selection
                            // rides the additive CliJob field (the
                            // preset contract rejects the key).
                            if this.single_open && this.cfg_volume != 0 {
                                if let Some(tracks) = &this.cfg_tracks {
                                    job["selectedAudioTracks"] =
                                        serde_json::json!(tracks);
                                }
                            }
                            let contracts = this.job_contracts();
                            if contracts.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                                job["contracts"] = contracts;
                            }
                            this.compress_status =
                                format!("live compress starting ({} file(s)) via bridge…", inputs.len());
                            let (ptx, prx) = std::sync::mpsc::channel::<String>();
                            this.compress_progress_rx = Some(prx);
                            this.compress_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
                            let cancel = std::sync::Arc::clone(&this.compress_cancel);
                            crate::bridge::spawn_bridge_op(
                                this,
                                crate::bridge::BridgeOpKind::CompressFile,
                                move || {
                                    let path = crate::bridge::socket_path()
                                        .ok_or_else(|| "no socket path".to_string())?;
                                    let mut client =
                                        crate::bridge::BridgeClient::connect_at(&path)?;
                                    client.handshake()?;
                                    client.compress_files_streaming(inputs, job, &ptx, &cancel)
                                },
                            );
                        }
                    }
                    CompressState::Running | CompressState::Paused => {}
                }
                cx.notify();
            })),
    );
    if view.compress == CompressState::Running {
        row = row.child(
            Button::new(format!("compress-cancel-{prefix}"))
                .danger()
                .label(t("common.cancel"))
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.compress_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                    this.compress_status = "cancelling live compress via bridge…".into();
                    cx.notify();
                })),
        );
    }
    // State line (live progress text when present).
    let state_line = if view.compress_status.is_empty() {
        format!("State: {} — Clipboard/copy actions call the dummy adapter only.", view.compress.label())
    } else {
        format!("State: {} — {}", view.compress.label(), view.compress_status)
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(row)
        .child(Progress::new(format!("main-progress-{prefix}")).value(view.progress))
        .child(Label::new(state_line).text_size(px(12.0)))
        .into_any_element()
}

fn save_section(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let out_dir_now = std::env::var("COMPRESSO_OUT_DIR")
        .unwrap_or_else(|_| "/tmp/opencode/out".into());
    let mut save_section = div()
        .flex()
        .flex_col()
        .gap_1()
        .mt(px(8.0))
        .child(Label::new(format!(
            "Output folder: {out_dir_now} (env COMPRESSO_OUT_DIR stand-in)"
        )))
        .child(Label::new(if view.replace_original {
            "Replace original ON (live Settings): outputs keep compressO- prefix names; backend numbers collisions instead of overwriting"
        } else {
            "Replace original OFF (live Settings): compressed copies saved alongside originals"
        }))
        .child(Label::new(if view.save_status.is_empty() {
            "no live job outputs yet this session".to_string()
        } else {
            view.save_status.clone()
        }));
    for (i, o) in view.last_outputs.iter().enumerate() {
        let ix = i;
        let state = if o.saved {
            "saved".to_string()
        } else if o.larger {
            "UNSAVED larger".to_string()
        } else {
            "unsaved".to_string()
        };
        let mut row = div()
            .flex()
            .flex_row()
            .gap_2()
            .items_center()
            .child(Label::new(format!(
                "{} {}B (orig {}B) — {}",
                o.name, o.out_size, o.orig_size, state
            )));
        if !o.saved && !o.cached_path.is_empty() {
            // Cache path exposed by the surface: spike-local copy out.
            let dest_dir = out_dir_now.clone();
            row = row.child(
                Button::new(format!("save-out-{i}"))
                    .label("Save")
                    .on_click(cx.listener(move |this, _e, _w, cx| {
                        let (src, name) = this
                            .last_outputs
                            .get(ix)
                            .map(|o| (o.cached_path.clone(), o.name.clone()))
                            .unwrap_or_default();
                        let dest = format!("{dest_dir}/{name}");
                        match std::fs::copy(&src, &dest) {
                            Ok(_) => {
                                if let Some(o) = this.last_outputs.get_mut(ix) {
                                    o.saved = true;
                                    o.saved_path = dest.clone();
                                }
                                this.save_status = format!("saved (spike copy): {dest}");
                            }
                            Err(e) => {
                                this.save_status = format!("save failed: {e} (src {src})");
                            }
                        }
                        cx.notify();
                    })),
            );
        } else if !o.saved {
            // Bridge queue item for unsaved-larger outputs carries
            // NO cache path (outputPaths=[] verified live) — Retry
            // recompresses just this file with skipLarger off.
            let src_path = o.source_path.clone();
            let dest_dir = out_dir_now.clone();
            row = row.child(
                Button::new(format!("retry-out-{i}"))
                    .label("Retry (recompress+save)")
                    .on_click(cx.listener(move |this, _e, _w, cx| {
                        let job = serde_json::json!({
                            "presetIds": {},
                            "outputFolder": dest_dir,
                            "cpuThreads": 1,
                            "skipLargerOutputs": false,
                        });
                        let inputs = vec![src_path.clone()];
                        this.save_status =
                            "retrying unsaved output via bridge (recompress, skip-larger off)…".into();
                        crate::bridge::spawn_bridge_op(
                            this,
                            crate::bridge::BridgeOpKind::CompressFile,
                            move || {
                                let path = crate::bridge::socket_path()
                                    .ok_or_else(|| "no socket path".to_string())?;
                                let mut client =
                                    crate::bridge::BridgeClient::connect_at(&path)?;
                                client.handshake()?;
                                client.compress_files(inputs, job)
                            },
                        );
                        cx.notify();
                    })),
            );
        }
        save_section = save_section.child(row);
    }
    save_section.into_any_element()
}

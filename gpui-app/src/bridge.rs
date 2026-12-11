//! Read-only CLI bridge client (v7 spike, v8 hardened with serde_json
//! + background probe).
//!
//! Protocol (read-only study of src-tauri/cli + sys/cli_server.rs):
//! unix socket at <data_dir>/cli.sock, one JSON message per line,
//! hello handshake (protocol 3, tools.ready, settingsReady), then
//! read-only requests. Used here: getSettings, getPreset,
//! getHistory, getQueue. No app auto-start (unlike the real CLI):
//! if the real CompressO app is not running, every call fails fast
//! and the spike falls back to DummyAdapter data.
//!
//! Startup is NON-blocking (v8): `AppView::new` spawns
//! `probe_and_fetch` on a std thread and polls the mpsc channel in
//! render; the UI never stalls on the socket.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

pub const PROTOCOL_VERSION: u64 = 3;

/// Socket path, mirroring cli/src/app.rs `socket_path` (unix branch).
pub fn socket_path() -> Option<PathBuf> {
    let data_dir = match std::env::var_os("COMPRESSO_DATA_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let data_home = std::env::var_os("XDG_DATA_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))
                })?;
            data_home.join("com.compresso.app")
        }
    };
    let path = data_dir.join("cli.sock");
    if path.as_os_str().len() < 100 {
        return Some(path);
    }
    Some(PathBuf::from(format!("/tmp/compresso-{}.sock", uid())))
}

fn uid() -> String {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                if let Some(first) = rest.split_whitespace().next() {
                    return first.to_string();
                }
            }
        }
    }
    "unknown".to_string()
}

/// Supported input extensions (v46): mirror of
/// `inputExtensions` in src/types/compression.ts (output-capable
/// keys + input-only), lowercase, dot-less.
pub const SUPPORTED_MEDIA_EXTENSIONS: &[&str] = &[
    // video
    "mp4", "mov", "mkv", "webm", "avi", "ts", "gif", "m4v", "mts", "m2ts",
    // image
    "png", "jpg", "jpeg", "webp", "svg", "avif", "jxl", "heic", "heif", "bmp", "tiff", "tif",
    // audio
    "mp3", "m4a", "wav", "flac", "ogg", "opus", "aac", "m4b", "aiff", "aif", "wma", "oga", "mp2",
    // document
    "pdf", "docx", "pptx", "xlsx",
];

pub fn is_supported_media_path(path: &std::path::Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => SUPPORTED_MEDIA_EXTENSIONS
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext)),
        None => false,
    }
}

/// Recursive folder walk (v46 item 1): supported-media files
/// under `root` (following subdirs), sorted. Returns
/// (kept_paths, total_files_seen). Spike-grade std::fs walk.
pub fn collect_media_paths(root: &str) -> Result<(Vec<String>, usize), String> {
    let root_path = std::path::Path::new(root);
    if !root_path.is_dir() {
        return Err(format!("not a directory: {root}"));
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen: usize = 0;
    let mut stack = vec![root_path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = std::fs::read_dir(&dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                seen += 1;
                if is_supported_media_path(&p) {
                    kept.push(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    kept.sort();
    Ok((kept, seen))
}

/// Expand explicit import paths (v46 item 2): files pass
/// through (extension filter applies only inside expanded
/// directories); directories expand via the filtered walk.
/// Nonexistent paths are dropped. Returns (paths, files_seen).
pub fn expand_import_paths(paths: &[String]) -> (Vec<String>, usize) {
    let mut out: Vec<String> = Vec::new();
    let mut seen: usize = 0;
    for p in paths {
        let path = std::path::Path::new(p);
        if path.is_dir() {
            match collect_media_paths(p) {
                Ok((kept, n)) => {
                    seen += n;
                    out.extend(kept);
                }
                Err(_) => {}
            }
        } else if path.is_file() {
            seen += 1;
            out.push(p.clone());
        }
    }
    out.sort();
    out.dedup();
    (out, seen)
}

/// Open-with argv ingestion (v46 item 2): file/dir args after
/// the binary name (flags ignored), expanded via
/// `expand_import_paths`. No single-instance forwarding exists
/// in the spike (no lock in gpui-app): each launch is its own
/// window importing its own argv against the shared backend.
pub fn argv_import_paths() -> Vec<String> {
    let raw: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    if raw.is_empty() {
        return Vec::new();
    }
    expand_import_paths(&raw).0
}

/// Single-instance socket (v47 item 2): XDG_RUNTIME_DIR
/// preferred; documented fallback is $TMPDIR (temp_dir) with a
/// per-user name. Line protocol: optional `FOCUS` line + one
/// absolute path per line, EOF-terminated.
pub fn single_instance_socket() -> std::path::PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        if !rt.is_empty() {
            return std::path::PathBuf::from(rt).join("compresso-gpui.sock");
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    std::env::temp_dir().join(format!("compresso-gpui-{user}.sock"))
}

/// Forward argv import paths to a running instance. Returns
/// true when a listener accepted the payload (caller exits).
pub fn try_forward_to_running_instance(paths: &[String]) -> bool {
    use std::io::Write as _;
    let sock = single_instance_socket();
    let mut stream = match std::os::unix::net::UnixStream::connect(&sock) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(500)));
    let mut payload = String::from("FOCUS\n");
    for p in paths {
        payload.push_str(p);
        payload.push('\n');
    }
    if stream.write_all(payload.as_bytes()).is_err() {
        return false;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    true
}

/// Listen for forwarded launches (first instance only). Stale
/// socket files from dead instances are removed after a failed
/// connect in the caller, then rebound. Returns the channel
/// polled by the stream timer (paths, focus).
pub fn start_single_instance_listener()
-> Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>> {
    use std::io::Read as _;
    let path = single_instance_socket();
    let listener = match std::os::unix::net::UnixListener::bind(&path) {
        Ok(l) => l,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            match std::os::unix::net::UnixListener::bind(&path) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("compresso-gpui: single-instance bind failed ({e}); continuing without forwarding");
                    return None;
                }
            }
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { continue };
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = String::new();
                let _ = s.read_to_string(&mut buf);
                let mut focus = false;
                let mut paths = Vec::new();
                for line in buf.lines() {
                    let t = line.trim();
                    if t == "FOCUS" {
                        focus = true;
                    } else if !t.is_empty() {
                        paths.push(t.to_string());
                    }
                }
                let _ = tx.send((paths, focus));
            });
        }
    });
    Some(rx)
}

/// All string values of `"name"` fields anywhere in the value,
/// in document order (settings payloads nest presets by media type).
pub fn collect_names(value: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                if let Some(Value::String(name)) = map.get("name") {
                    out.push(name.clone());
                }
                for child in map.values() {
                    walk(child, out);
                }
            }
            Value::Array(items) => {
                for child in items {
                    walk(child, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut out);
    out
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// One history row label from a backend history entry value
/// (cli_ops::history_list entries; fields per sys/history serde).
pub fn history_row(entry: &Value) -> String {
    let orig = str_field(entry, "originalPath");
    let media = str_field(entry, "mediaType");
    let out = str_field(entry, "outputPath");
    if out.is_empty() {
        format!("history: {orig} ({media}) → (not saved)")
    } else {
        format!("history: {orig} ({media}) → {out}")
    }
}

/// One queue row label from a queue_status item value.
pub fn queue_row(item: &Value) -> String {
    let path = str_field(item, "path");
    let status = str_field(item, "status");
    let preset = str_field(item, "presetName");
    let pct = item.get("progress").and_then(Value::as_f64).unwrap_or(0.0);
    let base = if pct > 0.0 && pct < 100.0 {
        format!("queue: {path} — {status} ({pct:.0}%)")
    } else {
        format!("queue: {path} — {status}")
    };
    if preset.is_empty() {
        base
    } else {
        format!("{base} preset={preset}")
    }
}

/// Tolerant one-line probe summary from an `inspect` file object:
/// "{w}x{h} · {codec} · {dur}s" from basicInfo/videoStreams/container,
/// omitting whichever parts the payload lacks (spike-grade).
pub fn probe_detail(file: &Value) -> String {
    fn num(v: &Value, keys: &[&str]) -> Option<f64> {
        for k in keys {
            if let Some(x) = v.get(*k).and_then(Value::as_f64) {
                return Some(x);
            }
        }
        None
    }
    fn txt(v: &Value, keys: &[&str]) -> Option<String> {
        for k in keys {
            if let Some(x) = v.get(*k).and_then(Value::as_str) {
                if !x.is_empty() {
                    return Some(x.to_string());
                }
            }
        }
        None
    }
    let basic = file.get("basicInfo").cloned().unwrap_or(Value::Null);
    let v0 = file
        .get("videoStreams")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let cont = file.get("container").cloned().unwrap_or(Value::Null);
    let a0 = file
        .get("audioStreams")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let dims = file.get("dimensions").cloned().unwrap_or(Value::Null);
    let w = num(&dims, &["width"])
        .or_else(|| num(&basic, &["width"]))
        .or_else(|| num(&v0, &["width"]));
    let h = num(&dims, &["height"])
        .or_else(|| num(&basic, &["height"]))
        .or_else(|| num(&v0, &["height"]));
    let codec = txt(&v0, &["codecName", "codec_name", "codec"])
        .or_else(|| txt(&basic, &["codecName", "codec_name", "codec"]))
        .or_else(|| txt(&a0, &["codecName", "codec_name", "codec"]));
    let dur = num(&basic, &["durationSecs", "duration_secs", "duration"])
        .or_else(|| num(&cont, &["duration"]));
    let mut parts: Vec<String> = Vec::new();
    if let (Some(w), Some(h)) = (w, h) {
        parts.push(format!("{w:.0}x{h:.0}"));
    }
    if let Some(c) = codec {
        parts.push(c);
    }
    if let Some(d) = dur {
        if d > 0.0 {
            parts.push(format!("{d:.1}s"));
        }
    }
    if parts.is_empty() {
        str_field(file, "mediaType").to_string()
    } else {
        parts.join(" · ")
    }
}

/// Typed subset of the backend `Settings` payload
/// (cli/src/settings.rs `Settings`/`Preset`, camelCase serde).
/// Unknown fields are ignored; missing ones default — the full
/// production struct would mirror the CLI crate's exactly.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeSettings {
    #[serde(default)]
    pub presets: Vec<BridgePreset>,
    #[serde(default)]
    pub default_preset_ids: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub watched_folders: Option<Vec<Value>>,
    #[serde(default)]
    pub contract_capabilities: Option<Value>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgePreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub is_default: bool,
}

impl BridgeSettings {
    pub fn preset_names(&self) -> Vec<String> {
        self.presets.iter().map(|p| p.name.clone()).collect()
    }
    /// Default preset name for a media type, via defaultPresetIds
    /// falling back to the preset flagged isDefault for that type.
    pub fn default_preset_name(&self, media_type: &str) -> Option<String> {
        if let Some(id) = self.default_preset_ids.get(media_type) {
            if let Some(p) = self.presets.iter().find(|p| &p.id == id) {
                return Some(p.name.clone());
            }
        }
        self.presets
            .iter()
            .find(|p| p.is_default && p.media_type == media_type)
            .map(|p| p.name.clone())
    }
}

/// Typed mirror of the backend DomainSettings payload
/// (core/settings.rs `DomainSettings`, camelCase serde; tolerant:
/// every field defaults so older/newer backends still parse).
/// v12 item 2: ALL switches read/write through this shape.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeDomainSettings {
    #[serde(default)]
    pub output_file_name_template: String,
    #[serde(default)]
    pub save_location: String,
    #[serde(default)]
    pub save_folder: Option<String>,
    #[serde(default)]
    pub preserve_folder_structure: bool,
    #[serde(default)]
    pub save_larger_outputs: bool,
    #[serde(default)]
    pub replace_original_files: bool,
    #[serde(default)]
    pub copy_output_to_clipboard: bool,
    #[serde(default)]
    pub copy_batch_output_to_clipboard: bool,
    #[serde(default)]
    pub show_menu_bar_icon: bool,
    #[serde(default)]
    pub watch_clipboard: bool,
    #[serde(default)]
    pub play_completion_sound: bool,
    #[serde(default)]
    pub enable_audio_waveforms: bool,
    #[serde(default)]
    pub auto_compress: bool,
    #[serde(default)]
    pub drop_zone_video_preset_id: String,
    #[serde(default)]
    pub drop_zone_image_preset_id: String,
    #[serde(default)]
    pub drop_zone_audio_preset_id: String,
    #[serde(default)]
    pub drop_zone_document_preset_id: String,
    #[serde(default)]
    pub watched_folders: Vec<Value>,
    #[serde(default)]
    pub use_hardware_acceleration: bool,
    #[serde(default)]
    pub cpu_thread_limit: Option<usize>,
    #[serde(default)]
    pub retry_target_size_on_cpu: bool,
    #[serde(default)]
    pub enable_video_previews: bool,
    #[serde(default)]
    pub prevent_sleep_while_compressing: bool,
    #[serde(default)]
    pub keep_screen_on_while_compressing: bool,
    #[serde(default)]
    pub open_in_menu_bar_only: bool,
}

pub struct BridgeClient {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl BridgeClient {
    pub fn connect_at(path: &std::path::Path) -> Result<Self, String> {
        let stream = UnixStream::connect(path)
            .map_err(|e| format!("connect {} failed: {e}", path.display()))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| format!("set_read_timeout: {e}"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| format!("set_write_timeout: {e}"))?;
        let reader_stream = stream
            .try_clone()
            .map_err(|e| format!("try_clone: {e}"))?;
        Ok(Self {
            writer: stream,
            reader: BufReader::new(reader_stream),
        })
    }

    fn send_value(&mut self, v: &Value) -> Result<(), String> {
        self.writer
            .write_all(format!("{v}\n").as_bytes())
            .map_err(|e| format!("send: {e}"))?;
        self.writer.flush().map_err(|e| format!("flush: {e}"))
    }

    fn recv_value(&mut self) -> Result<Value, String> {
        let mut line = String::new();
        let n = self
            .reader
            .read_line(&mut line)
            .map_err(|e| format!("recv: {e}"))?;
        if n == 0 {
            return Err("connection closed by app".into());
        }
        serde_json::from_str(&line).map_err(|e| format!("parse response ({n} bytes): {e}"))
    }

    /// Hello handshake mirroring cli/src/client.rs wait_until_ready.
    pub fn handshake(&mut self) -> Result<(), String> {
        let mut last = String::new();
        for _ in 0..16 {
            self.send_value(&json!({ "type": "hello", "client": "cli" }))?;
            let v = self.recv_value()?;
            last = v.to_string();
            match v.get("protocol").and_then(Value::as_u64) {
                Some(PROTOCOL_VERSION) => {}
                Some(other) => {
                    return Err(format!(
                        "protocol mismatch (want {PROTOCOL_VERSION}, got {other})"
                    ));
                }
                None => {
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
            }
            let tools_ready = v["tools"]["ready"].as_bool() == Some(true);
            let settings_ready = v["settingsReady"].as_bool() == Some(true);
            if tools_ready && settings_ready {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(format!("app not ready after retries: {last}"))
    }

    pub fn request(&mut self, msg: Value) -> Result<Value, String> {
        self.send_value(&msg)?;
        let v = self.recv_value()?;
        if v.get("type").and_then(Value::as_str) == Some("error") {
            let text = v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(format!("app error: {text}"));
        }
        Ok(v)
    }

    /// getSettings → the nested `settings` value.
    pub fn get_settings(&mut self) -> Result<Value, String> {
        let v = self.request(json!({ "type": "getSettings" }))?;
        Ok(v.get("settings").cloned().unwrap_or(v))
    }

    /// getSettings parsed into the typed subset structs.
    pub fn get_settings_typed(&mut self) -> Result<BridgeSettings, String> {
        let raw = self.get_settings()?;
        serde_json::from_value(raw).map_err(|e| format!("parse BridgeSettings: {e}"))
    }

    /// Queue write op (existing backend surface, cli_ops
    /// queue_action): "pause" | "resume" | "clear" | "cancel".
    /// Reply: {type:"queueUpdated", action, paused, active}.
    pub fn queue_action(&mut self, action: &str) -> Result<Value, String> {
        self.request(json!({ "type": "queueAction", "action": action }))
    }

    /// Settings write op (existing backend surface, cli_ops
    /// settings_update): flat camelCase domain-setting keys, e.g.
    /// {"playCompletionSound": false}. Reply:
    /// {type:"domainSettings", settings, updatedKeys}.
    pub fn update_settings_config(&mut self, patch: Value) -> Result<Value, String> {
        self.request(json!({ "type": "updateSettingsConfig", "patch": patch }))
    }

    /// Live compress (v28): send {"type":"compress",...} then stream
    /// accepted/progress/file messages until {"type":"done"}.
    /// Returns {"files":[item...]} (DropQueueItem JSON incl. savedPath).
    pub fn compress_files(
        &mut self,
        inputs: Vec<String>,
        job: Value,
    ) -> Result<Value, String> {
        self.compress_files_streaming(
            inputs,
            job,
            &std::sync::mpsc::channel().0,
            &std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    }

    /// Live compress with UI progress (v29): streams short status
    /// strings over `progress_tx` — "job:{jobId}", "accepted:{n}",
    /// "pct:{0..100}", "file:{status}" — and honors `cancel` by
    /// sending {"type":"cancel"} on this job connection once set
    /// (backend cancels this connection's job). Returns
    /// {"files":[item...]} on done, like compress_files.
    pub fn compress_files_streaming(
        &mut self,
        inputs: Vec<String>,
        job: Value,
        progress_tx: &std::sync::mpsc::Sender<String>,
        cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Value, String> {
        use std::sync::atomic::Ordering;
        // Short read timeout so the cancel flag is polled between
        // backend messages (progress arrives frequently anyway).
        let _ = self
            .reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(250)));
        self.send_value(&json!({ "type": "compress", "inputs": inputs, "job": job }))?;
        let mut files: Vec<Value> = Vec::new();
        let mut cancel_sent = false;
        loop {
            if cancel.load(Ordering::SeqCst) && !cancel_sent {
                cancel_sent = true;
                let _ = self.send_value(&json!({ "type": "cancel" }));
                let _ = progress_tx.send("cancelling…".to_string());
            }
            let v = match self.recv_value_timed() {
                Ok(v) => v,
                Err(e) if e == "timeout" => continue,
                Err(e) => return Err(e),
            };
            match v.get("type").and_then(Value::as_str) {
                Some("done") => break,
                Some("accepted") => {
                    let job_id = v.get("jobId").and_then(Value::as_str).unwrap_or("");
                    let n = v
                        .get("files")
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let _ = progress_tx.send(format!("job:{job_id} accepted:{n}"));
                }
                Some("progress") => {
                    let pct = v.get("progress").and_then(Value::as_f64).unwrap_or(0.0);
                    let _ = progress_tx.send(format!("pct:{pct:.0}"));
                }
                Some("file") => {
                    if let Some(item) = v.get("item") {
                        let st = item
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("done")
                            .to_string();
                        let _ = progress_tx.send(format!("file:{st}"));
                        files.push(item.clone());
                    }
                }
                Some("error") => {
                    let text = v
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    return Err(format!("app error: {text}"));
                }
                _ => continue,
            }
        }
        Ok(json!({ "files": files }))
    }

    /// recv_value variant distinguishing read timeouts (returns
    /// Err("timeout")) so the streaming loop can poll cancel.
    fn recv_value_timed(&mut self) -> Result<Value, String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => Err("connection closed by app".into()),
            Ok(_) => {
                let t = line.trim();
                if t.is_empty() {
                    return self.recv_value_timed();
                }
                serde_json::from_str(t).map_err(|e| format!("parse: {e}"))
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Err("timeout".into())
            }
            Err(e) => Err(format!("recv: {e}")),
        }
    }

    /// Domain settings read (getSettingsConfig, no key) → the
    /// nested `settings` object (DomainSettings serialized).
    pub fn get_domain_settings(&mut self) -> Result<Value, String> {
        let v = self.request(json!({ "type": "getSettingsConfig" }))?;
        Ok(v.get("settings").cloned().unwrap_or(v))
    }

    /// Typed domain settings (full mirror struct).
    pub fn get_domain_settings_typed(&mut self) -> Result<BridgeDomainSettings, String> {
        let raw = self.get_domain_settings()?;
        serde_json::from_value(raw).map_err(|e| format!("parse BridgeDomainSettings: {e}"))
    }

    pub fn get_preset(&mut self, id_or_name: &str) -> Result<Value, String> {
        self.request(json!({ "type": "getPreset", "idOrName": id_or_name }))
    }

    /// getPreset with mediaType (v29): preset ids are shared across
    /// media types ("standard" ×4), so the backend rejects bare-id
    /// lookups as ambiguous — mediaType disambiguates.
    pub fn get_preset_typed(
        &mut self,
        id_or_name: &str,
        media_type: &str,
    ) -> Result<Value, String> {
        self.request(json!({
            "type": "getPreset",
            "idOrName": id_or_name,
            "mediaType": media_type,
        }))
    }

    pub fn clear_cache(&mut self) -> Result<Value, String> {
        self.request(json!({ "type": "clearCache" }))
    }

    pub fn clear_history(&mut self) -> Result<Value, String> {
        self.request(json!({ "type": "clearHistory" }))
    }

    pub fn create_preset(&mut self, contract: Value) -> Result<Value, String> {
        self.request(json!({ "type": "createPreset", "contract": contract }))
    }

    pub fn delete_preset(&mut self, id_or_name: &str, media_type: &str) -> Result<Value, String> {
        self.request(json!({
            "type": "deletePreset",
            "idOrName": id_or_name,
            "mediaType": media_type,
        }))
    }

    pub fn set_default_preset(&mut self, id_or_name: &str, media_type: &str) -> Result<Value, String> {
        self.request(json!({
            "type": "setDefaultPreset",
            "idOrName": id_or_name,
            "mediaType": media_type,
        }))
    }

    pub fn add_watched_folder(&mut self, path: &str) -> Result<Value, String> {
        self.request(json!({ "type": "addWatchedFolder", "path": path }))
    }

    /// Additive backend message (v8): render a PDF first page via
    /// the backend's hayro path; reply carries the PNG `path`.
    pub fn render_pdf_page(
        &mut self,
        path: &str,
        max_long_side: u32,
    ) -> Result<Value, String> {
        self.request(json!({
            "type": "renderPdfPage",
            "path": path,
            "maxLongSide": max_long_side,
        }))
    }

    /// Page-addressed render (v36 additive backend field).
    pub fn render_pdf_page_at(
        &mut self,
        path: &str,
        page: u32,
        max_long_side: u32,
    ) -> Result<Value, String> {
        self.request(json!({
            "type": "renderPdfPage",
            "path": path,
            "maxLongSide": max_long_side,
            "page": page,
        }))
    }

    /// getHistory → formatted row labels (newest first, server-side).
    pub fn get_history_rows(&mut self, limit: usize) -> Result<Vec<String>, String> {
        let v = self.request(json!({ "type": "getHistory", "limit": limit }))?;
        Ok(v["entries"]
            .as_array()
            .map(|es| es.iter().map(history_row).collect())
            .unwrap_or_default())
    }

    /// getQueue → (paused, formatted row labels).
    pub fn get_queue(&mut self) -> Result<(bool, Vec<String>), String> {
        let v = self.request(json!({ "type": "getQueue" }))?;
        let paused = v.get("paused").and_then(Value::as_bool).unwrap_or(false);
        let rows = v["items"]
            .as_array()
            .map(|es| es.iter().map(queue_row).collect())
            .unwrap_or_default();
        Ok((paused, rows))
    }
}

/// One-shot hayro render via a fresh bridge connection (used by
/// the PDF tab button; blocking ≤ socket timeouts, spike-grade).
/// Returns the rendered PNG path from the backend reply.
/// Extract a still frame (480 wide) from any input via the
/// bundled ffmpeg (spike-local, used for compare/clip thumbs).
pub fn extract_still(src: &str, out: &str) -> bool {
    let Some(ff) = spike_ffmpeg() else {
        return false;
    };
    let _ = std::fs::create_dir_all("/tmp/opencode/thumbs");
    extract_thumb(&ff, src, "video", out)
}

/// Render one PDF page (0-based) via backend hayro (v36).
pub fn render_page_via_bridge_page(pdf_path: &str, page: u32) -> Result<PathBuf, String> {
    let sock = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&sock)?;
    client.handshake()?;
    let reply = client.render_pdf_page_at(pdf_path, page, 720)?;
    let out = reply
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no path in reply: {reply}"))?;
    Ok(PathBuf::from(out))
}

/// Office spike converter (v39): LibreOffice headless converts
/// the /tmp sample DOCX to PDF (system soffice, NOT bundled —
/// production bundling is a product decision), then page 1 is
/// rendered through the existing backend hayro path. Returns
/// {"path": png, "pdf": pdf} on success.
pub fn office_convert_via_bridge() -> Result<Value, String> {
    let soffice = ["/usr/bin/soffice", "/usr/bin/libreoffice"]
        .iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.exists())
        .ok_or_else(|| "no soffice/libreoffice on PATH (/usr/bin)".to_string())?;
    let src = "/tmp/opencode/office-sample.docx";
    let outdir = "/tmp/opencode/office-out";
    std::fs::create_dir_all(outdir).map_err(|e| format!("mkdir office-out: {e}"))?;
    let pdf_path = format!("{outdir}/office-sample.pdf");
    let _ = std::fs::remove_file(&pdf_path);
    let output = std::process::Command::new(&soffice)
        .args([
            "--headless",
            "-env:UserInstallation=file:///tmp/opencode/lo-profile-v39",
            "--convert-to",
            "pdf",
            "--outdir",
            outdir,
            src,
        ])
        .output()
        .map_err(|e| format!("spawn soffice {}: {e}", soffice.display()))?;
    if !output.status.success() {
        return Err(format!(
            "soffice convert failed (exit {}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if !std::path::Path::new(&pdf_path).exists() {
        return Err(format!("soffice reported success but no PDF at {pdf_path}"));
    }
    let png = render_page_via_bridge_page(&pdf_path, 0)?;
    Ok(json!({"path": png.to_string_lossy(), "pdf": pdf_path}))
}

/// Native-light DOCX text extraction (v40 item 2): read
/// word/document.xml from the ZIP archive with the zip crate
/// (same pin as backend), pull <w:t> runs per paragraph.
/// Text only — no layout fidelity claim. Spike-grade string
/// scan (no XML parser dep).
pub fn extract_docx_paragraphs(path: &str) -> Result<Vec<String>, String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|e| format!("open {path}: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("{path} is not a zip/docx: {e}"))?;
    let mut xml = String::new();
    {
        let mut entry = archive
            .by_name("word/document.xml")
            .map_err(|e| format!("no word/document.xml in docx: {e}"))?;
        entry
            .read_to_string(&mut xml)
            .map_err(|e| format!("read document.xml: {e}"))?;
    }
    let unescape = |s: &str| -> String {
        s.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    };
    let mut out = Vec::new();
    for chunk in xml.split("<w:p").skip(1) {
        let mut para = String::new();
        let mut rest = chunk;
        while let Some(start) = rest.find("<w:t") {
            let after = &rest[start..];
            let Some(gt) = after.find('>') else { break };
            let Some(end_rel) = after[gt + 1..].find("</w:t>") else {
                break;
            };
            para.push_str(&unescape(&after[gt + 1..gt + 1 + end_rel]));
            rest = &after[gt + 1 + end_rel..];
        }
        let para = para.trim().to_string();
        if !para.is_empty() {
            out.push(para);
        }
    }
    Ok(out)
}

/// Linux user autostart entry (v51 item 2 fallback path): the
/// backend's open-at-login is Tauri-plugin invoke only (no
/// bridge/settings surface — investigated 17:25), so the GPUI
/// app writes the XDG autostart file directly. ON creates
/// $XDG_CONFIG_HOME/autostart/compresso-gpui.desktop with
/// Exec=<absolute current_exe>; OFF removes it. State is read
/// from the file's existence.
/// XDG config base dir (v52: factored out of autostart_path so
/// window-state shares it; behavior identical).
pub fn xdg_config_home() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from(".config"))
}

pub fn autostart_path() -> std::path::PathBuf {
    xdg_config_home().join("autostart").join("compresso-gpui.desktop")
}

/// Window-state persistence (v52 item 1): saved window bounds
/// (global screen coords; the restore origin implicitly encodes
/// the last screen) in $XDG_CONFIG_HOME/compresso-gpui/
/// window-state.json. Mirrors the real app's Tauri window-state.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedWindowBounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
    pub fullscreen: bool,
}

pub fn window_state_path() -> std::path::PathBuf {
    xdg_config_home()
        .join("compresso-gpui")
        .join("window-state.json")
}

pub fn load_window_state() -> Option<SavedWindowBounds> {
    let raw = std::fs::read_to_string(window_state_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let saved = SavedWindowBounds {
        x: v.get("x")?.as_f64()? as f32,
        y: v.get("y")?.as_f64()? as f32,
        w: v.get("w")?.as_f64()? as f32,
        h: v.get("h")?.as_f64()? as f32,
        maximized: v.get("maximized").and_then(|b| b.as_bool()).unwrap_or(false),
        fullscreen: v.get("fullscreen").and_then(|b| b.as_bool()).unwrap_or(false),
    };
    // Reject degenerate geometry (corrupt/hand-edited files).
    if saved.w < 100.0 || saved.h < 100.0 || !saved.x.is_finite() || !saved.y.is_finite() {
        return None;
    }
    Some(saved)
}

pub fn save_window_state(saved: &SavedWindowBounds) -> Result<(), String> {
    let path = window_state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let body = serde_json::json!({
        "x": saved.x, "y": saved.y, "w": saved.w, "h": saved.h,
        "maximized": saved.maximized, "fullscreen": saved.fullscreen,
    })
    .to_string();
    std::fs::write(&path, body).map_err(|e| format!("write {}: {e}", path.display()))
}

/// v55: latest window bounds mirrored from the render poll so
/// off-loop cleanup paths (window-closed observer, X11 watchdog
/// thread) can persist state without a Window handle.
static LAST_BOUNDS: std::sync::Mutex<Option<SavedWindowBounds>> =
    std::sync::Mutex::new(None);

pub fn store_last_bounds(b: SavedWindowBounds) {
    if let Ok(mut g) = LAST_BOUNDS.lock() {
        *g = Some(b);
    }
}

pub fn last_bounds() -> Option<SavedWindowBounds> {
    LAST_BOUNDS.lock().ok().and_then(|g| g.clone())
}

pub fn autostart_enabled() -> bool {
    autostart_path().exists()
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let path = autostart_path();
    if on {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=CompressO (GPUI)\nExec={}\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))
    } else {
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("remove {}: {e}", path.display())),
        }
    }
}

/// Update check via bridge (v54 additive op -> existing
/// updater::check_update). Check-only; reply carries the
/// UpdateInfo under "update". Errors surface honestly.
pub fn check_update_via_bridge() -> Result<Value, String> {
    let sock = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&sock)?;
    client.handshake()?;
    client.request(json!({ "type": "checkForUpdate" }))
}

/// Compress a PDF via the bridge with a patched document contract
/// (v36): fetch Standard document contract, patch imageDpi +
/// stripMetadata, validate, then compress with contracts.
pub fn compress_document_via_bridge(
    pdf_path: &str,
    out_dir: &str,
    dpi: u32,
    strip_metadata: bool,
    grayscale: bool,
    selected_pages: Option<Vec<u32>>,
) -> Result<Value, String> {
    let sock = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&sock)?;
    client.handshake()?;
    let reply = client.get_preset_typed("standard", "document")?;
    let mut contract = reply
        .get("preset")
        .and_then(|p| p.get("contract"))
        .cloned()
        .ok_or_else(|| format!("no document contract in reply: {reply}"))?;
    if let Some(settings) = contract.get_mut("settings").and_then(|s| s.as_object_mut()) {
        if let Some(doc) = settings.get_mut("document").and_then(|d| d.as_object_mut()) {
            doc.insert("imageDpi".into(), json!(dpi));
            // v45: additive contract keys (validator + translate +
            // queue_runner pass them through; absent/null = old behavior).
            doc.insert("grayscale".into(), json!(grayscale));
            if let Some(pages) = &selected_pages {
                doc.insert("selectedPages".into(), json!(pages));
            }
        }
        settings.insert("stripMetadata".into(), json!(strip_metadata));
    }
    let v = client.request(json!({ "type": "validateContract", "contract": contract.clone() }))?;
    if v.get("type").and_then(|t| t.as_str()) == Some("error") {
        return Err(format!("validateContract: {v}"));
    }
    let job = json!({
        "presetIds": {},
        "outputFolder": out_dir,
        "contracts": { "document": contract },
    });
    client.compress_files(vec![pdf_path.to_string()], job)
}

pub fn render_page_via_bridge(pdf_path: &str) -> Result<PathBuf, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let reply = client.render_pdf_page(pdf_path, 720)?;
    let out = reply
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("no path in reply: {reply}"))?;
    Ok(PathBuf::from(out))
}

/// One-shot queue write op via a fresh bridge connection
/// (Queue screen buttons; blocking ≤ socket timeouts, spike).
pub fn queue_action_via_bridge(action: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.queue_action(action)
}

/// Bundled-ffmpeg candidates for spike-local thumbnail extraction
/// (v30 item 1; labeled spike-local until backend-mediated).
pub(crate) fn spike_ffmpeg() -> Option<std::path::PathBuf> {
    // Packaged layout first (v37): sidecar next to the executable.
    let exe_sidecar = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.to_path_buf()))
        .map(|d| {
            d.join(format!(
                "compresso_ffmpeg-{}-unknown-linux-gnu",
                std::env::consts::ARCH
            ))
        });
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Some(p) = exe_sidecar {
        candidates.push(p);
    }
    candidates.push(std::path::PathBuf::from(
        "src-tauri/bin/compresso_ffmpeg-x86_64-unknown-linux-gnu",
    ));
    candidates.push(std::path::PathBuf::from("/usr/bin/ffmpeg"));
    candidates.into_iter().find(|p| p.exists())
}

/// Extract one thumbnail PNG for an inspected file (spike-local,
/// bundled ffmpeg): video = frame at 1s scaled to 320 wide, image =
/// scaled copy, audio = showwavespic waveform strip, document =
/// none. Returns the output path on success.
fn extract_thumb(ff: &std::path::Path, src: &str, media: &str, out: &str) -> bool {
    let args: Vec<String> = match media {
        "video" => vec![
            "-v".into(), "error".into(), "-ss".into(), "1".into(),
            "-i".into(), src.into(),
            "-frames:v".into(), "1".into(),
            "-vf".into(), "scale=320:-2".into(),
            "-y".into(), out.into(),
        ],
        "image" => vec![
            "-v".into(), "error".into(),
            "-i".into(), src.into(),
            "-frames:v".into(), "1".into(),
            "-vf".into(), "scale=320:-2".into(),
            "-y".into(), out.into(),
        ],
        "audio" => vec![
            "-v".into(), "error".into(),
            "-i".into(), src.into(),
            "-filter_complex".into(),
            "[0:a]showwavespic=s=320x80:colors=purple[vo]".into(),
            "-map".into(), "[vo]".into(),
            "-frames:v".into(), "1".into(),
            "-y".into(), out.into(),
        ],
        _ => return false,
    };
    std::process::Command::new(ff)
        .args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success() && std::path::Path::new(out).exists())
        .unwrap_or(false)
}

/// One-shot import+probe (v29 item 1): {"type":"inspect"} over a
/// fresh connection; backend replies inspectResult with per-file
/// basicInfo/streams/container (existing core ffprobe path).
/// v30 item 1: also extracts a spike-local thumbnail per file
/// (bundled ffmpeg, /tmp/opencode/thumbs/) and stamps "thumbPath".
pub fn inspect_via_bridge(paths: Vec<String>) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let mut reply = client.request(json!({ "type": "inspect", "inputs": paths }))?;
    if let Some(ff) = spike_ffmpeg() {
        let dir = std::path::Path::new("/tmp/opencode/thumbs");
        let _ = std::fs::create_dir_all(dir);
        if let Some(files) = reply.get_mut("files").and_then(Value::as_array_mut) {
            for (i, f) in files.iter_mut().enumerate() {
                let src = f.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                let media = f
                    .get("mediaType")
                    .and_then(Value::as_str)
                    .unwrap_or("video")
                    .to_string();
                if !src.is_empty() {
                    let out = dir
                        .join(format!("thumb-{i}.png"))
                        .to_string_lossy()
                        .to_string();
                    if extract_thumb(&ff, &src, &media, &out) {
                        if let Some(obj) = f.as_object_mut() {
                            obj.insert("thumbPath".into(), Value::String(out));
                        }
                    }
                }
            }
        }
    }
    Ok(reply)
}

/// One-shot contract validation (v30 item 2): backend
/// validateContract op over a fresh connection; reply carries the
/// verdict (validation errors when invalid).
pub fn validate_contract_via_bridge(contract: Value) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.request(json!({ "type": "validateContract", "contract": contract }))
}

/// One-shot queue+history refresh (v29 item 4): returns formatted
/// rows + paused flag for the Queue screen, on its own connection
/// so it works while a compress op occupies the main channel.
pub fn fetch_queue_via_bridge() -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let v = client.request(json!({ "type": "getQueue" }))?;
    let paused = v.get("paused").and_then(Value::as_bool).unwrap_or(false);
    let queue_rows: Vec<String> = v["items"]
        .as_array()
        .map(|es| es.iter().map(queue_row).collect())
        .unwrap_or_default();
    let history_rows = client.get_history_rows(20).unwrap_or_default();
    Ok(json!({
        "paused": paused,
        "queueRows": queue_rows,
        "historyRows": history_rows,
    }))
}

/// One-shot preset fetch (v29 item 3): getPreset by id — used to
/// apply+verify a preset-strip selection by re-read.
pub fn get_preset_via_bridge(id: &str, media_type: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.get_preset_typed(id, media_type)
}

/// One-shot preset list refresh (v35 settings parity): typed
/// BridgeSettings.presets from a fresh getSettings read.
pub fn fetch_presets_via_bridge() -> Result<Vec<BridgePreset>, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let settings = client.get_settings()?;
    let typed: BridgeSettings = serde_json::from_value(settings)
        .map_err(|e| format!("parse BridgeSettings: {e}"))?;
    Ok(typed.presets)
}

pub fn clear_cache_via_bridge() -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.clear_cache()
}

pub fn clear_history_via_bridge() -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.clear_history()
}

pub fn create_preset_via_bridge(contract: Value) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.create_preset(contract)
}

pub fn delete_preset_via_bridge(id: &str, media_type: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.delete_preset(id, media_type)
}

pub fn set_default_preset_via_bridge(id: &str, media_type: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.set_default_preset(id, media_type)
}

/// Duplicate a preset (v35): fetch its contract, rename to
/// "<name> copy", and create it. Returns the create reply.
pub fn duplicate_preset_via_bridge(id: &str, media_type: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let reply = client.get_preset_typed(id, media_type)?;
    let mut contract = reply
        .get("preset")
        .and_then(|p| p.get("contract"))
        .cloned()
        .ok_or_else(|| format!("no contract in preset reply: {reply}"))?;
    let copy_name = format!(
        "{} copy",
        contract.get("name").and_then(|n| n.as_str()).unwrap_or(id)
    );
    if let Some(obj) = contract.as_object_mut() {
        obj.insert("name".into(), Value::String(copy_name));
    }
    client.create_preset(contract)
}

pub fn add_watched_folder_via_bridge(watch_path: &str) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.add_watched_folder(watch_path)
}

/// Raw history entries (v35 History page stats/rows).
pub fn get_history_entries_via_bridge() -> Result<Vec<Value>, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    let v = client.request(json!({ "type": "getHistory", "limit": 200 }))?;
    Ok(v["entries"].as_array().cloned().unwrap_or_default())
}

/// Spawn a queue-channel bridge op (v29): parallel to the main
/// bridge_op channel so Queue refresh/pause/clear work while a
/// long compress op is in flight. Result arrives on
/// `view.queue_op_rx`, polled in render alongside the main channel.
pub fn spawn_queue_op<F>(view: &mut crate::AppView, kind: BridgeOpKind, work: F)
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    if view.queue_op_rx.is_some() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(BridgeOpResult {
            kind,
            outcome: work(),
        });
    });
    view.queue_op_rx = Some(rx);
}

/// One-shot domain-settings read via a fresh bridge connection.
pub fn fetch_domain_settings_via_bridge() -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.get_domain_settings()
}

/// One-shot settings write via a fresh bridge connection.
pub fn update_settings_via_bridge(patch: Value) -> Result<Value, String> {
    let path = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let mut client = BridgeClient::connect_at(&path)?;
    client.handshake()?;
    client.update_settings_config(patch)
}

/// Kind of a background bridge write op, for applying its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeOpKind {
    QueuePause,
    QueueClear,
    QueueRefresh,
    SettingsSound,
    SettingsRead,
    SettingsWriteAll,
    PdfHayro,
    CompressFile,
    InspectFiles,
    PresetApply,
    CfgLoad,
    CfgValidate,
    ClearCache,
    PresetCreate,
    PresetDelete,
    PresetDefault,
    PresetsReload,
    WatchAdd,
    HistoryLoad,
    HistoryClear,
    PdfCompress,
    OfficeConvert,
    PrepPoll,
    UpdateCheck,
}

pub struct BridgeOpResult {
    pub kind: BridgeOpKind,
    pub outcome: Result<Value, String>,
}

/// Spawn a blocking bridge op on a thread; result arrives on
/// `view.bridge_op_rx` and is applied by the render poll. This is
/// the v10 async-write path (no UI-thread blocking; at most one
/// op in flight — concurrent calls are dropped with status text
/// handled by the caller checking `bridge_op_rx.is_none()`).
pub fn spawn_bridge_op<F>(view: &mut crate::AppView, kind: BridgeOpKind, work: F)
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    if view.bridge_op_rx.is_some() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(BridgeOpResult {
            kind,
            outcome: work(),
        });
    });
    view.bridge_op_rx = Some(rx);
}

/// Result of the background startup probe, delivered over mpsc.
#[derive(Debug)]
pub struct BridgeData {
    pub status: String,
    pub live: bool,
    pub history_rows: Vec<String>,
    pub queue_rows: Vec<String>,
    pub queue_paused: Option<bool>,
    /// Domain settings object (getSettingsConfig) when live.
    pub domain_settings: Option<Value>,
    /// Typed parse of the same payload (v12 full settings read).
    pub domain_typed: Option<BridgeDomainSettings>,
    /// Real preset list from getSettings (v29 item 3 strip).
    pub presets: Vec<BridgePreset>,
    /// Backend supervision decision (v41): spawned pid / reused.
    pub lifecycle: String,
}

/// Connect + handshake + read-only fetches. Never panics; failures
/// become `live: false` with the reason in `status` (UI fallback).
/// Backend supervision (v41 item 1): if the bridge socket does
/// not answer a hello, spawn the backend binary exe-relative
/// (`compressO` beside this executable, as in the packaged
/// layout; repo-relative dev path as fallback) with
/// `--background`, PDEATHSIG backstop, env inherited (so an
/// isolated XDG_DATA_HOME flows to the child). If a backend
/// already answers, reuse it — never spawn a second. Returns
/// the decision string for the status line. Runs only on the
/// background probe thread; blocking here is fine.
static SPAWNED_BACKEND: std::sync::Mutex<Option<std::process::Child>> =
    std::sync::Mutex::new(None);

extern "C" {
    #[cfg(target_os = "linux")]
    fn prctl(option: i32, arg2: u64) -> i32;
    fn getppid() -> i32;
    fn _exit(status: i32) -> !;
    fn kill(pid: i32, sig: i32) -> i32;
}

fn backend_binary() -> Option<std::path::PathBuf> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("compressO"));
        }
    }
    candidates.push(std::path::PathBuf::from("src-tauri/target/debug/compressO"));
    candidates.into_iter().find(|p| p.exists())
}

/// Persistent holder connection (v41 fix): a --background
/// backend auto-quits when its last CLI client disconnects
/// ("The command line is done, quitting the app it started" —
/// proven in the first lifecycle run). The FIRST hello stream
/// we open is therefore kept for the backend's whole lifetime;
/// only after it is established may throwaway probe hellos
/// come and go.
static HOLDER: std::sync::Mutex<Option<std::os::unix::net::UnixStream>> =
    std::sync::Mutex::new(None);

/// Connect + hello once. On success returns (stream, ready);
/// the caller decides whether to keep the stream as holder.
fn hello_once(
    sock: &std::path::Path,
) -> Option<(std::os::unix::net::UnixStream, bool)> {
    use std::io::{BufRead as _, BufReader as _, Write as _};
    let mut stream = std::os::unix::net::UnixStream::connect(sock).ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
    stream
        .write_all(b"{\"type\":\"hello\",\"client\":\"gpui-lifecycle\"}\n")
        .ok()?;
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_err() || line.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(&line).ok()?;
    let protocol_ok = v.get("protocol").and_then(Value::as_u64) == Some(PROTOCOL_VERSION);
    if !protocol_ok {
        return None;
    }
    let ready = v["tools"]["ready"].as_bool() == Some(true);
    // Recover the stream from the reader (into_inner on BufReader
    // returns the underlying stream; buffered excess is dropped —
    // the backend sends nothing more until we ask).
    Some((reader.into_inner(), ready))
}

/// Hello once returning the full `tools` status object
/// (v44 Preparation surface): {phase,message,ready,error,progress}.
fn hello_tools_once(sock: &std::path::Path) -> Option<(std::os::unix::net::UnixStream, Value)> {
    use std::io::{BufRead as _, BufReader as _, Write as _};
    let mut stream = std::os::unix::net::UnixStream::connect(sock).ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
    stream
        .write_all(b"{\"type\":\"hello\",\"client\":\"gpui-prep\"}\n")
        .ok()?;
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_err() || line.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(&line).ok()?;
    if v.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
        return None;
    }
    let tools = v.get("tools")?.clone();
    if !tools.is_object() {
        return None;
    }
    Some((reader.into_inner(), tools))
}

/// One Preparation poll (v44): sleep out the poll cadence, then
/// a single hello tools snapshot. The first answered hello
/// stream is kept as the lifecycle holder (auto-quit guard).
pub fn prep_poll_via_bridge() -> Result<Value, String> {
    std::thread::sleep(std::time::Duration::from_millis(700));
    let sock = socket_path().ok_or_else(|| "no socket path".to_string())?;
    let (stream, tools) =
        hello_tools_once(&sock).ok_or_else(|| "backend hello not answered yet".to_string())?;
    if let Ok(mut slot) = HOLDER.lock() {
        if slot.is_none() {
            *slot = Some(stream);
        }
    }
    Ok(tools)
}

fn try_hello_once(sock: &std::path::Path) -> bool {
    matches!(hello_once(sock), Some((_, true)))
}

fn wait_until_ready(sock: &std::path::Path, budget_secs: u64) -> bool {
    for _ in 0..(budget_secs * 2) {
        if try_hello_once(sock) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

pub fn ensure_backend(sock: &std::path::Path) -> String {
    // First hello becomes the holder (kept open) — see HOLDER.
    if let Some((stream, ready)) = hello_once(sock) {
        if let Ok(mut slot) = HOLDER.lock() {
            *slot = Some(stream);
        }
        if ready {
            return "reused (already running)".to_string();
        }
        return if wait_until_ready(sock, 90) {
            "reused (was starting; tools now ready)".to_string()
        } else {
            "reused (still starting after 90s)".to_string()
        };
    }
    let Some(bin) = backend_binary() else {
        return "unavailable (no backend binary exe-relative or dev path)".to_string();
    };
    use std::os::unix::process::CommandExt as _;
    let mut cmd = std::process::Command::new(&bin);
    unsafe {
        cmd.arg("--background")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .pre_exec(|| unsafe {
                // PDEATHSIG backstop (stream.rs pattern): if the GPUI
                // parent dies any way, kernel SIGTERMs the backend.
                // Linux-only; on macOS the getppid guard plus
                // reap_spawned_backend on quit cover this.
                #[cfg(target_os = "linux")]
                if prctl(1, 15) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if getppid() == 1 {
                    _exit(1);
                }
                Ok(())
            });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return format!("spawn failed ({bin:?}: {e})"),
    };
    let pid = child.id();
    if let Ok(mut slot) = SPAWNED_BACKEND.lock() {
        *slot = Some(child);
    }
    for _ in 0..180 {
        if let Some((stream, ready)) = hello_once(sock) {
            // First successful hello = holder (never dropped
            // until reap) so the backend cannot auto-quit on a
            // probe disconnect while tools extract.
            if let Ok(mut slot) = HOLDER.lock() {
                *slot = Some(stream);
            }
            if ready || wait_until_ready(sock, 90) {
                return format!("spawned pid {pid} ({})", bin.display());
            }
            return format!("spawned pid {pid} but tools not ready in 90s");
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    format!("spawned pid {pid} but socket never answered in 90s")
}

/// Clean-quit reaping (v41 item 2): SIGTERM the backend WE
/// spawned, wait up to 5s, SIGKILL fallback, reap. No-op when
/// the backend was reused (not ours to kill).
pub fn reap_spawned_backend() {
    let child = match SPAWNED_BACKEND.lock() {
        Ok(mut slot) => slot.take(),
        Err(_) => None,
    };
    let Some(mut child) = child else { return };
    let pid = child.id() as i32;
    unsafe {
        kill(pid, 15);
    }
    let waited = |child: &mut std::process::Child, rounds: u32| -> bool {
        for _ in 0..rounds {
            match child.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(500)),
                Err(_) => return true,
            }
        }
        false
    };
    if waited(&mut child, 6) {
        eprintln!("lifecycle: reaped spawned backend pid {pid} (SIGTERM)");
    } else {
        // Drop the holder: our last-client disconnect makes a
        // --background backend quit by itself ("command line done").
        if let Ok(mut slot) = HOLDER.lock() {
            let _ = slot.take();
        }
        if waited(&mut child, 4) {
            eprintln!("lifecycle: reaped spawned backend pid {pid} (holder drop)");
        } else {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("lifecycle: SIGKILL fallback reaped spawned backend pid {pid}");
        }
        return;
    }
    if let Ok(mut slot) = HOLDER.lock() {
        let _ = slot.take();
    }
}

pub fn probe_and_fetch() -> BridgeData {
    let path = match socket_path() {
        Some(p) => p,
        None => {
            return BridgeData {
                status: "unavailable (no socket path) — DummyAdapter fallback".into(),
                live: false,
                history_rows: Vec::new(),
                queue_rows: Vec::new(),
                queue_paused: None,
                domain_settings: None,
                domain_typed: None,
                presets: Vec::new(),
                lifecycle: "no socket path".into(),
            }
        }
    };
    let lifecycle = ensure_backend(&path);
    let fallback = |status: String| BridgeData {
        status,
        live: false,
        history_rows: Vec::new(),
        queue_rows: Vec::new(),
        queue_paused: None,
        domain_settings: None,
        domain_typed: None,
        presets: Vec::new(),
        lifecycle: lifecycle.clone(),
    };
    let mut client = match BridgeClient::connect_at(&path) {
        Ok(c) => c,
        Err(e) => return fallback(format!("unavailable ({e}) — DummyAdapter fallback")),
    };
    if let Err(e) = client.handshake() {
        return fallback(format!("unavailable ({e}) — DummyAdapter fallback"));
    }
    let settings = client.get_settings().unwrap_or(Value::Null);
    // Typed parse first (v9 structs); tolerant scanner as fallback.
    let (names, presets) = serde_json::from_value::<BridgeSettings>(settings.clone())
        .map(|s| (s.preset_names(), s.presets))
        .unwrap_or_else(|_| (collect_names(&settings), Vec::new()));
    let preview = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let status = format!(
        "live bridge (protocol {PROTOCOL_VERSION} at {}, preset names: {preview}) · backend: {lifecycle}",
        path.display()
    );
    let history_rows = client.get_history_rows(20).unwrap_or_default();
    let (paused, queue_rows) = client.get_queue().unwrap_or((false, Vec::new()));
    let domain_settings = client.get_domain_settings().ok();
    let domain_typed = domain_settings
        .as_ref()
        .and_then(|v| serde_json::from_value::<BridgeDomainSettings>(v.clone()).ok());
    BridgeData {
        status,
        live: true,
        history_rows,
        queue_rows,
        queue_paused: Some(paused),
        domain_settings,
        domain_typed,
        presets,
        lifecycle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    fn mock_server(path: &std::path::Path) {
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path).expect("bind mock socket");
        let capture_path = path.with_extension("capture.jsonl");
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut writer = stream;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).expect("read");
                if n == 0 {
                    break;
                }
                let owned: String;
                let resp: &str = if line.contains("\"hello\"") {
                    r#"{"type":"hello","protocol":3,"settingsReady":true,"tools":{"ready":true}}"#
                } else if line.contains("queueAction") {
                    r#"{"type":"queueUpdated","action":"pause","paused":true,"active":false}"#
                } else if line.contains("getSettingsConfig") {
                    r#"{"type":"domainSettings","settings":{"playCompletionSound":true,"useHardwareAcceleration":false,"preserveFolderStructure":true,"saveLargerOutputs":false,"replaceOriginalFiles":true,"copyOutputToClipboard":false,"copyBatchOutputToClipboard":true,"showMenuBarIcon":false,"watchClipboard":true,"enableAudioWaveforms":false,"autoCompress":true,"retryTargetSizeOnCpu":false,"enableVideoPreviews":true,"preventSleepWhileCompressing":false,"keepScreenOnWhileCompressing":true,"openInMenuBarOnly":false,"outputFileNameTemplate":"{name} (compressed)","saveLocation":"ask","saveFolder":"/tmp/out","dropZoneVideoPresetId":"std","dropZoneImagePresetId":"small","dropZoneAudioPresetId":"","dropZoneDocumentPresetId":"","watchedFolders":[],"cpuThreadLimit":2}}"#
                } else if line.contains("updateSettingsConfig") {
                    // v17 round-trip: capture the patch verbatim and echo
                    // its keys (sorted) as updatedKeys, like the real server.
                    let v: serde_json::Value = serde_json::from_str(&line)
                        .unwrap_or(serde_json::Value::Null);
                    let patch = v.get("patch").cloned().unwrap_or(serde_json::Value::Null);
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&capture_path)
                    {
                        use std::io::Write as _;
                        let _ = writeln!(f, "{patch}");
                    }
                    let mut keys: Vec<String> = patch
                        .as_object()
                        .map(|o| o.keys().cloned().collect())
                        .unwrap_or_default();
                    keys.sort();
                    owned = serde_json::json!({
                        "type": "domainSettings",
                        "settings": {},
                        "updatedKeys": keys,
                    })
                    .to_string();
                    &owned
                } else if line.contains("getSettings") {
                    r#"{"type":"settings","settings":{"presets":[{"id":"std","name":"Standard","mediaType":"video","isDefault":true},{"id":"small","name":"Small","mediaType":"video","isDefault":false}],"defaultPresetIds":{"video":"std"}}}"#
                } else if line.contains("getPreset") {
                    r#"{"type":"preset","preset":{"id":"std","name":"Standard"}}"#
                } else if line.contains("getHistory") {
                    r#"{"type":"history","total":1,"entries":[{"originalPath":"/v/clip.mp4","mediaType":"video","outputPath":"/v/clip (compressed).mp4"}]}"#
                } else if line.contains("getQueue") {
                    r#"{"type":"queue","paused":true,"active":false,"items":[{"path":"/d/movie.mkv","status":"waiting","presetName":"Standard"}]}"#
                } else {
                    r#"{"type":"error","message":"mock: unknown type"}"#
                };
                writer
                    .write_all(format!("{resp}\n").as_bytes())
                    .expect("write");
                writer.flush().expect("flush");
            }
        });
    }

    #[test]
    fn handshake_and_read_only_requests_over_mock_socket() {
        let path = PathBuf::from(format!(
            "/tmp/opencode/gpui-bridge-test-{}.sock",
            std::process::id()
        ));
        mock_server(&path);
        let mut client = BridgeClient::connect_at(&path).expect("connect");
        client.handshake().expect("handshake");
        let settings = client.get_settings().expect("getSettings");
        assert_eq!(collect_names(&settings), vec!["Standard", "Small"]);
        let typed = client.get_settings_typed().expect("getSettings typed");
        assert_eq!(typed.preset_names(), vec!["Standard", "Small"]);
        assert_eq!(
            typed.default_preset_name("video").as_deref(),
            Some("Standard")
        );
        let qa = client.queue_action("pause").expect("queueAction pause");
        assert_eq!(qa["paused"], true);
        let upd = client
            .update_settings_config(json!({ "playCompletionSound": false }))
            .expect("updateSettingsConfig");
        assert_eq!(upd["updatedKeys"][0], "playCompletionSound");
        let domain = client.get_domain_settings().expect("getDomainSettings");
        assert_eq!(domain["playCompletionSound"], true);
        assert_eq!(domain["useHardwareAcceleration"], false);
        let typed = client
            .get_domain_settings_typed()
            .expect("getDomainSettings typed");
        assert!(typed.play_completion_sound);
        assert!(!typed.use_hardware_acceleration);
        assert!(typed.preserve_folder_structure);
        assert!(!typed.save_larger_outputs);
        assert!(typed.replace_original_files);
        let preset = client.get_preset("Standard").expect("getPreset");
        assert_eq!(preset["preset"]["name"], "Standard");
        let hist = client.get_history_rows(20).expect("getHistory");
        assert_eq!(
            hist,
            vec!["history: /v/clip.mp4 (video) → /v/clip (compressed).mp4".to_string()]
        );
        let (paused, queue) = client.get_queue().expect("getQueue");
        assert!(paused);
        assert_eq!(
            queue,
            vec!["queue: /d/movie.mkv — waiting preset=Standard".to_string()]
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn domain_settings_typed_reads_every_field() {
        let path = PathBuf::from(format!(
            "/tmp/opencode/gpui-bridge-test2-{}.sock",
            std::process::id()
        ));
        mock_server(&path);
        let mut client = BridgeClient::connect_at(&path).expect("connect");
        client.handshake().expect("handshake");
        let t = client
            .get_domain_settings_typed()
            .expect("getDomainSettings typed (all keys)");
        // Every bool switch (16) with a distinct pattern value.
        assert!(t.preserve_folder_structure);
        assert!(!t.save_larger_outputs);
        assert!(t.replace_original_files);
        assert!(!t.copy_output_to_clipboard);
        assert!(t.copy_batch_output_to_clipboard);
        assert!(!t.show_menu_bar_icon);
        assert!(t.watch_clipboard);
        assert!(t.play_completion_sound);
        assert!(!t.enable_audio_waveforms);
        assert!(t.auto_compress);
        assert!(!t.use_hardware_acceleration);
        assert!(!t.retry_target_size_on_cpu);
        assert!(t.enable_video_previews);
        assert!(!t.prevent_sleep_while_compressing);
        assert!(t.keep_screen_on_while_compressing);
        assert!(!t.open_in_menu_bar_only);
        // String / option / vec fields.
        assert_eq!(t.output_file_name_template, "{name} (compressed)");
        assert_eq!(t.save_location, "ask");
        assert_eq!(t.save_folder.as_deref(), Some("/tmp/out"));
        assert_eq!(t.drop_zone_video_preset_id, "std");
        assert_eq!(t.drop_zone_image_preset_id, "small");
        assert_eq!(t.drop_zone_audio_preset_id, "");
        assert_eq!(t.drop_zone_document_preset_id, "");
        assert_eq!(t.cpu_thread_limit, Some(2));
        assert!(t.watched_folders.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn settings_writeback_patch_round_trips_all_switches() {
        let path = PathBuf::from(format!(
            "/tmp/opencode/gpui-bridge-test3-{}.sock",
            std::process::id()
        ));
        let capture_path = path.with_extension("capture.jsonl");
        let _ = std::fs::remove_file(&capture_path);
        mock_server(&path);
        let mut client = BridgeClient::connect_at(&path).expect("connect");
        client.handshake().expect("handshake");
        // Every bool switch with values flipped vs the read fixture,
        // plus one string key — the debounced write-back patch shape.
        let patch = json!({
            "preserveFolderStructure": false,
            "saveLargerOutputs": true,
            "replaceOriginalFiles": false,
            "copyOutputToClipboard": true,
            "copyBatchOutputToClipboard": false,
            "showMenuBarIcon": true,
            "watchClipboard": false,
            "playCompletionSound": false,
            "enableAudioWaveforms": true,
            "autoCompress": false,
            "useHardwareAcceleration": true,
            "retryTargetSizeOnCpu": true,
            "enableVideoPreviews": false,
            "preventSleepWhileCompressing": true,
            "keepScreenOnWhileCompressing": false,
            "openInMenuBarOnly": true,
            "saveLocation": "sameFolder",
        });
        let upd = client
            .update_settings_config(patch.clone())
            .expect("updateSettingsConfig round-trip");
        let mut want_keys: Vec<String> = patch
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        want_keys.sort();
        let got_keys: Vec<String> = upd["updatedKeys"]
            .as_array()
            .expect("updatedKeys array")
            .iter()
            .map(|k| k.as_str().expect("key string").to_string())
            .collect();
        assert_eq!(got_keys, want_keys);
        // The mock captured the exact patch bytes the client sent.
        let captured_text = std::fs::read_to_string(&capture_path)
            .expect("capture file written by mock");
        let captured: serde_json::Value = serde_json::from_str(
            captured_text.lines().last().expect("one capture line"),
        )
        .expect("captured patch parses");
        assert_eq!(
            captured.as_object().unwrap().len(),
            patch.as_object().unwrap().len()
        );
        for (k, v) in patch.as_object().unwrap() {
            assert_eq!(captured[k], *v, "patch key {k} round-trips");
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&capture_path);
    }

    #[test]
    fn missing_socket_falls_back() {
        let path = PathBuf::from("/tmp/opencode/gpui-bridge-test-does-not-exist.sock");
        let _ = std::fs::remove_file(&path);
        assert!(BridgeClient::connect_at(&path).is_err());
        assert!(socket_path().is_some());
    }

    #[test]
    fn rows_format_missing_fields() {
        let e = json!({ "originalPath": "/a.mp4", "mediaType": "video" });
        assert_eq!(history_row(&e), "history: /a.mp4 (video) → (not saved)");
        let q = json!({ "path": "/b.mkv", "status": "done" });
        assert_eq!(queue_row(&q), "queue: /b.mkv — done");
    }
}

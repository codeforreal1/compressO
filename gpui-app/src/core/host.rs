//! Tauri-free host abstraction for the native GPUI CompressO backend.
//!
//! Replaces `tauri::AppHandle`, `tauri::Emitter`, `tauri::Manager`, `tauri::async_runtime`,
//! and `tauri::utils::io::read_line` with lightweight, zero-Tauri native primitives:
//! - `AppHandle`: cheap `Clone + Send + Sync + Default` handle carrying no Tauri runtime.
//! - `StaticPaths` / `HostPaths`: resolves `app_data_dir`, `app_cache_dir`, `app_log_dir`, etc.
//!   using `crate::core::paths` (`com.compresso.dev` in dev, `com.compresso.app` in release).
//! - `EventBus` / `EventSink`: broadcasts backend events (`BatchMediaCompressionProgress`,
//!   `history-changed`, `drop-queue-changed`, etc.) to any number of subscribers (GPUI UI, tests).
//! - `runtime()`: global multi-threaded Tokio runtime for async backend tasks.
//! - `read_line()`: CR/LF-aware line reader matching `tauri::utils::io::read_line` for FFmpeg pipes.

use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;
use serde_json::Value;
use tokio::runtime::Runtime;
use tokio::sync::broadcast;

use super::paths;

/// Lightweight Tauri-free host handle passed through ported `src-tauri` core/sys functions.
#[derive(Clone, Debug, Default)]
pub struct AppHandle;

/// Minimal package metadata matching `AppHandle::package_info().version`.
pub struct PackageInfo {
    pub version: &'static str,
}

impl AppHandle {
    pub fn new() -> Self {
        Self
    }

    pub fn package_info(&self) -> PackageInfo {
        PackageInfo {
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    /// Native GPUI always has an active window when running interactively.
    pub fn get_webview_window(&self, _label: &str) -> Option<()> {
        Some(())
    }

    /// Broadcast an event through the global `EventBus` / installed `EventSink`.
    pub fn emit(&self, event: &str, payload: impl Serialize) -> Result<(), String> {
        let val = serde_json::to_value(payload).unwrap_or(Value::Null);
        emit_event(event, val);
        Ok(())
    }

    /// Targeted-window emit (broadcasts on the native EventBus with window label metadata).
    pub fn emit_to(&self, label: &str, event: &str, payload: impl Serialize) -> Result<(), String> {
        let val = serde_json::to_value(payload).unwrap_or(Value::Null);
        emit_to_window_val(label, event, val);
        Ok(())
    }

    /// Registers a synchronous listener for `event` (matches `tauri::Listener::listen_any`).
    pub fn listen_any<F>(&self, event: impl Into<String>, handler: F) -> EventId
    where
        F: Fn(EventPayload) + Send + Sync + 'static,
    {
        register_listener(event.into(), Arc::new(handler))
    }

    /// Removes a listener previously registered with `listen_any`.
    pub fn unlisten(&self, id: EventId) {
        unregister_listener(id);
    }
}

/// Global multi-threaded Tokio runtime (replaces `tauri::async_runtime`).
pub fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("compresso-bg")
            // Nested async compression futures + zune_jpeg/image decoders exceed
            // the default 2 MB worker stack in debug builds (e.g. JPG -> JXL).
            .thread_stack_size(8 * 1024 * 1024)
            .build()
            .expect("Failed to create CompressO Tokio runtime")
    })
}

pub fn spawn<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(future)
}

pub fn spawn_blocking<F, R>(f: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(f)
}

// ---------------------------------------------------------------------------
// Host Paths
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct StaticPaths {
    pub app_data_dir: Option<PathBuf>,
    pub app_config_dir: Option<PathBuf>,
    pub app_cache_dir: Option<PathBuf>,
    pub app_local_data_dir: Option<PathBuf>,
    pub app_log_dir: Option<PathBuf>,
    pub resource_dir: Option<PathBuf>,
}

impl StaticPaths {
    /// Default native OS paths for CompressO (`com.compresso.dev` in dev, `com.compresso.app` in release).
    pub fn native_default() -> Self {
        let data = paths::app_data_dir();
        let cache = paths::app_cache_dir();
        let logs = paths::app_log_dir();
        let resource = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from));
        Self {
            app_data_dir: data.clone(),
            app_config_dir: data.clone(),
            app_cache_dir: cache,
            app_local_data_dir: data,
            app_log_dir: logs,
            resource_dir: resource,
        }
    }
}

pub trait HostPaths: Send + Sync {
    fn app_data_dir(&self) -> Option<PathBuf>;
    fn app_config_dir(&self) -> Option<PathBuf>;
    fn app_cache_dir(&self) -> Option<PathBuf>;
    fn app_local_data_dir(&self) -> Option<PathBuf>;
    fn app_log_dir(&self) -> Option<PathBuf>;
    fn resource_dir(&self) -> Option<PathBuf>;
}

impl HostPaths for StaticPaths {
    fn app_data_dir(&self) -> Option<PathBuf> {
        self.app_data_dir.clone()
    }
    fn app_config_dir(&self) -> Option<PathBuf> {
        self.app_config_dir.clone()
    }
    fn app_cache_dir(&self) -> Option<PathBuf> {
        self.app_cache_dir.clone()
    }
    fn app_local_data_dir(&self) -> Option<PathBuf> {
        self.app_local_data_dir.clone()
    }
    fn app_log_dir(&self) -> Option<PathBuf> {
        self.app_log_dir.clone()
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }
}

static HOST_PATHS: OnceLock<Arc<dyn HostPaths>> = OnceLock::new();

pub fn init_native_host() -> bool {
    init_plain_host(StaticPaths::native_default())
}

pub fn init_plain_host(paths: StaticPaths) -> bool {
    let sink = Arc::new(BusEventSink::new());
    let _ = BUS_SINK.set(sink.clone());
    let _ = EVENT_SINK.set(sink);
    HOST_PATHS.set(Arc::new(paths)).is_ok()
}

pub fn host_paths() -> Option<&'static dyn HostPaths> {
    HOST_PATHS.get().map(|arc| arc.as_ref() as &dyn HostPaths)
}

pub fn app_data_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_data_dir())
        .or_else(paths::app_data_dir)
}

pub fn app_config_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_config_dir())
        .or_else(paths::app_data_dir)
}

pub fn app_cache_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_cache_dir())
        .or_else(paths::app_cache_dir)
}

pub fn app_local_data_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_local_data_dir())
        .or_else(paths::app_data_dir)
}

pub fn app_log_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_log_dir())
        .or_else(paths::app_log_dir)
}

pub fn resource_dir(_app: &AppHandle) -> Option<PathBuf> {
    host_paths().and_then(|h| h.resource_dir()).or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
    })
}

// ---------------------------------------------------------------------------
// Event Bus & EventSink
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct HostEvent {
    pub target_window: Option<String>,
    pub name: String,
    pub payload: Value,
}

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
    fn emit_to_window(&self, _label: &str, event: &str, payload: Value) {
        self.emit(event, payload);
    }
}

pub struct BusEventSink {
    tx: broadcast::Sender<HostEvent>,
    count: AtomicUsize,
    last: Mutex<Option<(String, Value)>>,
}

impl BusEventSink {
    pub fn new() -> Self {
        let (tx, _rx) = broadcast::channel(512);
        Self {
            tx,
            count: AtomicUsize::new(0),
            last: Mutex::new(None),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.tx.subscribe()
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    pub fn last(&self) -> Option<(String, Value)> {
        self.last.lock().ok().and_then(|g| g.clone())
    }
}

impl Default for BusEventSink {
    fn default() -> Self {
        Self::new()
    }
}

impl EventSink for BusEventSink {
    fn emit(&self, event: &str, payload: Value) {
        self.count.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut slot) = self.last.lock() {
            *slot = Some((event.to_string(), payload.clone()));
        }
        let _ = self.tx.send(HostEvent {
            target_window: None,
            name: event.to_string(),
            payload,
        });
    }

    fn emit_to_window(&self, label: &str, event: &str, payload: Value) {
        self.count.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut slot) = self.last.lock() {
            *slot = Some((event.to_string(), payload.clone()));
        }
        let _ = self.tx.send(HostEvent {
            target_window: Some(label.to_string()),
            name: event.to_string(),
            payload,
        });
    }
}

static BUS_SINK: OnceLock<Arc<BusEventSink>> = OnceLock::new();
static EVENT_SINK: OnceLock<Arc<dyn EventSink>> = OnceLock::new();

fn ensure_bus_sink() -> &'static Arc<BusEventSink> {
    BUS_SINK.get_or_init(|| {
        let sink = Arc::new(BusEventSink::new());
        let _ = EVENT_SINK.set(sink.clone());
        sink
    })
}

pub fn subscribe_events() -> broadcast::Receiver<HostEvent> {
    ensure_bus_sink().subscribe()
}

pub fn emit_event(event: &str, payload: Value) {
    dispatch_listeners(event, &payload);
    if let Some(sink) = EVENT_SINK.get() {
        sink.emit(event, payload);
    } else {
        ensure_bus_sink().emit(event, payload);
    }
}

fn emit_to_window_val(label: &str, event: &str, payload: Value) {
    dispatch_listeners(event, &payload);
    if let Some(sink) = EVENT_SINK.get() {
        sink.emit_to_window(label, event, payload);
    } else {
        ensure_bus_sink().emit_to_window(label, event, payload);
    }
}

pub fn emit_to(_app: &AppHandle, event: &str, payload: impl Serialize) {
    emit_event(event, serde_json::to_value(payload).unwrap_or(Value::Null));
}

pub fn emit_opt(_app: Option<&AppHandle>, event: &str, payload: impl Serialize) {
    emit_event(event, serde_json::to_value(payload).unwrap_or(Value::Null));
}

pub fn emit_to_window(_app: &AppHandle, label: &str, event: &str, payload: impl Serialize) {
    emit_to_window_val(
        label,
        event,
        serde_json::to_value(payload).unwrap_or(Value::Null),
    );
}

pub fn emit_to_window_opt(
    _app: Option<&AppHandle>,
    label: &str,
    event: &str,
    payload: impl Serialize,
) {
    emit_to_window_val(
        label,
        event,
        serde_json::to_value(payload).unwrap_or(Value::Null),
    );
}

// ---------------------------------------------------------------------------
// Synchronous event listeners (replaces `tauri::Listener::listen_any` + `EventListenerGuard`)
// ---------------------------------------------------------------------------

pub type EventId = u64;

#[derive(Clone, Debug)]
pub struct EventPayload {
    raw: String,
}

impl EventPayload {
    pub fn payload(&self) -> &str {
        &self.raw
    }
}

struct ListenerEntry {
    id: EventId,
    event: String,
    handler: Arc<dyn Fn(EventPayload) + Send + Sync>,
}

static LISTENERS: OnceLock<Mutex<Vec<ListenerEntry>>> = OnceLock::new();
static NEXT_LISTENER_ID: AtomicUsize = AtomicUsize::new(1);

fn listeners_cell() -> &'static Mutex<Vec<ListenerEntry>> {
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn register_listener(event: String, handler: Arc<dyn Fn(EventPayload) + Send + Sync>) -> EventId {
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::SeqCst) as u64;
    if let Ok(mut list) = listeners_cell().lock() {
        list.push(ListenerEntry { id, event, handler });
    }
    id
}

fn unregister_listener(id: EventId) {
    if let Ok(mut list) = listeners_cell().lock() {
        list.retain(|entry| entry.id != id);
    }
}

fn dispatch_listeners(event: &str, payload: &Value) {
    if event == crate::core::domain::CustomEvents::CancelInProgressCompression.as_ref() {
        if let Some(ids) = payload.get("ids").and_then(|v| v.as_array()) {
            let list: Vec<String> = ids
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            if !list.is_empty() {
                trigger_cancel(&list);
            }
        }
    }
    let matching: Vec<Arc<dyn Fn(EventPayload) + Send + Sync>> = {
        let Ok(list) = listeners_cell().lock() else {
            return;
        };
        list.iter()
            .filter(|e| e.event == event)
            .map(|e| e.handler.clone())
            .collect()
    };
    if matching.is_empty() {
        return;
    }
    let raw = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
    let evt = EventPayload { raw };
    for handler in matching {
        handler(evt.clone());
    }
}

/// Drops a registered `AppHandle::listen_any` callback when the guard goes out of scope.
pub struct EventListenerGuard {
    app: AppHandle,
    id: Option<EventId>,
}

impl EventListenerGuard {
    pub fn for_app(app: AppHandle, id: EventId) -> Self {
        Self { app, id: Some(id) }
    }
}

impl Drop for EventListenerGuard {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.app.unlisten(id);
        }
    }
}

// ---------------------------------------------------------------------------
// Cancel-by-event registry (replaces `AppHandle::listen_any` for cancellation)
// ---------------------------------------------------------------------------

struct CancelRegistration {
    id: u64,
    ids: Vec<String>,
    callback: Arc<dyn Fn() + Send + Sync>,
}

static CANCEL_REGISTRY: Mutex<Vec<CancelRegistration>> = Mutex::new(Vec::new());
static CANCEL_NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct CancelGuard(u64);

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Ok(mut reg) = CANCEL_REGISTRY.lock() {
            reg.retain(|r| r.id != self.0);
        }
    }
}

/// Trigger all active cancel watches whose id set intersects `ids`.
pub fn trigger_cancel(ids: &[String]) {
    let callbacks: Vec<Arc<dyn Fn() + Send + Sync>> = CANCEL_REGISTRY
        .lock()
        .map(|reg| {
            reg.iter()
                .filter(|r| r.ids.iter().any(|id| ids.contains(id)))
                .map(|r| r.callback.clone())
                .collect()
        })
        .unwrap_or_default();
    for cb in callbacks {
        cb();
    }
}

/// Register a cancel callback for `ids`; dropping the returned guard unregisters it.
pub fn watch_cancel(
    _app: Option<&AppHandle>,
    ids: &[String],
    on_cancel: impl Fn() + Send + Sync + 'static,
) -> Box<dyn std::any::Any + Send> {
    let id = CANCEL_NEXT_ID.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut reg) = CANCEL_REGISTRY.lock() {
        reg.push(CancelRegistration {
            id,
            ids: ids.to_vec(),
            callback: Arc::new(on_cancel),
        });
    }
    Box::new(CancelGuard(id))
}

// ---------------------------------------------------------------------------
// CR/LF-aware line reader (replaces `tauri::utils::io::read_line`)
// ---------------------------------------------------------------------------

/// Read bytes up to `\n` or `\r` (handling `\r\n` as one line ending), matching
/// `tauri::utils::io::read_line` so FFmpeg progress output streams line-by-line.
pub fn read_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> io::Result<usize> {
    let mut total = 0;
    loop {
        let available = match reader.fill_buf() {
            Ok(n) => n,
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n' || b == b'\r') {
            let delim = available[pos];
            buf.extend_from_slice(&available[..pos]);
            let mut consume = pos + 1;
            if delim == b'\r' && pos + 1 < available.len() && available[pos + 1] == b'\n' {
                consume += 1;
            }
            reader.consume(consume);
            total += consume;
            return Ok(total);
        }
        let len = available.len();
        buf.extend_from_slice(available);
        reader.consume(len);
        total += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_bus_broadcasts_events() {
        let mut rx = subscribe_events();
        emit_event("test-evt", serde_json::json!({"ok": true}));
        let evt = rx.try_recv().expect("expected event");
        assert_eq!(evt.name, "test-evt");
        assert_eq!(evt.payload["ok"], true);
    }

    #[test]
    fn read_line_splits_cr_and_lf() {
        let mut cursor = io::Cursor::new(b"frame=1\rframe=2\r\nframe=3\n");
        let mut buf = Vec::new();
        assert!(read_line(&mut cursor, &mut buf).unwrap() > 0);
        assert_eq!(buf, b"frame=1");
        buf.clear();
        assert!(read_line(&mut cursor, &mut buf).unwrap() > 0);
        assert_eq!(buf, b"frame=2");
        buf.clear();
        assert!(read_line(&mut cursor, &mut buf).unwrap() > 0);
        assert_eq!(buf, b"frame=3");
    }
}

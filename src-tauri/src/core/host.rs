//! Host path resolution injection (core Tauri-coupling audit, v33).
//!
//! Core/sys modules historically resolved app directories through
//! `AppHandle::path()` at every call site. This module lets the
//! hosting shell install plain path resolvers once at startup:
//! the Tauri shell installs values resolved from its own
//! `AppHandle` (identical directories, hoisted to one place), and
//! a CLI/GPUI host without Tauri installs explicit directories.
//! Helpers below are resolver-first and fall back to the
//! `AppHandle` argument when no host is installed, so behavior
//! under the existing Tauri shell is unchanged.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Plain value object holding the resolved host directories.
#[derive(Debug, Clone, Default)]
pub struct StaticPaths {
    pub app_data_dir: Option<PathBuf>,
    pub app_config_dir: Option<PathBuf>,
    pub app_cache_dir: Option<PathBuf>,
    pub app_local_data_dir: Option<PathBuf>,
    pub app_log_dir: Option<PathBuf>,
    pub resource_dir: Option<PathBuf>,
}

/// Injectable host directory resolver. Implementations must return
/// stable directories for the process lifetime.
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

/// Install host paths resolved from the Tauri shell's AppHandle.
/// Call once during app setup, before any core path resolution.
pub fn init_tauri_host(app: &AppHandle) {
    let path = app.path();
    let _ = HOST_PATHS.set(Arc::new(StaticPaths {
        app_data_dir: path.app_data_dir().ok(),
        app_config_dir: path.app_config_dir().ok(),
        app_cache_dir: path.app_cache_dir().ok(),
        app_local_data_dir: path.app_local_data_dir().ok(),
        app_log_dir: path.app_log_dir().ok(),
        resource_dir: path.resource_dir().ok(),
    }));
    // The sink needs a concrete Wry handle; the shell always runs
    // Wry (`AppHandle` = `AppHandle<Wry>`). Other runtimes would
    // fall back to AppHandle emits in `emit_to`.
    let _ = install_event_sink(Arc::new(TauriEventSink {
        app: app.clone(),
    }));
}

/// Install explicit host paths for a non-Tauri host (CLI/GPUI).
/// Returns false when a host was already installed.
static PLAIN_SINK: OnceLock<Arc<PlainEventSink>> = OnceLock::new();

/// The counting plain sink installed by `init_plain_host` (also
/// accessible to tests/diagnostics without a trait-object downcast).
pub fn plain_sink() -> Option<&'static PlainEventSink> {
    PLAIN_SINK.get().map(|arc| arc.as_ref())
}

pub fn init_plain_host(paths: StaticPaths) -> bool {
    let plain = Arc::new(PlainEventSink::default());
    let _ = PLAIN_SINK.set(plain.clone());
    let _ = install_event_sink(plain);
    HOST_PATHS.set(Arc::new(paths)).is_ok()
}

pub fn host_paths() -> Option<&'static dyn HostPaths> {
    HOST_PATHS.get().map(|arc| arc.as_ref() as &dyn HostPaths)
}

pub fn is_initialized() -> bool {
    HOST_PATHS.get().is_some()
}

pub fn app_data_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_data_dir())
        .or_else(|| app.path().app_data_dir().ok())
}

pub fn app_config_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_config_dir())
        .or_else(|| app.path().app_config_dir().ok())
}

pub fn app_cache_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_cache_dir())
        .or_else(|| app.path().app_cache_dir().ok())
}

pub fn app_local_data_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_local_data_dir())
        .or_else(|| app.path().app_local_data_dir().ok())
}

pub fn app_log_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.app_log_dir())
        .or_else(|| app.path().app_log_dir().ok())
}

pub fn resource_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    host_paths()
        .and_then(|h| h.resource_dir())
        .or_else(|| app.path().resource_dir().ok())
}

// ---------------------------------------------------------------------------
// Event sink (v34 stage 2): core emit sites go through an injected
// sink instead of AppHandle.emit directly. Event names and
// payloads are unchanged. The Tauri sink forwards to
// AppHandle.emit / emit_to (identical deliveries); the plain sink
// (CLI/GPUI hosts) counts events and remembers the last one for
// diagnostics — no socket forwarding (bridge protocol has its own
// message types and is unaffected).

/// Injection point for core event emission.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: serde_json::Value);
    /// Targeted-window delivery; default broadcasts via `emit`.
    fn emit_to_window(&self, _label: &str, event: &str, payload: serde_json::Value) {
        self.emit(event, payload);
    }
}

/// Tauri-backed sink: forwards to the shell's AppHandle.
pub struct TauriEventSink {
    app: AppHandle,
}

impl EventSink for TauriEventSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.app.emit(event, payload);
    }
    fn emit_to_window(&self, label: &str, event: &str, payload: serde_json::Value) {
        let _ = self.app.emit_to(label, event, payload);
    }
}

/// Plain-host sink (CLI/GPUI): no transport — counts events and
/// retains the most recent (name, payload) for tests/diagnostics.
#[derive(Default)]
pub struct PlainEventSink {
    count: std::sync::atomic::AtomicUsize,
    last: Mutex<Option<(String, serde_json::Value)>>,
}

impl PlainEventSink {
    pub fn count(&self) -> usize {
        self.count.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub fn last(&self) -> Option<(String, serde_json::Value)> {
        self.last.lock().ok().and_then(|g| g.clone())
    }
}

impl EventSink for PlainEventSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut slot) = self.last.lock() {
            *slot = Some((event.to_string(), payload));
        }
    }
}

static EVENT_SINK: OnceLock<Arc<dyn EventSink>> = OnceLock::new();

pub fn event_sink() -> Option<&'static dyn EventSink> {
    EVENT_SINK.get().map(|arc| arc.as_ref() as &dyn EventSink)
}

fn install_event_sink(sink: Arc<dyn EventSink>) -> bool {
    EVENT_SINK.set(sink).is_ok()
}

/// Emit through the installed sink; no-op when none is installed
/// (plain hosts install a counting sink via `init_plain_host`).
pub fn emit_event(event: &str, payload: serde_json::Value) {
    if let Some(sink) = event_sink() {
        sink.emit(event, payload);
    }
}

/// Emit preferring the installed sink, falling back to the given
/// AppHandle (legacy sites that still hold one). Identical event
/// name/payload either way; errors are dropped like today’s sites.
pub fn emit_to<R: Runtime>(app: &AppHandle<R>, event: &str, payload: impl serde::Serialize) {
    if let Some(sink) = event_sink() {
        sink.emit(
            event,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        );
        return;
    }
    let _ = app.emit(
        event,
        serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
    );
}

/// Optional-handle variant for parameterized constructors: sink if
/// installed, else the handle if present, else dropped (counted
/// only when a plain sink is installed).
pub fn emit_opt<R: Runtime>(
    app: Option<&AppHandle<R>>,
    event: &str,
    payload: impl serde::Serialize,
) {
    if let Some(sink) = event_sink() {
        sink.emit(
            event,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        );
        return;
    }
    if let Some(app) = app {
        let _ = app.emit(
            event,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        );
    }
}

/// Targeted-window emit with the same sink-first semantics.
pub fn emit_to_window_opt<R: Runtime>(
    app: Option<&AppHandle<R>>,
    label: &str,
    event: &str,
    payload: impl serde::Serialize,
) {
    if let Some(sink) = event_sink() {
        sink.emit_to_window(
            label,
            event,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        );
        return;
    }
    if let Some(app) = app {
        let _ = app.emit_to(
            label,
            event,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
        );
    }
}

// ---------------------------------------------------------------------------
// Cancel-by-event watch (v34 stage 3): replaces direct
// AppHandle.listen_any sites for CancelInProgressCompression.
// Tauri hosts install a real listener (identical payload matching);
// plain hosts register callbacks in a process-global registry
// that the host drives via `trigger_cancel` (e.g. a GPUI Cancel
// button or a bridge cancel message). The returned token must be
// held for the watch to stay active; dropping it unregisters.

use std::sync::Mutex as StdMutex;
use tauri::Listener as _;

struct PlainRegistration {
    id: u64,
    ids: Vec<String>,
    callback: Arc<dyn Fn() + Send + Sync>,
}

static CANCEL_REGISTRY: StdMutex<Vec<PlainRegistration>> = StdMutex::new(Vec::new());
static CANCEL_NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct PlainCancelGuard(u64);

impl Drop for PlainCancelGuard {
    fn drop(&mut self) {
        if let Ok(mut reg) = CANCEL_REGISTRY.lock() {
            reg.retain(|r| r.id != self.0);
        }
    }
}

/// Fire registered plain-host cancel callbacks whose id set
/// intersects `ids`. Tauri hosts do not need this (their listener
/// fires from the real event); calling it is harmless.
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

/// Watch for a cancel event matching any of `ids`; invoke
/// `on_cancel` on match. With an AppHandle this installs the same
/// `listen_any` subscription the call sites used before (payload
/// `{"ids":[...]}` matching unchanged); without one it registers
/// in the plain registry (see `trigger_cancel`).
pub fn watch_cancel(
    app: Option<&AppHandle>,
    ids: &[String],
    on_cancel: impl Fn() + Send + Sync + 'static,
) -> Box<dyn std::any::Any + Send> {
    match app {
        Some(app) => {
            let ids_vec = ids.to_vec();
            let callback = Arc::new(on_cancel);
            let cb = callback.clone();
            let event_id = app.listen_any(
                crate::core::domain::CustomEvents::CancelInProgressCompression.as_ref(),
                move |event| {
                    let matches = serde_json::from_str::<serde_json::Value>(event.payload())
                        .ok()
                        .and_then(|payload| {
                            payload.get("ids").and_then(|value| value.as_array()).cloned()
                        })
                        .is_some_and(|values| {
                            values.iter().any(|value| {
                                value.as_str().is_some_and(|id| {
                                    ids_vec.iter().any(|candidate| candidate == id)
                                })
                            })
                        });
                    if matches {
                        cb();
                    }
                },
            );
            Box::new(crate::utils::event::EventListenerGuard::for_app(
                app.clone(),
                event_id,
            ))
        }
        None => {
            let id = CANCEL_NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if let Ok(mut reg) = CANCEL_REGISTRY.lock() {
                reg.push(PlainRegistration {
                    id,
                    ids: ids.to_vec(),
                    callback: Arc::new(on_cancel),
                });
            }
            Box::new(PlainCancelGuard(id))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that install the process-global host
    /// (OnceLock first-wins across the whole test binary).
    static HOST_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn plain_host_resolves_dirs_without_tauri() {
        let _guard = HOST_TEST_LOCK.lock().unwrap();
        // OnceLock is process-global: serialized with the other
        // host tests via HOST_TEST_LOCK.
        let root = std::env::temp_dir().join("compresso-host-test");
        let installed = init_plain_host(StaticPaths {
            app_data_dir: Some(root.join("data")),
            app_config_dir: Some(root.join("config")),
            app_cache_dir: Some(root.join("cache")),
            app_local_data_dir: Some(root.join("local")),
            app_log_dir: Some(root.join("logs")),
            resource_dir: None,
        });
        assert!(installed || is_initialized());
        let host = host_paths().expect("plain host installed");
        let data = host.app_data_dir().expect("data dir resolved");
        assert!(data.ends_with("data"), "data dir: {data:?}");
        assert!(host.app_cache_dir().is_some());
        assert_eq!(host.resource_dir(), None);
    }

    #[test]
    fn plain_sink_counts_and_remembers_events() {
        let _guard = HOST_TEST_LOCK.lock().unwrap();
        // Shares the process-global sink with the paths test (which
        // installs the plain sink via init_plain_host); if this
        // test runs first it installs its own — either way the
        // installed sink must be the counting plain one because no
        // Tauri app exists in unit tests.
        if event_sink().is_none() {
            let _ = init_plain_host(StaticPaths::default());
        }
        let sink = plain_sink().expect("plain sink installed by init_plain_host");
        sink.emit("test-event", serde_json::json!({ "n": 1 }));
        sink.emit_to_window("main", "test-window-event", serde_json::json!(null));
        // emit_event free helper reaches the same sink.
        emit_event("test-free", serde_json::json!({ "ok": true }));
        let last = sink
            .last()
            .expect("plain sink retains last event")
            .0;
        assert_eq!(last, "test-free");
        assert!(sink.count() >= 3);
    }

    #[test]
    fn plain_cancel_watch_fires_on_trigger_and_unregisters_on_drop() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = hits.clone();
        let guard = watch_cancel(None, &["plain-cancel-test-id".to_string()], move || {
            hits2.fetch_add(1, Ordering::SeqCst);
        });
        trigger_cancel(&["plain-cancel-test-id".to_string()]);
        trigger_cancel(&["someone-else".to_string()]);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        drop(guard);
        trigger_cancel(&["plain-cancel-test-id".to_string()]);
        assert_eq!(hits.load(Ordering::SeqCst), 1, "dropped guard must not fire");
    }

    #[test]
    fn plain_constructors_work_without_tauri() {
        let _guard = HOST_TEST_LOCK.lock().unwrap();
        // Requires the plain host installed (other test may have
        // installed it first — OnceLock first-wins is fine here).
        if !is_initialized() {
            let root = std::env::temp_dir().join("compresso-host-test-ctors");
            // Another test may win the OnceLock race — any plain
            // host satisfies this test.
            let _ = init_plain_host(StaticPaths {
                app_data_dir: Some(root.join("data")),
                app_config_dir: Some(root.join("config")),
                app_cache_dir: Some(root.join("cache")),
                app_local_data_dir: Some(root.join("local")),
                app_log_dir: Some(root.join("logs")),
                resource_dir: None,
            });
        }
        let root = std::env::temp_dir().join("compresso-host-test-ctor-tools");
        crate::core::tool_bundle::prepare_tools_plain(None, &root)
            .expect("plain tool preparation (dev bin/)");

        let ffmpeg = crate::core::ffmpeg::FFMPEG::new_plain().expect("FFMPEG::new_plain");
        assert!(ffmpeg.get_ffmpeg_command().is_ok());
        let ffprobe = crate::core::ffprobe::FFPROBE::new_plain().expect("FFPROBE::new_plain");
        assert!(ffprobe.get_ffprobe_command().is_ok());
        let image = crate::core::image::ImageCompressor::new_plain()
            .expect("ImageCompressor::new_plain");
        assert!(image.get_pngquant_command().is_ok());
        let document = crate::core::document::DocumentCompressor::new_plain()
            .expect("DocumentCompressor::new_plain");
        let _ = document;
    }
}

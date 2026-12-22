//! The link between the command line tool (`compresso`, see `src-tauri/cli`) & the app. The command
//! line has no compression of its own: it asks the running app (started in the background when it
//! is not running) to compress its media through the drop zone's queue, with the presets & output
//! settings it chose, & is sent the progress & the results. So media compressed from the command line
//! comes out exactly as when it is dropped on the app, & shows in the queue & the history.
//!
//! It is reached through a local socket only the user can open (a Unix socket in the app's data
//! folder, or a named pipe on Windows), one JSON message per line. Requests:
//! - `{"type":"hello"}`: the app's version & whether it is ready (its tools & settings)
//! - `{"type":"getSettings"}`: the settings of `cli_settings`
//! - `{"type":"expand","inputs":[..]}`: the media of files & folders, without compressing them
//! - `{"type":"compress","inputs":[..],"job":{..}}`: compresses them (see `CliJob`), answered with
//!   `accepted`, then `progress` & `file` for each media, & `done`
//! - `{"type":"addWatchedFolder"|"updateWatchedFolder"|"removeWatchedFolder",..}`: changes the
//!   watched folders, through the window that keeps them (see `watch_folders_bridge`)
//! - `{"type":"cancel"}`: cancels the compression of this connection
//!
//! Closing the connection cancels its media not compressed yet. An app started by the command line
//! quits once it is done, unless the user opened its window or dropped media meanwhile.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use crate::core::drop_queue::{self, CliJob, DropQueueItem, DropQueueItemStatus};
use crate::core::host::AppHandle;
use crate::core::domain::CollectedFile;
use crate::sys::presets_bridge::PresetCommand;
use crate::sys::watch_folders_bridge::{PresetChanges, WatchFolderCommand};

/// Passed by the command line when it starts the app: no window is shown (nor the Dock icon), &
/// the app quits once the command line is done
pub const BACKGROUND_ARG: &str = "--background";

/// Version of the messages, raised when they change in a way older command lines cannot follow
const PROTOCOL_VERSION: u32 = 3;

/// Started by the command line, & not used by the user since: quits once the command line is done
static IS_LAUNCHED_FOR_CLI: AtomicBool = AtomicBool::new(false);
static LAUNCH_MODE_INITIALIZED: AtomicBool = AtomicBool::new(false);
static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// Initializes `IS_LAUNCHED_FOR_CLI` synchronously from CLI args before background tasks start.
pub fn init_launch_mode() {
    if !LAUNCH_MODE_INITIALIZED.swap(true, Ordering::SeqCst) && is_background_launch() {
        IS_LAUNCHED_FOR_CLI.store(true, Ordering::SeqCst);
    }
}

pub fn is_launched_for_cli() -> bool {
    IS_LAUNCHED_FOR_CLI.load(Ordering::SeqCst)
}

pub fn has_connections() -> bool {
    CONNECTIONS.load(Ordering::SeqCst) > 0
}

/// Whether the app was started by the command line (see `BACKGROUND_ARG`)
pub fn is_background_launch() -> bool {
    std::env::args().any(|arg| arg == BACKGROUND_ARG)
}

/// Whether the app was started by the command line, so its first main window stays hidden: true
/// once, so a main window opened later (e.g. from the menu bar) is shown
pub fn take_background_launch() -> bool {
    static IS_TAKEN: AtomicBool = AtomicBool::new(false);
    !IS_TAKEN.swap(true, Ordering::SeqCst) && is_background_launch()
}

/// The user opened the app's window or dropped media: an app started by the command line now
/// stays open
pub fn keep_app_open() {
    IS_LAUNCHED_FOR_CLI.store(false, Ordering::SeqCst);
}

/// Starts listening for the command line
pub fn start(app_handle: &AppHandle) {
    init_launch_mode();
    if is_launched_for_cli() {
        // Quits if the command line that started it never connects (e.g. it was stopped)
        schedule_quit_check(app_handle, std::time::Duration::from_secs(60));
    }
    let app_handle = app_handle.clone();
    crate::core::host::spawn(async move {
        if let Err(err) = listen(app_handle).await {
            log::error!("[cli] Could not listen for the command line: {}", err);
        }
    });
}

/// Where the command line reaches the app: a socket in the app's data folder (in the temporary
/// folder when that path is too long for a socket), as `compresso` finds it
#[cfg(unix)]
fn socket_path(app_handle: &AppHandle) -> Result<PathBuf, String> {
    let directory = crate::core::host::app_data_dir(app_handle)
        .ok_or_else(|| "app data dir unavailable (host resolver)".to_string())?;
    let path = directory.join("cli.sock");
    // Socket paths are limited to about 104 bytes
    if path.as_os_str().len() < 100 {
        return Ok(path);
    }
    // SAFETY: `getuid` has no preconditions
    let uid = unsafe { libc::getuid() };
    Ok(PathBuf::from(format!("/tmp/compresso-{uid}.sock")))
}

#[cfg(unix)]
async fn listen(app_handle: AppHandle) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::{UnixListener, UnixStream};

    let path = socket_path(&app_handle)?;
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).map_err(|err| err.to_string())?;
    }
    if path.exists() {
        // Left by an app that did not quit normally (only one app runs at a time)
        if UnixStream::connect(&path).await.is_ok() {
            return Err(String::from("another app is listening"));
        }
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path).map_err(|err| err.to_string())?;
    // Only the user can reach it
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .map_err(|err| err.to_string())?;
    log::info!("[cli] Listening for the command line at {}", path.display());
    loop {
        let (stream, _) = listener.accept().await.map_err(|err| err.to_string())?;
        crate::core::host::spawn(handle_connection(app_handle.clone(), stream));
    }
}

/// The named pipe of the user, as `compresso` finds it
#[cfg(windows)]
fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\com.compresso.app-{user}")
}

#[cfg(windows)]
async fn listen(app_handle: AppHandle) -> Result<(), String> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let name = pipe_name();
    // Only from this computer, & only one app at a time
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&name)
        .map_err(|err| err.to_string())?;
    log::info!("[cli] Listening for the command line at {}", name);
    loop {
        server.connect().await.map_err(|err| err.to_string())?;
        let connected = server;
        server = ServerOptions::new()
            .reject_remote_clients(true)
            .create(&name)
            .map_err(|err| err.to_string())?;
        crate::core::host::spawn(handle_connection(app_handle.clone(), connected));
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Request {
    Hello {
        #[serde(default)]
        client: Option<String>,
    },
    Log {
        level: String,
        message: String,
    },
    GetSettings,
    GetSettingsConfig {
        #[serde(default)]
        key: Option<String>,
    },
    UpdateSettingsConfig {
        patch: serde_json::Value,
    },
    GetCapabilities,
    ClearCache,
    GetHistory {
        #[serde(default)]
        limit: Option<usize>,
    },
    ClearHistory,
    GetQueue,
    QueueAction {
        action: String,
    },
    GetLogs {
        #[serde(default)]
        tail: Option<usize>,
    },
    /// Additive (GPUI migration v54): check for an app update via
    /// the same updater::check_update the Tauri command uses.
    /// Check-only: no download/install surface over the bridge.
    CheckForUpdate,
    /// Additive (GPUI migration v8): render a PDF first page to PNG
    /// via the existing hayro thumbnail path; replies with its path.
    #[serde(rename = "renderPdfPage")]
    RenderPdfPage {
        path: String,
        #[serde(default, rename = "maxLongSide")]
        max_long_side: Option<u32>,
        /// Additive (v36): 0-based page index; absent = page 1.
        #[serde(default)]
        page: Option<u32>,
    },
    Inspect {
        inputs: Vec<String>,
    },
    Expand {
        inputs: Vec<String>,
    },
    Compress {
        inputs: Vec<String>,
        #[serde(default)]
        job: CliJob,
    },
    #[serde(rename = "addWatchedFolder")]
    AddWatchedFolder {
        path: String,
        #[serde(default, rename = "isEnabled")]
        is_enabled: Option<bool>,
        #[serde(default, rename = "presetIds")]
        preset_ids: Option<PresetChanges>,
    },
    #[serde(rename = "updateWatchedFolder")]
    UpdateWatchedFolder {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        path: Option<String>,
        #[serde(default, rename = "isEnabled")]
        is_enabled: Option<bool>,
        #[serde(default, rename = "presetIds")]
        preset_ids: Option<PresetChanges>,
    },
    #[serde(rename = "removeWatchedFolder")]
    RemoveWatchedFolder {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        path: Option<String>,
    },
    #[serde(rename = "getPreset")]
    GetPreset {
        #[serde(rename = "idOrName")]
        id_or_name: String,
        #[serde(default, rename = "mediaType")]
        media_type: Option<String>,
    },
    #[serde(rename = "validateContract")]
    ValidateContract {
        contract: serde_json::Value,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default, rename = "requireName")]
        require_name: Option<bool>,
    },
    #[serde(rename = "createPreset")]
    CreatePreset {
        contract: serde_json::Value,
        #[serde(default, rename = "onConflict")]
        on_conflict: Option<String>,
    },
    #[serde(rename = "updatePreset")]
    UpdatePreset {
        #[serde(rename = "idOrName")]
        id_or_name: String,
        patch: serde_json::Value,
        #[serde(default, rename = "mediaType")]
        media_type: Option<String>,
        #[serde(default)]
        replace: Option<bool>,
        #[serde(default, rename = "ifRevision")]
        if_revision: Option<u64>,
    },
    #[serde(rename = "deletePreset")]
    DeletePreset {
        #[serde(rename = "idOrName")]
        id_or_name: String,
        #[serde(default, rename = "mediaType")]
        media_type: Option<String>,
    },
    #[serde(rename = "setDefaultPreset")]
    SetDefaultPreset {
        #[serde(rename = "idOrName")]
        id_or_name: String,
        #[serde(rename = "mediaType")]
        media_type: String,
    },
    Cancel,
}

type Writer<S> = Arc<tokio::sync::Mutex<tokio::io::WriteHalf<S>>>;

/// Sends a message (a line of JSON); fails once the command line is gone
async fn send<S: AsyncWrite>(writer: &Writer<S>, message: serde_json::Value) -> Result<(), ()> {
    let mut line = message.to_string();
    line.push('\n');
    let mut writer = writer.lock().await;
    writer.write_all(line.as_bytes()).await.map_err(|_| ())?;
    writer.flush().await.map_err(|_| ())
}

/// Counts the connections; an app started by the command line may quit once the last one closes
struct ConnectionGuard(AppHandle);

impl ConnectionGuard {
    fn new(app_handle: &AppHandle) -> Self {
        CONNECTIONS.fetch_add(1, Ordering::SeqCst);
        Self(app_handle.clone())
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
        schedule_quit_check(&self.0, std::time::Duration::from_secs(2));
    }
}

async fn handle_connection<S>(app_handle: AppHandle, stream: S)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let _guard = ConnectionGuard::new(&app_handle);
    let (reader, writer) = tokio::io::split(stream);
    let writer: Writer<S> = Arc::new(tokio::sync::Mutex::new(writer));
    let mut lines = BufReader::new(reader).lines();
    // Source reported in the initial `hello` handshake (`"cli"` or `"mcp"`)
    let mut source: &'static str = "cli";
    // The compression of this connection, cancelled if it closes first
    let mut job: Option<(String, tokio::task::JoinHandle<()>)> = None;

    while let Ok(Some(line)) = lines.next_line().await {
        let request = match serde_json::from_str::<Request>(&line) {
            Ok(request) => request,
            Err(err) => {
                let message = format!("Invalid request: {}", err);
                log::warn!("[{source}] {message}");
                let _ = send(&writer, error_message("invalidRequest", &message)).await;
                continue;
            }
        };
        let result = match request {
            Request::Hello { client } => {
                if client.as_deref() == Some("mcp") {
                    source = "mcp";
                }
                send(&writer, hello_message(&app_handle)).await
            }
            Request::Log { level, message } => {
                match level.as_str() {
                    "error" => log::error!("[{source}] {message}"),
                    "warn" => log::warn!("[{source}] {message}"),
                    _ => log::info!("[{source}] {message}"),
                }
                Ok(())
            }
            Request::GetSettings => match crate::sys::cli_settings::get() {
                Some(settings) => {
                    send(&writer, json!({ "type": "settings", "settings": settings })).await
                }
                None => {
                    let message = "The app is still starting. Try again in a moment.";
                    log::warn!("[{source}] GetSettings refused: {message}");
                    send(&writer, error_message("notReady", message)).await
                }
            },
            Request::GetSettingsConfig { key } => {
                match crate::sys::cli_ops::settings_get(&app_handle, key.as_deref(), source) {
                    Ok(message) => send(&writer, message).await,
                    Err((code, message)) => {
                        log::warn!("[{source}] GetSettingsConfig failed ({code}): {message}");
                        send(&writer, error_message(code, &message)).await
                    }
                }
            }
            Request::UpdateSettingsConfig { patch } => {
                match crate::sys::cli_ops::settings_update(&app_handle, &patch, source) {
                    Ok(message) => send(&writer, message).await,
                    Err((code, message)) => {
                        log::warn!("[{source}] UpdateSettingsConfig failed ({code}): {message}");
                        send(&writer, error_message(code, &message)).await
                    }
                }
            }
            Request::GetCapabilities => {
                let message =
                    crate::sys::cli_ops::capabilities(&app_handle, PROTOCOL_VERSION.into(), source)
                        .await;
                send(&writer, message).await
            }
            Request::ClearCache => match crate::sys::cli_ops::clear_cache(&app_handle, source).await {
                Ok(message) => send(&writer, message).await,
                Err((code, message)) => send(&writer, error_message(code, &message)).await,
            },
            Request::RenderPdfPage {
                path,
                max_long_side,
                page,
            } => {
                let message = crate::sys::cli_ops::render_pdf_page(
                    &app_handle,
                    &path,
                    max_long_side,
                    page,
                );
                send(&writer, message).await
            }
            Request::GetHistory { limit } => {
                let message = crate::sys::cli_ops::history_list(&app_handle, limit, source);
                send(&writer, message).await
            }
            Request::ClearHistory => {
                let message = crate::sys::cli_ops::history_clear(&app_handle, source);
                send(&writer, message).await
            }
            Request::GetQueue => {
                let message = crate::sys::cli_ops::queue_status(&app_handle, source);
                send(&writer, message).await
            }
            Request::QueueAction { action } => {
                match crate::sys::cli_ops::queue_action(&app_handle, &action, source) {
                    Ok(message) => send(&writer, message).await,
                    Err((code, message)) => send(&writer, error_message(code, &message)).await,
                }
            }
            Request::GetLogs { tail } => match crate::sys::cli_ops::logs(tail, source) {
                Ok(message) => send(&writer, message).await,
                Err((code, message)) => send(&writer, error_message(code, &message)).await,
            },
            Request::CheckForUpdate => {
                match crate::sys::cli_ops::check_for_update(&app_handle, source).await {
                    Ok(message) => send(&writer, message).await,
                    Err((code, message)) => send(&writer, error_message(code, &message)).await,
                }
            }
            Request::Inspect { inputs } => {
                let message = crate::sys::cli_ops::inspect(&app_handle, &inputs, source).await;
                send(&writer, message).await
            }
            Request::Expand { inputs } => {
                let expanded = expand(&app_handle, &inputs);
                log::info!(
                    "[{source}] Expanded {} input(s) -> {} supported, {} unsupported, {} unreadable",
                    inputs.len(),
                    expanded.files.len(),
                    expanded.unsupported.len(),
                    expanded.unreadable.len()
                );
                send(&writer, expanded.to_message()).await
            }
            Request::Compress {
                inputs,
                job: options,
            } => {
                if job.is_some() {
                    let message = "A compression is already running on this connection.";
                    log::warn!("[{source}] {message}");
                    send(&writer, error_message("invalidRequest", message)).await
                } else {
                    match start_job(&app_handle, &writer, &inputs, options, source).await {
                        Some(started) => {
                            job = Some(started);
                            Ok(())
                        }
                        None => Ok(()),
                    }
                }
            }
            Request::AddWatchedFolder {
                path,
                is_enabled,
                preset_ids,
            } => {
                send_watched_folders_command(
                    &app_handle,
                    &writer,
                    WatchFolderCommand::Add {
                        path,
                        is_enabled,
                        preset_ids,
                    },
                    source,
                    "addWatchedFolder",
                )
                .await
            }
            Request::UpdateWatchedFolder {
                id,
                path,
                is_enabled,
                preset_ids,
            } => {
                send_watched_folders_command(
                    &app_handle,
                    &writer,
                    WatchFolderCommand::Update {
                        id,
                        path,
                        is_enabled,
                        preset_ids,
                    },
                    source,
                    "updateWatchedFolder",
                )
                .await
            }
            Request::RemoveWatchedFolder { id, path } => {
                send_watched_folders_command(
                    &app_handle,
                    &writer,
                    WatchFolderCommand::Remove { id, path },
                    source,
                    "removeWatchedFolder",
                )
                .await
            }
            Request::GetPreset {
                id_or_name,
                media_type,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::GetPreset {
                        id_or_name,
                        media_type,
                    },
                    source,
                    "getPreset",
                )
                .await
            }
            Request::ValidateContract {
                contract,
                mode,
                require_name,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::ValidateContract {
                        contract,
                        mode,
                        require_name,
                    },
                    source,
                    "validateContract",
                )
                .await
            }
            Request::CreatePreset {
                contract,
                on_conflict,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::CreatePreset {
                        contract,
                        on_conflict,
                    },
                    source,
                    "createPreset",
                )
                .await
            }
            Request::UpdatePreset {
                id_or_name,
                patch,
                media_type,
                replace,
                if_revision,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::UpdatePreset {
                        id_or_name,
                        patch,
                        media_type,
                        replace,
                        if_revision,
                    },
                    source,
                    "updatePreset",
                )
                .await
            }
            Request::DeletePreset {
                id_or_name,
                media_type,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::DeletePreset {
                        id_or_name,
                        media_type,
                    },
                    source,
                    "deletePreset",
                )
                .await
            }
            Request::SetDefaultPreset {
                id_or_name,
                media_type,
            } => {
                send_presets_command(
                    &app_handle,
                    &writer,
                    PresetCommand::SetDefaultPreset {
                        id_or_name,
                        media_type,
                    },
                    source,
                    "setDefaultPreset",
                )
                .await
            }
            Request::Cancel => {
                if let Some((job_id, _)) = &job {
                    log::info!("[{source}] Explicit cancel requested for job {job_id}");
                    drop_queue::cancel_cli_job(&app_handle, job_id);
                }
                Ok(())
            }
        };
        if result.is_err() {
            break;
        }
    }

    // Closed before its media was compressed (e.g. Ctrl+C): the rest is not compressed
    if let Some((job_id, task)) = job {
        if !task.is_finished() {
            task.abort();
            log::info!("[{source}] Client disconnected, cancelling job {job_id}");
            drop_queue::cancel_cli_job(&app_handle, &job_id);
        }
    }
}

fn error_message(code: &str, message: &str) -> serde_json::Value {
    json!({ "type": "error", "code": code, "message": message })
}

/// Asks the window that keeps the watched folders to change them, & sends its answer or the reason
/// it could not (see `watch_folders_bridge`)
async fn send_watched_folders_command<S>(
    app_handle: &AppHandle,
    writer: &Writer<S>,
    command: WatchFolderCommand,
    source: &str,
    action: &str,
) -> Result<(), ()>
where
    S: AsyncWrite + Send + 'static,
{
    match crate::sys::watch_folders_bridge::forward(app_handle, command).await {
        Ok(result) if result["ok"].as_bool() == Some(true) => {
            let mut message = result;
            if let Some(object) = message.as_object_mut() {
                object.remove("ok");
                object.insert("type".to_string(), json!("watchedFolders"));
                #[cfg(target_os = "linux")]
                object.insert("activeFolderIds".into(), json!(crate::sys::watch_folders::active_folder_ids()));
            }
            log::info!("[{source}] Watched folders command {action} succeeded");
            send(writer, message).await
        }
        Ok(result) => {
            let code = result["code"].as_str().unwrap_or("invalidRequest");
            let text = result["message"]
                .as_str()
                .unwrap_or("CompressO could not change its watched folders.");
            log::warn!("[{source}] Watched folders command {action} failed: {code} {text}");
            send(writer, error_message(code, text)).await
        }
        Err(err) => {
            log::warn!("[{source}] Watched folders command {action} failed: {err}");
            send(writer, error_message("notReady", &err)).await
        }
    }
}

fn build_bridge_error(result: &serde_json::Value, fallback: &str) -> serde_json::Value {
    let code = result["code"].as_str().unwrap_or("invalidRequest");
    let text = result["message"].as_str().unwrap_or(fallback);
    let mut err = error_message(code, text);
    if let Some(errors) = result.get("errors").filter(|value| !value.is_null()) {
        err["errors"] = errors.clone();
    }
    if let Some(warnings) = result.get("warnings").filter(|value| !value.is_null()) {
        err["warnings"] = warnings.clone();
    }
    err
}

async fn send_presets_command<S>(
    app_handle: &AppHandle,
    writer: &Writer<S>,
    command: PresetCommand,
    source: &str,
    action: &str,
) -> Result<(), ()>
where
    S: AsyncWrite + Send + 'static,
{
    match crate::sys::presets_bridge::forward(app_handle, command).await {
        Ok(result) if result["ok"].as_bool() == Some(true) => {
            if let Some(folder) = result["preset"]["contract"]["output"]["folder"]
                .as_str()
                .filter(|folder| {
                    result["preset"]["contract"]["output"]["saveTo"].as_str() == Some("folder")
                        && !folder.is_empty()
                })
            {
                allow_output_folder(app_handle, folder);
            }
            let mut message = result;
            if let Some(object) = message.as_object_mut() {
                object.remove("ok");
                object.insert("type".to_string(), json!("presetResult"));
            }
            log::info!("[{source}] Preset command {action} succeeded");
            send(writer, message).await
        }
        Ok(result) => {
            let err = build_bridge_error(&result, "CompressO could not process the preset.");
            log::warn!("[{source}] Preset command {action} failed: {err}");
            send(writer, err).await
        }
        Err(err) => {
            log::warn!("[{source}] Preset command {action} failed: {err}");
            send(writer, error_message("notReady", &err)).await
        }
    }
}

/// Validates a one-shot contract through the frontend, checks any local asset paths, and scopes them
async fn prepare_one_shot_contract<S>(
    app_handle: &AppHandle,
    writer: &Writer<S>,
    expected_media_type: &str,
    slot: &mut Option<serde_json::Value>,
    has_cli_output_folder: bool,
    source: &str,
) -> Result<(), ()>
where
    S: AsyncWrite + Send + 'static,
{
    let Some(raw) = slot.take() else {
        return Ok(());
    };
    let result = match crate::sys::presets_bridge::forward(
        app_handle,
        PresetCommand::ValidateContract {
            contract: raw,
            mode: Some("oneShot".to_string()),
            require_name: Some(false),
        },
    )
    .await
    {
        Ok(result) => result,
        Err(err) => {
            log::warn!("[{source}] Could not validate {expected_media_type} contract: {err}");
            let _ = send(writer, error_message("notReady", &err)).await;
            return Err(());
        }
    };
    if result["ok"].as_bool() != Some(true) {
        let err = build_bridge_error(&result, "Invalid CompressO JSON contract.");
        log::warn!("[{source}] Rejected {expected_media_type} contract: {err}");
        let _ = send(writer, err).await;
        return Err(());
    }
    let normalized = result["contract"].clone();
    if normalized["mediaType"].as_str() != Some(expected_media_type) {
        let found = normalized["mediaType"].as_str().unwrap_or("unknown");
        log::warn!(
            "[{source}] Contract mediaType mismatch: expected {expected_media_type}, got {found}"
        );
        let _ = send(
            writer,
            error_message(
                "mediaTypeMismatch",
                &format!("Expected a {expected_media_type} contract, but got \"{found}\"."),
            ),
        )
        .await;
        return Err(());
    }

    // Verify and allow-list one-shot file paths (thumbnail, subtitles)
    let mut asset_paths: Vec<String> = Vec::new();
    if let Some(thumb) = normalized["settings"]["video"]["thumbnail"]
        .as_str()
        .filter(|path| !path.is_empty())
    {
        asset_paths.push(thumb.to_string());
    }
    if let Some(tracks) = normalized["settings"]["subtitles"]["tracks"].as_array() {
        for track in tracks {
            if let Some(path) = track["path"].as_str().filter(|path| !path.is_empty()) {
                asset_paths.push(path.to_string());
            }
        }
    }
    for path in &asset_paths {
        if !std::path::Path::new(path).is_file() {
            log::warn!("[{source}] Contract asset file not found: {path}");
            let _ = send(
                writer,
                error_message("missingInput", &format!("Contract file not found: {path}")),
            )
            .await;
            return Err(());
        }
        let _ = (app_handle, path);
    }

    if !has_cli_output_folder
        && normalized["output"]["saveTo"].as_str() == Some("folder")
    {
        if let Some(folder) = normalized["output"]["folder"].as_str() {
            if let Err(err) = std::fs::create_dir_all(folder) {
                let message = format!("Could not create the output folder {}: {}", folder, err);
                log::warn!("[{source}] {message}");
                let _ = send(writer, error_message("outputFolder", &message)).await;
                return Err(());
            }
            allow_output_folder(app_handle, folder);
        }
    }

    log::info!(
        "[{source}] Validated {expected_media_type} one-shot contract ({} asset paths)",
        asset_paths.len()
    );
    *slot = Some(normalized);
    Ok(())
}

fn hello_message(app_handle: &AppHandle) -> serde_json::Value {
    let tools = crate::core::tool_bundle::get_tool_status(app_handle.clone());
    let hello = json!({
        "type": "hello",
        "protocol": PROTOCOL_VERSION,
        "version": app_handle.package_info().version.to_string(),
        "settingsReady": crate::sys::cli_settings::get().is_some(),
        "tools": tools,
    });
    #[cfg(target_os = "linux")]
    let hello = {
        let mut response = hello;
        response["activeFolderIds"] = json!(crate::sys::watch_folders::active_folder_ids());
        response
    };
    hello
}

/// The media of the files & folders given to the command line
struct Expanded {
    files: Vec<(CollectedFile, &'static str)>,
    /// Files whose format is not supported (in the folders, or given directly)
    unsupported: Vec<String>,
    /// Paths that could not be read, with why
    unreadable: Vec<(String, String)>,
}

impl Expanded {
    fn to_message(&self) -> serde_json::Value {
        json!({
            "type": "files",
            "files": self.files.iter().map(|(file, media_type)| json!({
                "path": file.path,
                "relativeDir": file.relative_dir,
                "mediaType": media_type,
            })).collect::<Vec<_>>(),
            "unsupported": self.unsupported,
            "unreadable": self.unreadable.iter().map(|(path, error)| json!({
                "path": path,
                "error": error,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Folders are read like when they are dropped (see `collect_files`)
fn expand(app_handle: &AppHandle, inputs: &[String]) -> Expanded {
    let mut expanded = Expanded {
        files: Vec::new(),
        unsupported: Vec::new(),
        unreadable: Vec::new(),
    };
    for input in inputs {
        match crate::sys::fs_ops::allow_asset_scopes(app_handle, vec![input.clone()]) {
            Ok(files) => {
                for file in files {
                    match crate::sys::cli_settings::media_type(&file.path) {
                        Some(media_type) => expanded.files.push((file, media_type)),
                        None => expanded.unsupported.push(file.path),
                    }
                }
            }
            Err(err) => expanded.unreadable.push((input.clone(), err)),
        }
    }
    expanded
}

/// Adds the media to the queue & follows it, sending its progress & results. `None` when nothing is
/// compressed (an error was sent).
async fn start_job<S>(
    app_handle: &AppHandle,
    writer: &Writer<S>,
    inputs: &[String],
    mut options: CliJob,
    source: &'static str,
) -> Option<(String, tokio::task::JoinHandle<()>)>
where
    S: AsyncWrite + Send + 'static,
{
    if crate::sys::cli_settings::get().is_none() {
        let message = "The app is still starting. Try again in a moment.";
        log::warn!("[{source}] Compress rejected: {message}");
        let _ = send(writer, error_message("notReady", message)).await;
        return None;
    }
    if let Some(folder) = &options.output_folder {
        // Created if missing, & allowed for saving (see `move_file`)
        if let Err(err) = std::fs::create_dir_all(folder) {
            let message = format!("Could not create the output folder {}: {}", folder, err);
            log::warn!("[{source}] {message}");
            let _ = send(writer, error_message("outputFolder", &message)).await;
            return None;
        }
        allow_output_folder(app_handle, folder);
    }

    let has_cli_output_folder = options.output_folder.is_some();
    for (expected_type, slot) in [
        ("video", &mut options.contracts.video),
        ("image", &mut options.contracts.image),
        ("audio", &mut options.contracts.audio),
        ("document", &mut options.contracts.document),
    ] {
        if prepare_one_shot_contract(
            app_handle,
            writer,
            expected_type,
            slot,
            has_cli_output_folder,
            source,
        )
        .await
        .is_err()
        {
            return None;
        }
    }

    let mut expanded = expand(app_handle, inputs);
    if expanded.files.is_empty() {
        let message = "No supported media was found in the given files and folders.";
        log::warn!(
            "[{source}] No supported media found ({} unsupported, {} unreadable)",
            expanded.unsupported.len(),
            expanded.unreadable.len()
        );
        let mut message = error_message("noMedia", message);
        message["files"] = expanded.to_message();
        let _ = send(writer, message).await;
        return None;
    }

    if let Some(contract) = options.contracts.document.as_ref() {
        let settings = &contract["settings"];
        let edits = &settings["modify"];
        let only_documents = expanded.files.iter().all(|(_, kind)| *kind == "document")
            && expanded.unsupported.is_empty() && expanded.unreadable.is_empty();
        let merge = settings["merge"] == true;
        let single = edits["pages"].is_array() || edits["rotate"].is_object();
        let invalid = if merge && (!only_documents || expanded.files.len() < 2) {
            Some("Merging requires at least two readable documents.")
        } else if single && (!only_documents || expanded.files.len() != 1) {
            Some("Page selection and rotation require one document.")
        } else if (merge || edits["split"] == true)
            && expanded.files.iter().any(|(file, kind)| {
                let requested = options.convert_to_extension.as_deref()
                    .or_else(|| settings["format"].as_str()).unwrap_or("-");
                let ext = std::path::Path::new(&file.path).extension()
                    .and_then(|s| s.to_str()).unwrap_or_default();
                *kind == "document" && crate::core::document::document_output_extension(ext, requested) != "pdf"
            })
        {
            Some("Splitting and merging require PDF output.")
        } else {
            None
        };
        if let Some(reason) = invalid {
            let _ = send(writer, error_message("invalidDocuments", reason)).await;
            return None;
        }
        if merge {
            // One queue item owns the combined output, cancellation and save operation.
            options.merge_inputs = expanded.files.iter().map(|(file, _)| file.path.clone()).collect();
            options.replace_original_files = Some(false);
            expanded.files.truncate(1);
        }
    }
    let job_id = nanoid::nanoid!();
    options.job_id = job_id.clone();
    let cpu_threads_override = options.cpu_threads;
    let hw_accel_override = options.use_hardware_acceleration;
    // Listening before the media is added, so no change is missed
    let receiver = drop_queue::subscribe();
    let media_types: HashMap<String, &'static str> = expanded
        .files
        .iter()
        .map(|(file, media_type)| (file.path.clone(), *media_type))
        .collect();
    let files = expanded
        .files
        .iter()
        .map(|(file, _)| file.clone())
        .collect();
    let items = drop_queue::add_files_to_queue(app_handle, files, None, Some(options));
    log::info!(
        "[{source}] Compressing {} media (job {}, cpuThreads={:?}, hwAccel={:?})",
        items.len(),
        job_id,
        cpu_threads_override,
        hw_accel_override
    );

    let accepted = json!({
        "type": "accepted",
        "jobId": job_id,
        "files": items.iter().map(|item| json!({
            "id": item.id,
            "path": item.path,
            "relativeDir": item.relative_dir,
            "mediaType": media_types.get(&item.path).copied().unwrap_or("video"),
        })).collect::<Vec<_>>(),
        "unsupported": expanded.unsupported,
        "unreadable": expanded.unreadable.iter().map(|(path, error)| json!({
            "path": path,
            "error": error,
        })).collect::<Vec<_>>(),
    });
    if send(writer, accepted).await.is_err() {
        drop_queue::cancel_cli_job(app_handle, &job_id);
        return None;
    }

    let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
    // On the app's runtime (Tauri's is the same, see `main`), which this runs on
    let task = tokio::spawn(follow_job(
        app_handle.clone(),
        writer.clone(),
        job_id.clone(),
        source,
        ids,
        receiver,
    ));
    Some((job_id, task))
}

/// Lets the app save to a folder chosen on the command line
fn allow_output_folder(_app_handle: &AppHandle, _folder: &str) {
    // Native GPUI writes directly without WebView fs_scope.
}

/// Sends the progress & the result of each media of a job, then `done`
async fn follow_job<S>(
    app_handle: AppHandle,
    writer: Writer<S>,
    job_id: String,
    source: &'static str,
    ids: Vec<String>,
    mut receiver: tokio::sync::broadcast::Receiver<Vec<DropQueueItem>>,
) where
    S: AsyncWrite + Send + 'static,
{
    let mut progress: HashMap<String, i64> = HashMap::new();
    let mut finished: HashSet<String> = HashSet::new();
    let mut done_count = 0usize;
    let mut failed_count = 0usize;
    let mut cancelled_count = 0usize;
    let mut is_paused = false;
    // The queue as it is now, then each change
    let mut items = Some(drop_queue::get_drop_queue(app_handle.clone()));
    'updates: loop {
        let queue = match items.take() {
            Some(queue) => queue,
            None => match receiver.recv().await {
                Ok(queue) => queue,
                // Too many changes at once: the queue as it is now
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    drop_queue::get_drop_queue(app_handle.clone())
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
        };

        let paused = drop_queue::is_drop_queue_paused();
        if paused != is_paused {
            is_paused = paused;
            if send(&writer, json!({ "type": "paused", "paused": paused }))
                .await
                .is_err()
            {
                break 'updates;
            }
        }

        for id in &ids {
            if finished.contains(id) {
                continue;
            }
            let message = match queue.iter().find(|item| &item.id == id) {
                // Removed from the queue by the user before it was compressed
                None => {
                    finished.insert(id.clone());
                    cancelled_count += 1;
                    json!({ "type": "file", "item": { "id": id, "status": "cancelled" } })
                }
                Some(item) => match item.status {
                    DropQueueItemStatus::Waiting => continue,
                    DropQueueItemStatus::Compressing => {
                        let percent = item.progress.floor() as i64;
                        if progress.insert(id.clone(), percent) == Some(percent) {
                            continue;
                        }
                        json!({ "type": "progress", "id": id, "progress": percent })
                    }
                    DropQueueItemStatus::Done => {
                        finished.insert(id.clone());
                        done_count += 1;
                        json!({ "type": "file", "item": item })
                    }
                    DropQueueItemStatus::Failed => {
                        finished.insert(id.clone());
                        failed_count += 1;
                        json!({ "type": "file", "item": item })
                    }
                    DropQueueItemStatus::Cancelled => {
                        finished.insert(id.clone());
                        cancelled_count += 1;
                        json!({ "type": "file", "item": item })
                    }
                },
            };
            if send(&writer, message).await.is_err() {
                break 'updates;
            }
        }

        if finished.len() == ids.len() {
            log::info!(
                "[{source}] Completed job {job_id}: {done_count} done, {failed_count} failed, {cancelled_count} cancelled"
            );
            let _ = send(&writer, json!({ "type": "done" })).await;
            return;
        }
    }

    // A failed write can end this task before the reader sees EOF. The reader
    // skips finished tasks, so cancel any unfinished items here as well.
    drop_queue::cancel_cli_job(&app_handle, &job_id);
}

/// Quits an app started by the command line once nothing is left for it to do: no command line
/// connected, nothing compressing or waiting, & no window opened by the user
pub fn schedule_quit_check(app_handle: &AppHandle, delay: std::time::Duration) {
    if !IS_LAUNCHED_FOR_CLI.load(Ordering::SeqCst) {
        return;
    }
    let app_handle = app_handle.clone();
    crate::core::host::spawn(async move {
        // Another command may connect right after (e.g. in a script)
        tokio::time::sleep(delay).await;
        if should_quit(&app_handle) {
            log::info!("[cli] The command line is done, quitting the app it started");
            crate::sys::history::flush_blocking(&app_handle);
            crate::sys::logging::finish_crash_reporting();
            std::process::exit(0);
        }
    });
}

fn should_quit(app_handle: &AppHandle) -> bool {
    // Opening the main window calls keep_app_open and clears the CLI launch flag.
    IS_LAUNCHED_FOR_CLI.load(Ordering::SeqCst)
        && CONNECTIONS.load(Ordering::SeqCst) == 0
        && !drop_queue::is_queue_active(app_handle)
        && !crate::core::compression_status::is_compressing(app_handle)
        && !crate::core::session::is_session_compressing()
}

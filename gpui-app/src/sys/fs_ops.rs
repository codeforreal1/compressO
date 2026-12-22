//! High-level file save, replace-original (trash), and clipboard helpers.
//!
//! Ported from `src-tauri/src/tauri_commands/fs.rs` (Tauri-free).

use std::path::{Path, PathBuf};

use crate::core::host::AppHandle;
use crate::sys::fs;

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MoveFileResult {
    pub path: String,
    pub replaced_original: bool,
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardFile {
    pub path: String,
    pub file_name: Option<String>,
}

/// Cross-platform native file/folder picker with extension filtering:
/// - **macOS**: uses `NSOpenPanel` (`file_picker.swift`), which supports
///   extension filtering AND selecting files + folders together.
/// - **Windows / Linux**: uses `rfd::AsyncFileDialog` (same native dialog
///   backend Tauri uses), giving native extension filtering for file picks
///   and dedicated folder picking when `directories && !files`.
pub fn open_filtered_paths(
    prompt: &str,
    files: bool,
    directories: bool,
    multiple: bool,
    extensions: &[&str],
) -> tokio::sync::oneshot::Receiver<Option<Vec<PathBuf>>> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::bridge::open_filtered_file_panel(
            prompt,
            files,
            directories,
            multiple,
            extensions,
        )
    }

    #[cfg(not(target_os = "macos"))]
    {
        let title = prompt.to_string();
        let exts: Vec<String> = extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let (tx, rx) = tokio::sync::oneshot::channel();
        crate::core::host::spawn(async move {
            let mut dialog = rfd::AsyncFileDialog::new().set_title(&title);
            if files && !exts.is_empty() {
                let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
                dialog = dialog.add_filter("Supported files", &ext_refs);
            }
            let picked: Option<Vec<PathBuf>> = if directories && !files {
                if multiple {
                    dialog
                        .pick_folders()
                        .await
                        .map(|list| list.into_iter().map(|h| h.path().to_path_buf()).collect())
                } else {
                    dialog
                        .pick_folder()
                        .await
                        .map(|h| vec![h.path().to_path_buf()])
                }
            } else if multiple {
                dialog
                    .pick_files()
                    .await
                    .map(|list| list.into_iter().map(|h| h.path().to_path_buf()).collect())
            } else {
                dialog
                    .pick_file()
                    .await
                    .map(|h| vec![h.path().to_path_buf()])
            };
            let _ = tx.send(picked);
        });
        rx
    }
}

/// First unused path for `path`, numbering it (`name (1)`) if it already exists.
pub async fn get_available_path(path: &str, is_dir: bool) -> Result<String, String> {
    Ok(fs::get_available_path(&PathBuf::from(path), is_dir)
        .to_string_lossy()
        .to_string())
}

/// Moves a cached output file to its destination, optionally trashing the original file
/// when "Replace original files" is enabled. Never overwrites silently.
pub async fn move_file(
    app_handle: AppHandle,
    from: &str,
    to: &str,
    replace_original: Option<String>,
) -> Result<MoveFileResult, String> {
    let requested = PathBuf::from(to);
    if let Some(original) = replace_original {
        let original_path = Path::new(&original);
        if should_replace_original(&requested, original_path).await {
            match replace_file(from, &requested, original_path).await {
                Ok(outcome) => {
                    return Ok(MoveFileResult {
                        path: remember_saved_file(&app_handle, &outcome.path),
                        replaced_original: outcome.replaced_original,
                    })
                }
                Err(err) => log::error!(
                    "[save] Could not move the output beside {}: {}",
                    requested.display(),
                    err
                ),
            }
        }
    }

    let to = fs::get_available_path(&requested, false);
    let parent = to.parent().map(|p| p.to_path_buf()).unwrap_or_default();

    let parent_exists = tokio::fs::metadata(&parent)
        .await
        .map(|metadata| metadata.is_dir())
        .unwrap_or(false);
    if !parent_exists {
        if let Err(err) = tokio::fs::create_dir_all(&parent).await {
            log::error!("[save] Could not create {}: {}", parent.display(), err);
            return Err(err.to_string());
        }
    }

    if let Err(err) = move_into(from, &to).await {
        log::error!(
            "[save] Could not save {} to {}: {}",
            from,
            to.display(),
            err
        );
        return Err(err.to_string());
    }
    Ok(MoveFileResult {
        path: remember_saved_file(&app_handle, &to),
        replaced_original: false,
    })
}

async fn move_into(from: &str, to: &Path) -> std::io::Result<()> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    let parent = to.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let temp_path = parent.join(format!(
        ".{}.part",
        to.file_name().unwrap_or_default().to_string_lossy()
    ));
    let copy_result = async {
        tokio::fs::copy(from, &temp_path).await?;
        tokio::fs::rename(&temp_path, to).await
    }
    .await;
    if let Err(err) = copy_result {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(err);
    }
    let _ = fs::delete_file(from).await;
    Ok(())
}

async fn should_replace_original(requested: &Path, original: &Path) -> bool {
    let original_exists = tokio::fs::metadata(original)
        .await
        .map(|metadata| metadata.is_file())
        .unwrap_or(false);
    if !original_exists {
        return false;
    }

    let (Some(req_stem), Some(orig_stem)) = (requested.file_stem(), original.file_stem()) else {
        return false;
    };
    let same_stem = if cfg!(target_os = "linux") {
        req_stem == orig_stem
    } else {
        req_stem.to_string_lossy().to_lowercase() == orig_stem.to_string_lossy().to_lowercase()
    };
    if !same_stem {
        return false;
    }

    fn parent_or_dot(path: &Path) -> Option<&Path> {
        path.parent()
            .map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p })
    }
    let (Some(req_parent), Some(orig_parent)) =
        (parent_or_dot(requested), parent_or_dot(original))
    else {
        return false;
    };
    match (
        tokio::fs::canonicalize(req_parent).await,
        tokio::fs::canonicalize(orig_parent).await,
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

struct ReplaceOutcome {
    path: PathBuf,
    replaced_original: bool,
}

async fn replace_file(
    from: &str,
    requested: &Path,
    original: &Path,
) -> Result<ReplaceOutcome, String> {
    let parent = requested.parent().ok_or("No parent folder")?;
    let staged = fs::get_available_path(
        &parent.join(format!(
            ".{}.compresso",
            requested.file_name().unwrap_or_default().to_string_lossy()
        )),
        false,
    );
    move_into(from, &staged).await.map_err(|e| e.to_string())?;

    let original_owned = original.to_path_buf();
    let replaced_original = match crate::core::host::spawn_blocking(move || move_to_trash(&original_owned))
        .await
        .map_err(|e| e.to_string())
        .and_then(|res| res)
    {
        Ok(()) => true,
        Err(err) => {
            log::error!(
                "[save] Could not move {} to the Trash: {}",
                original.display(),
                err
            );
            false
        }
    };
    let destination = fs::get_available_path(requested, false);
    match tokio::fs::rename(&staged, &destination).await {
        Ok(()) => Ok(ReplaceOutcome {
            path: destination,
            replaced_original,
        }),
        Err(err) => {
            log::error!(
                "[save] Could not rename {} to {}: {}",
                staged.display(),
                destination.display(),
                err
            );
            Ok(ReplaceOutcome {
                path: staged,
                replaced_original,
            })
        }
    }
}

fn move_to_trash(path: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(|e| e.to_string())
}

fn remember_saved_file(app_handle: &AppHandle, path: &PathBuf) -> String {
    crate::sys::output_registry::remember(app_handle, path);
    path.to_string_lossy().to_string()
}

/// Copies files to the OS clipboard using `clipboard-rs` and marks the pasteboard change
/// so `clipboard_watch` does not re-ingest CompressO's own outputs.
pub async fn copy_files_to_clipboard(
    app: AppHandle,
    files: Vec<ClipboardFile>,
) -> Result<(), String> {
    let clipboard_dir = fs::reset_clipboard_dir(&app)?;
    let mut file_paths = Vec::with_capacity(files.len());
    for file in files {
        match file.file_name {
            Some(file_name) => {
                let named_path = fs::link_file_with_name(&clipboard_dir, &file.path, &file_name)?;
                file_paths.push(named_path.to_string_lossy().to_string());
            }
            None => file_paths.push(file.path),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        use clipboard_rs::{Clipboard, ClipboardContext};
        let ctx = ClipboardContext::new().map_err(|err| err.to_string())?;
        ctx.set_files(file_paths).map_err(|err| err.to_string())?;
        crate::sys::clipboard_watch::ignore_current_change();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = file_paths;
    }
    Ok(())
}

/// Converts a clipboard entry (raw path or `file://` URL) to a filesystem path.
pub fn clipboard_entry_to_path(entry: &str) -> Option<String> {
    let entry = entry.trim();
    if entry.is_empty() {
        return None;
    }
    if let Some(rest) = entry.strip_prefix("file://") {
        let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
        let mut out = Vec::with_capacity(path_part.len());
        let bytes = path_part.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        if let Ok(decoded) = String::from_utf8(out) {
            return Some(decoded);
        }
    }
    Some(entry.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn clipboard_file_paths(ctx: &clipboard_rs::ClipboardContext) -> Vec<String> {
    use clipboard_rs::Clipboard;
    ctx.get_files()
        .unwrap_or_default()
        .iter()
        .filter_map(|file| clipboard_entry_to_path(file))
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn save_clipboard_image(
    app_handle: &AppHandle,
    ctx: &clipboard_rs::ClipboardContext,
) -> Result<Option<String>, String> {
    use clipboard_rs::common::RustImage;
    use clipboard_rs::Clipboard;
    let Ok(img) = ctx.get_image() else {
        return Ok(None);
    };
    let assets_dir = fs::ensure_assets_dir(app_handle)?;
    let filename = format!("{}.png", nanoid::nanoid!());
    let image_path = assets_dir.join(&filename);
    let image_path = image_path.to_str().ok_or("Invalid image path")?.to_string();
    img.save_to_path(&image_path)
        .map_err(|err| err.to_string())?;
    Ok(Some(image_path))
}

/// Returns why cache clearing must wait right now, or `None` when safe to delete cached files.
pub fn cache_clear_block_reason(app: &AppHandle) -> Option<&'static str> {
    let status = crate::core::compression_status::get_compression_status(app.clone());
    cache_block_reason(
        &status,
        crate::core::drop_queue::is_queue_active(app)
            || crate::core::drop_queue::has_pending_page_saves(),
    )
}

fn cache_block_reason(
    status: &crate::core::compression_status::CompressionStatus,
    queue_active: bool,
) -> Option<&'static str> {
    if status.state == crate::core::compression_status::CompressionState::Compressing {
        return Some("Compression is currently in progress.");
    }
    if queue_active {
        return Some("Queue compression is currently active.");
    }
    if status.has_unsaved_output {
        return Some("Unsaved compressed outputs exist in the main window.");
    }
    if status.importing || status.media_count > 0 {
        return Some("Media is currently open in the main window.");
    }
    None
}

/// Clears cached files only when no compression, active queue item, or open/unsaved media uses them.
pub async fn clear_cache_if_idle(app: &AppHandle) -> Result<(), String> {
    if let Some(reason) = cache_clear_block_reason(app) {
        log::warn!("[fs] Refused cache clear: {}", reason);
        return Err(reason.to_string());
    }
    let ffmpeg = crate::core::ffmpeg::FFMPEG::new(app)?;
    if let Err(err) = fs::delete_stale_files(&ffmpeg.get_asset_dir(), 0).await {
        return Err(err.to_string());
    }
    fs::reset_clipboard_dir(app)?;
    log::info!("[fs] Cleared cache directory");
    Ok(())
}

/// Expands files and folders into `CollectedFile` entries (native GPUI needs no WebView scope).
pub fn allow_asset_scopes(
    _app_handle: &AppHandle,
    paths: Vec<String>,
) -> Result<Vec<crate::core::domain::CollectedFile>, String> {
    let mut all_files = Vec::new();
    for path in &paths {
        let resolved = clipboard_entry_to_path(path).unwrap_or_else(|| path.clone());
        let files = fs::collect_files(&resolved).map_err(|err| fs::file_error(&err))?;
        all_files.extend(files);
    }
    Ok(all_files)
}

#[test]
fn cache_requires_an_empty_main_session_and_idle_queue() {
    use crate::core::compression_status::{CompressionState, CompressionStatus};
    let mut status = CompressionStatus::default();
    assert_eq!(cache_block_reason(&status, false), None);
    assert!(cache_block_reason(&status, true).is_some());
    status.importing = true;
    assert!(cache_block_reason(&status, false).is_some());
    status.importing = false;
    status.media_count = 1;
    assert!(cache_block_reason(&status, false).is_some());
    status.media_count = 0;
    status.state = CompressionState::Compressing;
    for paused in [false, true] {
        status.is_paused = paused;
        assert!(cache_block_reason(&status, false).is_some());
    }
    status.state = CompressionState::Completed;
    status.is_paused = false;
    status.has_unsaved_output = true;
    assert!(cache_block_reason(&status, false).is_some());
    status.has_unsaved_output = false;
    status.media_count = 1;
    assert!(cache_block_reason(&status, false).is_some());
}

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

/// Copies files to the OS clipboard (full `clipboard-rs` integration wired in Stage B5).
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
    log::debug!(
        "[fs_ops] Staged {} file(s) for clipboard copy (OS clipboard wired in Stage B5)",
        file_paths.len()
    );
    Ok(())
}

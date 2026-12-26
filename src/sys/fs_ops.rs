//! High-level file save, replace-original (trash), and clipboard helpers.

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
                dialog = dialog.add_filter(crate::i18n::t("nativeUi.supportedFiles"), &ext_refs);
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

/// Save single outputs through the same policy as the interactive preview.
pub async fn move_file(
    app_handle: AppHandle,
    from: &str,
    to: &str,
    replace_original: Option<String>,
    dates: Option<SourceStamp>,
) -> Result<MoveFileResult, String> {
    let from = PathBuf::from(from);
    let requested = PathBuf::from(to);
    crate::core::host::spawn_blocking(move || {
        let original = replace_original.as_deref().map(Path::new);
        let dest = if original == Some(requested.as_path()) {
            requested
        } else {
            fs::get_available_path(&requested, false)
        };
        let replaced_original = save_output(&from, &dest, original, dates)?;
        Ok(MoveFileResult {
            path: remember_saved_file(&app_handle, &dest),
            replaced_original,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

static TRASH_WARNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_trash_warning() -> bool {
    TRASH_WARNING.swap(false, std::sync::atomic::Ordering::Relaxed)
}

fn warn_trash(path: &Path, err: &str) {
    log::warn!("[save] Could not trash {}: {err}", path.display());
    TRASH_WARNING.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn regular_file(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Retain the identity seen at import, including across delayed saves and page retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    inode: (u64, u64),
    #[cfg(any(target_os = "macos", windows))]
    created: Option<std::time::SystemTime>,
}

impl SourceStamp {
    pub fn read(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let m = path.symlink_metadata().ok()?;
        if !m.is_file() || m.len() == 0 {
            return None;
        }
        Some(Self {
            len: m.len(),
            modified: m.modified().ok()?,
            #[cfg(unix)]
            inode: (m.dev(), m.ino()),
            #[cfg(any(target_os = "macos", windows))]
            created: m.created().ok(),
        })
    }

    // Apply only to the published output. Backdating cached files would make
    // them eligible for stale-file cleanup before the user saves them.
    pub(crate) fn apply_dates(self, path: &Path) {
        let result = (|| -> std::io::Result<()> {
            let file = std::fs::OpenOptions::new().write(true).open(path)?;
            let times = std::fs::FileTimes::new().set_modified(self.modified);
            #[cfg(any(target_os = "macos", windows))]
            if let Some(created) = self.created {
                #[cfg(target_os = "macos")]
                use std::os::darwin::fs::FileTimesExt;
                #[cfg(windows)]
                use std::os::windows::fs::FileTimesExt;
                if file.set_times(times.set_created(created)).is_ok() {
                    return Ok(());
                }
                log::warn!("[save] Could not preserve creation date on {}", path.display());
            }
            file.set_times(times)
        })();
        if let Err(err) = result {
            log::warn!("[save] Could not preserve file dates on {}: {err}", path.display());
        }
    }

    pub fn eligible(path: &Path, expected: Option<Self>) -> bool {
        if expected.is_some() && Self::read(path) == expected {
            return true;
        }
        warn_trash(path, "source changed or unavailable");
        false
    }
}

/// A missing, partial or cache-only output must never authorize source removal.
pub fn trash_after_save(original: &Path, saved: &[&Path]) -> bool {
    if saved.is_empty()
        || saved.iter().any(|p| {
            *p == original || !regular_file(p) || crate::core::video_compress::is_in_app_data_dir(p)
        })
    {
        return false;
    }
    if !regular_file(original) {
        warn_trash(original, "not a regular file");
        return false;
    }
    match move_to_trash(original) {
        Ok(()) => true,
        Err(err) => {
            warn_trash(original, &err);
            false
        }
    }
}

// Publish without replacing a concurrent save. Hard links keep same-volume saves cheap.
// On other volumes, copy into a private file and flush it before publishing.
fn publish(from: &Path, dest: &Path) -> std::io::Result<()> {
    use std::fs::File;
    if std::fs::hard_link(from, dest).is_ok() {
        return Ok(());
    }
    let mut staged = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))?;
    let mut input = File::open(from)?;
    let expected = input.metadata()?.len();
    if std::io::copy(&mut input, staged.as_file_mut())? != expected {
        return Err(std::io::Error::other("Incomplete output copy"));
    }
    staged.as_file().sync_all()?;
    staged.persist_noclobber(dest).map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn save_output(
    from: &Path,
    dest: &Path,
    original: Option<&Path>,
    dates: Option<SourceStamp>,
) -> Result<bool, String> {
    save_with(from, dest, original, dates, move_to_trash)
}

fn save_with(
    from: &Path,
    dest: &Path,
    original: Option<&Path>,
    dates: Option<SourceStamp>,
    trash: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<bool, String> {
    if !regular_file(from) || original == Some(from) || from == dest {
        return Err("Invalid cached output".into());
    }
    let parent = dest.parent().ok_or("Missing destination folder")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let original = original.filter(|_| !crate::core::video_compress::is_in_app_data_dir(dest));
    let stamp = original.and_then(SourceStamp::read);
    let replaced = if original == Some(dest) {
        if !regular_file(dest) {
            return Err("Original file is unavailable".into());
        }
        // Never give a cleanup guard ownership of the original. A failed restore
        // must leave the recovery file intact, even on process termination.
        let dir = tempfile::Builder::new()
            .prefix(".compresso-")
            .tempdir_in(parent)
            .map_err(|e| e.to_string())?
            .keep();
        let backup = dir.join(dest.file_name().ok_or("Missing file name")?);
        // Keep the staging name independent of the source, including on case-insensitive volumes.
        let staging = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let staged = staging.path().join("output");
        let result = (|| -> Result<(), String> {
            publish(from, &staged).map_err(|e| e.to_string())?;
            if !SourceStamp::eligible(dest, stamp) {
                return Err("Original changed while saving".into());
            }
            std::fs::rename(dest, &backup).map_err(|e| e.to_string())?;
            let restore = || -> Result<(), String> {
                if dest.symlink_metadata().is_ok() {
                    return Err(format!("Recovery file at {}", backup.display()));
                }
                std::fs::rename(&backup, dest)
                    .map_err(|e| format!("Recovery file at {}: {e}", backup.display()))
            };
            if let Err(err) = publish(&staged, dest) {
                restore()?;
                return Err(err.to_string());
            }
            if !SourceStamp::eligible(&backup, stamp) || !regular_file(dest) {
                return Err(format!("Check recovery file at {}", backup.display()));
            }
            if let Some(stamp) = dates { stamp.apply_dates(dest); }
            let output_stamp = SourceStamp::read(dest);
            if let Err(err) = trash(&backup) {
                warn_trash(dest, &err);
                if !SourceStamp::eligible(dest, output_stamp)
                    || !SourceStamp::eligible(&backup, stamp)
                {
                    return Err(format!("Check recovery file at {}", backup.display()));
                }
                std::fs::remove_file(dest)
                    .map_err(|e| format!("Recovery file at {}: {e}", backup.display()))?;
                restore()?;
                return Err(err);
            }
            Ok(())
        })();
        drop(staging);
        let _ = std::fs::remove_dir(dir);
        result?;
        true
    } else {
        publish(from, dest).map_err(|e| e.to_string())?;
        if let Some(stamp) = dates { stamp.apply_dates(dest); }
        original.is_some_and(|path| {
            if !SourceStamp::eligible(path, stamp) {
                return false;
            }
            if !regular_file(dest) {
                warn_trash(path, "output disappeared");
                return false;
            }
            let res = trash(path);
            if let Err(err) = res {
                warn_trash(path, &err);
                false
            } else {
                true
            }
        })
    };
    if let Err(err) = std::fs::remove_file(from) {
        log::warn!("[save] Cache cleanup failed: {err}");
    }
    Ok(replaced)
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

/// GPUI accepts ExternalPaths for reading, but its macOS and Windows
/// pasteboards ignore them on write. Publish real file references instead.
pub fn write_clipboard_files(paths: &[PathBuf]) -> Result<(), String> {
    use clipboard_rs::{Clipboard, ClipboardContext};
    if paths.is_empty() || paths.iter().any(|path| !path.is_file()) {
        return Err("Missing clipboard output".into());
    }
    let files = paths.iter()
        .map(|p| p.to_str().map(str::to_owned).ok_or("Invalid clipboard path"))
        .collect::<Result<Vec<_>, _>>()?;
    #[cfg(not(target_os = "linux"))]
    {
        let ctx = ClipboardContext::new().map_err(|err| err.to_string())?;
        crate::sys::clipboard_watch::write_own_media(|| ctx.set_files(files))
            .map_err(|err| err.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        use clipboard_rs::ClipboardContent;
        // X11 needs a live selection owner. Reuse it across successive copies.
        static OWNER: std::sync::Mutex<Option<ClipboardContext>> = std::sync::Mutex::new(None);
        let mut owner = OWNER.lock().unwrap_or_else(|e| e.into_inner());
        if owner.is_none() {
            *owner = Some(ClipboardContext::new().map_err(|err| err.to_string())?);
        }
        owner.as_ref().unwrap().set(vec![
            ClipboardContent::Files(files),
            ClipboardContent::Other(crate::sys::clipboard_watch::linux::OWN_COPY.into(), vec![1]),
        ]).map_err(|err| err.to_string())
    }
}

pub async fn copy_files_to_clipboard(
    app: AppHandle,
    files: Vec<ClipboardFile>,
) -> Result<(), String> {
    let mut clipboard_dir = None;
    let mut paths = Vec::with_capacity(files.len());
    for file in files {
        paths.push(match file.file_name {
            Some(name) => {
                if clipboard_dir.is_none() {
                    clipboard_dir = Some(fs::reset_clipboard_dir(&app)?);
                }
                fs::link_file_with_name(clipboard_dir.as_ref().unwrap(), &file.path, &name)?
            }
            None => PathBuf::from(file.path),
        });
    }
    write_clipboard_files(&paths)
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

#[cfg(test)]
mod save_tests {
    use super::*;
    use std::fs::{read, write};

    #[test]
    fn file_dates_are_applied_before_trash_and_optional_for_new_outputs() {
        use std::time::{Duration, UNIX_EPOCH};
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source");
        let original_date = UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        let file = std::fs::File::create(&src).unwrap();
        file.set_len(12).unwrap();
        file.set_modified(original_date).unwrap();
        drop(file);
        let dates = SourceStamp::read(&src).unwrap();
        let cache = dir.path().join("cache");
        let dest = dir.path().join("stripped");
        write(&cache, b"output").unwrap();
        save_output(&cache, &dest, None, None).unwrap();
        assert_ne!(dest.metadata().unwrap().modified().unwrap(), original_date);

        for dest in [dir.path().join("different"), src.clone()] {
            write(&cache, b"output").unwrap();
            save_with(&cache, &dest, Some(&src), Some(dates), |_| {
                let saved = SourceStamp::read(&dest).unwrap();
                assert_eq!(saved.modified, dates.modified);
                #[cfg(any(target_os = "macos", windows))]
                assert_eq!(saved.created, dates.created);
                Ok(())
            }).unwrap();
        }
    }

    #[test]
    fn save_then_trash_across_names_formats_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original.png");
        let cache = dir.path().join("cache");
        let dest = dir.path().join("Documents/converted.jpg");
        write(&src, b"source").unwrap();
        write(&cache, b"output").unwrap();
        let moved = save_with(&cache, &dest, Some(&src), None, |p| {
            assert_eq!(p, src);
            assert_eq!(read(&dest).unwrap(), b"output");
            std::fs::rename(p, dir.path().join("trash")).map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(moved && !src.exists() && !cache.exists());
        assert_eq!(read(dir.path().join("trash")).unwrap(), b"source");
    }

    #[test]
    fn failure_or_collision_keeps_source_and_cache() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original");
        let cache = dir.path().join("cache");
        let dest = dir.path().join("other");
        write(&src, b"source").unwrap();
        write(&cache, b"output").unwrap();
        write(&dest, b"unrelated").unwrap();
        for target in [dest.clone(), dest.join("bad")] {
            assert!(
                save_with(&cache, &target, Some(&src), None, |_| panic!("unexpected Trash")).is_err()
            );
        }
        assert_eq!(read(&src).unwrap(), b"source");
        assert_eq!(read(&dest).unwrap(), b"unrelated");
        assert_eq!(read(&cache).unwrap(), b"output");
    }

    #[test]
    fn trash_failure_rolls_back_in_place_and_keeps_different_output() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original");
        let cache = dir.path().join("cache");
        let dest = dir.path().join("other");
        write(&src, b"source").unwrap();
        write(&cache, b"output").unwrap();
        assert!(save_with(&cache, &src, Some(&src), None, |p| {
            assert_eq!(read(p).unwrap(), b"source");
            assert_eq!(read(&src).unwrap(), b"output");
            Err("no trash".into())
        })
        .is_err());
        assert_eq!(read(&src).unwrap(), b"source");
        assert_eq!(read(&cache).unwrap(), b"output");
        assert!(!save_with(&cache, &dest, Some(&src), None, |_| Err("no trash".into())).unwrap());
        assert_eq!(read(&src).unwrap(), b"source");
        assert_eq!(read(&dest).unwrap(), b"output");
    }

    #[test]
    fn group_and_source_guards_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original");
        let saved = dir.path().join("one");
        let pending = dir.path().join("two");
        write(&src, b"source").unwrap();
        write(&saved, b"output").unwrap();
        let stamp = SourceStamp::read(&src);
        assert!(!trash_after_save(&src, &[&saved, &pending]));
        assert!(!trash_after_save(&src, &[]));
        assert!(SourceStamp::eligible(&src, stamp));
        write(&src, b"edited by user").unwrap();
        assert!(!SourceStamp::eligible(&src, stamp));
    }

    #[test]
    fn same_path_is_published_before_original_is_moved() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("original");
        let cache = dir.path().join("cache");
        write(&src, b"source").unwrap();
        write(&cache, b"output").unwrap();
        assert!(save_with(&cache, &src, Some(&src), None, |p| {
            assert_eq!(read(&src).unwrap(), b"output");
            std::fs::rename(p, dir.path().join("trash")).map_err(|e| e.to_string())
        })
        .unwrap());
        assert_eq!(read(dir.path().join("trash")).unwrap(), b"source");
        assert_eq!(read(&src).unwrap(), b"output");
    }
}

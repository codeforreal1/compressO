//! Bundled tool preparation & command builder (`tool_bundle::command` & `tool_bundle::command_plain`).
//!
//! Matches Tauri's verified offline tool-bundle flow:
//! - In a packaged `.app`, `Contents/Resources/tool-bundle/` holds the compressed
//!   `tools.tar.lrz` archive, `manifest.json`, and `bootstrap/lrzip`.
//! - On first run, `start_preparation()` verifies the archive SHA-256, extracts
//!   it with `lrzip` + `tar` into `app_data_dir()/tools/<target>/<sha256>/`,
//!   verifies every extracted binary's SHA-256, and writes `ready.json`.
//! - If already extracted (e.g. from an earlier Tauri or GPUI install), startup
//!   verifies the installation and marks ready immediately.
//! - In dev mode (`cargo run` without a packaged `tool-bundle`), falls back to
//!   repo sidecars in `src-tauri/bin/`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::host::AppHandle;
use super::paths::app_data_dir;
use super::tools::{resolve_tool, BundledTool};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub ready: bool,
    pub phase: String,
    pub message: String,
    pub progress: f64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolFile {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    target: String,
    archive: String,
    format: String,
    sha256: String,
    tar_size: u64,
    files: Vec<ToolFile>,
    bootstrap: Vec<ToolFile>,
}

struct ToolBundleInner {
    status: ToolStatus,
    running: bool,
    directory: Option<PathBuf>,
}

static TOOL_STATE: OnceLock<Mutex<ToolBundleInner>> = OnceLock::new();

fn state_lock() -> &'static Mutex<ToolBundleInner> {
    TOOL_STATE.get_or_init(|| {
        Mutex::new(ToolBundleInner {
            status: ToolStatus {
                ready: false,
                phase: "checking".to_string(),
                message: "Checking compression tools…".to_string(),
                progress: 0.0,
            },
            running: false,
            directory: None,
        })
    })
}

fn update_status(phase: &str, message: &str) {
    if let Ok(mut inner) = state_lock().lock() {
        inner.status.phase = phase.to_string();
        inner.status.message = message.to_string();
    }
}

fn set_progress(fraction: f64) {
    if let Ok(mut inner) = state_lock().lock() {
        inner.status.progress = inner.status.progress.max(fraction.clamp(0.0, 1.0));
    }
}

fn packaged_bundle_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    for candidate in [
        exe_dir.join("../Resources/tool-bundle"),
        exe_dir.join("tool-bundle"),
    ] {
        if candidate.join("manifest.json").is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Start (or re-trigger) background tool verification & lrzip extraction.
/// Returns the immediate `ToolStatus` (already `ready: true` if tools are
/// installed or in dev mode).
pub fn start_preparation() -> ToolStatus {
    // Fast path: if no packaged tool-bundle exists (dev mode), check dev sidecars immediately.
    let Some(bundle_dir) = packaged_bundle_dir() else {
        let ready = resolve_tool(BundledTool::Ffmpeg).is_ok()
            && resolve_tool(BundledTool::Ffprobe).is_ok();
        let status = ToolStatus {
            ready,
            phase: if ready { "ready" } else { "error" }.to_string(),
            message: if ready {
                "Bundled tools ready".to_string()
            } else {
                "Bundled compression tools not found".to_string()
            },
            progress: if ready { 1.0 } else { 0.0 },
        };
        if let Ok(mut inner) = state_lock().lock() {
            inner.status = status.clone();
            inner.running = false;
        }
        return status;
    };

    // Fast path: check if already extracted & intact (exact marker, file sizes,
    // and executable bits) so warm launches never flash the preparation screen,
    // while any missing or corrupted file triggers full re-extraction + SHA-256 verify.
    if let Ok(manifest_text) = fs::read_to_string(bundle_dir.join("manifest.json")) {
        if let Ok(manifest) = serde_json::from_str::<Manifest>(&manifest_text) {
            if let Some(data_dir) = app_data_dir() {
                let target_dir = data_dir
                    .join("tools")
                    .join(&manifest.target)
                    .join(&manifest.sha256);
                let all_intact = target_dir.join("ready.json").is_file()
                    && fs::read_to_string(target_dir.join("ready.json"))
                        .is_ok_and(|v| v == manifest.sha256)
                    && manifest.files.iter().all(|f| {
                        let p = target_dir.join(&f.name);
                        match fs::symlink_metadata(&p) {
                            Ok(meta) if meta.file_type().is_file() && meta.len() == f.size => {
                                #[cfg(unix)]
                                {
                                    use std::os::unix::fs::PermissionsExt;
                                    meta.permissions().mode() & 0o111 != 0
                                }
                                #[cfg(not(unix))]
                                {
                                    true
                                }
                            }
                            _ => false,
                        }
                    });
                if all_intact {
                    let status = ToolStatus {
                        ready: true,
                        phase: "ready".to_string(),
                        message: "Bundled tools ready".to_string(),
                        progress: 1.0,
                    };
                    if let Ok(mut inner) = state_lock().lock() {
                        inner.status = status.clone();
                        inner.directory = Some(target_dir);
                        inner.running = false;
                    }
                    return status;
                }
            }
        }
    }

    // Needs extraction (first launch): spawn background worker if not already running.
    {
        let mut inner = state_lock().lock().unwrap();
        if inner.running {
            return inner.status.clone();
        }
        inner.running = true;
        inner.status = ToolStatus {
            ready: false,
            phase: "checking".to_string(),
            message: "Checking compression tools…".to_string(),
            progress: 0.0,
        };
    }

    std::thread::Builder::new()
        .name("compresso-tool-prep".to_string())
        .spawn(move || {
            let res = run_extraction(&bundle_dir);
            if let Ok(mut inner) = state_lock().lock() {
                inner.running = false;
                match res {
                    Ok(dir) => {
                        inner.directory = Some(dir);
                        inner.status = ToolStatus {
                            ready: true,
                            phase: "ready".to_string(),
                            message: "Bundled tools ready".to_string(),
                            progress: 1.0,
                        };
                    }
                    Err(err) => {
                        log::error!("[tools] Preparation failed: {err}");
                        inner.status = ToolStatus {
                            ready: false,
                            phase: "error".to_string(),
                            message: err,
                            progress: inner.status.progress,
                        };
                    }
                }
            }
        })
        .ok();

    get_tool_status(AppHandle::new())
}

fn run_extraction(resources: &Path) -> Result<PathBuf, String> {
    let data_dir =
        app_data_dir().ok_or_else(|| "Could not resolve application data directory".to_string())?;
    extract_into(resources, &data_dir)
}

fn extract_into(resources: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let manifest_text = fs::read_to_string(resources.join("manifest.json"))
        .map_err(|e| format!("Failed to read tool manifest: {e}"))?;
    let manifest: Manifest = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("Invalid tool manifest: {e}"))?;
    let root = data_dir.join("tools").join(&manifest.target);
    let directory = root.join(&manifest.sha256);

    if installed(&directory, &manifest) {
        log::info!("[tools] Verified installed tools for {}", manifest.target);
        return Ok(directory);
    }

    update_status("verifying", "Verifying bundled compression tools…");
    let archive = resources.join(&manifest.archive);
    let archive_size = regular_file(&archive)?.len();
    let tar_size = manifest.tar_size.max(1);
    let total = (archive_size + 3 * tar_size) as f64;
    let mut done: u64 = 0;
    let mut count = |bytes: u64| {
        done += bytes;
        set_progress(done as f64 / total);
    };

    if hash_file_with_progress(&archive, &mut count)? != manifest.sha256 {
        return Err(
            "The bundled tool archive is damaged. Reinstall CompressO to restore it.".into(),
        );
    }
    verify_files_with_progress(resources, &manifest.bootstrap, true, &mut |_| {})?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;

    let staging = root.join(format!("{}.extracting", manifest.sha256));
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(|e| e.to_string())?;
    }
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }

    let result = (|| {
        update_status(
            "extracting",
            "Extracting compression tools. This may take a moment…",
        );
        match manifest.format.as_str() {
            "lrz" => {
                let tar_path = staging.join("tools.tar");
                let log_path = staging.join("lrzip.log");
                let helper = if cfg!(windows) { "lrzip.exe" } else { "lrzip" };
                let mut cmd = Command::new(resources.join("bootstrap").join(helper));
                cmd.env("LRZIP", "NOCONFIG");
                #[cfg(windows)]
                {
                    // As in Tauri, give MinGW LRZIP only relative ASCII names,
                    // including when the Windows profile path contains Unicode.
                    use std::os::windows::process::CommandExt;
                    fs::copy(&archive, staging.join("tools.tar.lrz")).map_err(|e| e.to_string())?;
                    cmd.creation_flags(0x08000000) // CREATE_NO_WINDOW
                        .current_dir(&staging)
                        .env("TMPDIR", ".")
                        .env("TMP", ".")
                        .env("TEMP", ".")
                        .args(["-d", "-q", "-p", "1", "-o", "tools.tar", "tools.tar.lrz"]);
                }
                #[cfg(not(windows))]
                cmd.env("TMPDIR", &staging)
                    .env("TMP", &staging)
                    .env("TEMP", &staging)
                    .args(["-d", "-q", "-p", "1", "-o"])
                    .arg(&tar_path)
                    .arg(&archive);
                cmd.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(File::create(&log_path).map_err(|e| e.to_string())?);
                let child = Arc::new(
                    shared_child::SharedChild::spawn(&mut cmd)
                        .map_err(|e| format!("Could not start lrzip: {e}"))?,
                );
                let started = std::time::Instant::now();
                let status = loop {
                    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                        break status;
                    }
                    let fraction = 1.0 - (-started.elapsed().as_secs_f64() / 1.5).exp();
                    set_progress((archive_size as f64 + 0.95 * fraction * tar_size as f64) / total);
                    std::thread::sleep(std::time::Duration::from_millis(80));
                };
                if !status.success() {
                    return Err(format!(
                        "Tool extraction failed: {}",
                        fs::read_to_string(&log_path).unwrap_or_else(|_| status.to_string())
                    ));
                }
                #[cfg(windows)]
                let _ = fs::remove_file(staging.join("tools.tar.lrz"));
                let _ = fs::remove_file(log_path);
                if regular_file(&tar_path)?.len() != manifest.tar_size {
                    return Err("Unexpected decompressed archive size".into());
                }
                count(tar_size);
                extract_tar(
                    CountingReader::new(File::open(&tar_path).map_err(|e| e.to_string())?, &mut count),
                    &staging,
                    &manifest,
                )?;
                let _ = fs::remove_file(tar_path);
            }
            "xz" => {
                let file = File::open(&archive).map_err(|e| e.to_string())?;
                let tar_path = staging.join("tools.tar");
                let decoder = xz2::read::XzDecoder::new(file).take(manifest.tar_size + 1);
                let mut output = File::create(&tar_path).map_err(|e| e.to_string())?;
                let size = io::copy(&mut CountingReader::new(decoder, &mut count), &mut output)
                    .map_err(|e| e.to_string())?;
                if size != manifest.tar_size {
                    return Err("Unexpected decompressed archive size".into());
                }
                drop(output);
                extract_tar(
                    CountingReader::new(File::open(&tar_path).map_err(|e| e.to_string())?, &mut count),
                    &staging,
                    &manifest,
                )?;
                let _ = fs::remove_file(tar_path);
            }
            _ => return Err("Unsupported tool archive format".into()),
        }

        update_status("validating", "Checking extracted compression tools…");
        verify_files_with_progress(&staging, &manifest.files, true, &mut count)?;
        let mut marker = File::create(staging.join("ready.json")).map_err(|e| e.to_string())?;
        marker
            .write_all(manifest.sha256.as_bytes())
            .map_err(|e| e.to_string())?;
        marker.sync_all().map_err(|e| e.to_string())?;
        drop(marker);
        if directory.exists() {
            fs::remove_dir_all(&directory).map_err(|e| e.to_string())?;
        }
        fs::rename(&staging, &directory).map_err(|e| e.to_string())?;
        // Prune older extracted tool versions under `tools/<target>/` once the
        // new hash is committed so tool upgrades don't leave ~150 MB behind.
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p != directory {
                    let _ = if p.is_dir() {
                        fs::remove_dir_all(&p)
                    } else {
                        fs::remove_file(&p)
                    };
                }
            }
        }
        Ok(directory.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn regular_file(path: &Path) -> Result<fs::Metadata, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() {
        return Err(format!("Expected a regular file: {}", path.display()));
    }
    Ok(metadata)
}

fn hash_file_with_progress(path: &Path, read: &mut dyn FnMut(u64)) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        read(count as u64);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn verify_files_with_progress(
    directory: &Path,
    files: &[ToolFile],
    executable: bool,
    read: &mut dyn FnMut(u64),
) -> Result<(), String> {
    for file in files {
        let path = directory.join(&file.name);
        let metadata = regular_file(&path)?;
        if metadata.len() != file.size || hash_file_with_progress(&path, read)? != file.sha256 {
            return Err(format!("Checksum mismatch: {}", file.name));
        }
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(format!("Tool is not executable: {}", file.name));
            }
        }
        #[cfg(not(unix))]
        let _ = executable;
    }
    Ok(())
}

fn installed(directory: &Path, manifest: &Manifest) -> bool {
    fs::symlink_metadata(directory).is_ok_and(|meta| meta.file_type().is_dir())
        && fs::read_to_string(directory.join("ready.json"))
            .is_ok_and(|value| value == manifest.sha256)
        && verify_files_with_progress(directory, &manifest.files, true, &mut |_| {}).is_ok()
}

struct CountingReader<'a, R> {
    inner: R,
    read: &'a mut dyn FnMut(u64),
}

impl<'a, R> CountingReader<'a, R> {
    fn new(inner: R, read: &'a mut dyn FnMut(u64)) -> Self {
        Self { inner, read }
    }
}

impl<R: Read> Read for CountingReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        (self.read)(count as u64);
        Ok(count)
    }
}

fn extract_tar(reader: impl Read, directory: &Path, manifest: &Manifest) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader);
    let mut seen = HashSet::new();
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let name = entry.path().map_err(|e| e.to_string())?.into_owned();
        let expected = manifest
            .files
            .iter()
            .find(|file| name == Path::new(&file.name))
            .ok_or_else(|| format!("Unexpected archive entry: {}", name.display()))?;
        if !entry.header().entry_type().is_file()
            || !seen.insert(expected.name.clone())
            || entry.size() != expected.size
        {
            return Err(format!("Invalid archive entry: {}", name.display()));
        }
        let path = directory.join(&expected.name);
        let mut output = File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut output).map_err(|e| e.to_string())?;
        output.sync_all().map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    if seen.len() != manifest.files.len() {
        return Err("Tool archive is missing expected files".into());
    }
    Ok(())
}

pub fn is_ready(_app: &AppHandle) -> bool {
    if let Ok(inner) = state_lock().lock() {
        if inner.status.ready {
            return true;
        }
    }
    resolve_tool(BundledTool::Ffmpeg).is_ok() && resolve_tool(BundledTool::Ffprobe).is_ok()
}

pub fn get_tool_status(_app: AppHandle) -> ToolStatus {
    state_lock().lock().unwrap().status.clone()
}

fn map_tool(tool: &str) -> Result<BundledTool, String> {
    match tool {
        "ffmpeg" | "compresso_ffmpeg" => Ok(BundledTool::Ffmpeg),
        "ffprobe" | "compresso_ffprobe" => Ok(BundledTool::Ffprobe),
        "gifski" | "compresso_gifski" => Ok(BundledTool::Gifski),
        "pngquant" | "compresso_pngquant" => Ok(BundledTool::Pngquant),
        "jpegoptim" | "compresso_jpegoptim" => Ok(BundledTool::Jpegoptim),
        "cjxl" | "compresso_cjxl" => Ok(BundledTool::Cjxl),
        "djxl" | "compresso_djxl" => Ok(BundledTool::Djxl),
        "jxlinfo" | "compresso_jxlinfo" => Ok(BundledTool::Jxlinfo),
        "heif-enc" | "compresso_heif-enc" => Ok(BundledTool::HeifEnc),
        "heif-dec" | "compresso_heif-dec" => Ok(BundledTool::HeifDec),
        "vtracer" | "compresso_vtracer" => Ok(BundledTool::Vtracer),
        other => Err(format!("Unknown bundled tool: {other}")),
    }
}

pub fn resolve_tool_path(tool: &str) -> Result<PathBuf, String> {
    let mapped = map_tool(tool)?;
    if let Ok(inner) = state_lock().lock() {
        if let Some(ref dir) = inner.directory {
            let candidate = dir.join(format!("{}{}", mapped.bin_stem(), std::env::consts::EXE_SUFFIX));
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    resolve_tool(mapped)
}

/// Build a configured `std::process::Command` for a bundled tool (matching `tauri_plugin_shell` defaults).
pub fn command(_app: &AppHandle, tool: &str) -> Result<Command, String> {
    command_plain(tool)
}

/// Plain-host variant (identical to `command` in native GPUI).
pub fn command_plain(tool: &str) -> Result<Command, String> {
    let path = resolve_tool_path(tool)?;
    let mut cmd = super::tools::command_for_path(&path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

#[cfg(test)]
#[test]
#[ignore = "requires the release tool archive for this target"]
fn release_bundle_round_trip() {
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src-tauri/tool-bundle");
    let profile = tempfile::tempdir().unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(resources.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.target, env!("COMPRESSO_TARGET"));
    let directory = extract_into(&resources, profile.path()).unwrap();
    assert!(installed(&directory, &manifest));
    for tool in [BundledTool::Ffmpeg, BundledTool::Ffprobe] {
        let name = format!("{}{}", tool.bin_stem(), std::env::consts::EXE_SUFFIX);
        let output = super::tools::command_for_path(&directory.join(name))
            .arg("-version")
            .output()
            .unwrap();
        assert!(output.status.success(), "{tool:?} failed after extraction");
    }
    assert_eq!(extract_into(&resources, profile.path()).unwrap(), directory);
}

//! Native auto-updater (`sys::updater`) compatible with CompressO's Tauri `latest.json`
//! release manifest and minisign public key (`6CF23E01C75678F8`).
//!
//! Offline-by-default guarantee: this module is the ONLY network client in CompressO,
//! contacting `github.com/codeforreal1/compressO/releases/latest/download/latest.json`
//! and the release asset URL signed by the pinned minisign public key.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;

pub const UPDATER_ENDPOINT: &str =
    "https://github.com/codeforreal1/compressO/releases/latest/download/latest.json";

/// Pinned minisign public key matching `src-tauri/tauri.conf.json` (`6CF23E01C75678F8`).
pub const UPDATER_PUBKEY_B64: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZDRjIzRTAxQzc1Njc4RjgKUldUNGVGYkhBVDd5YkJNejh2aHlOeS9XekFOcUlxUXhIYlBLS1ZLdHJzVW4zRVE1QUhUUjZOd0QK";

pub const RELEASES_TAG_URL: &str = "https://github.com/codeforreal1/compressO/releases/tag";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Deserialize)]
pub struct PlatformAsset {
    pub signature: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LatestManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: HashMap<String, PlatformAsset>,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub url: String,
    pub signature: Option<String>,
    pub can_self_install: bool,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    UpToDate { current_version: String },
    Available(UpdateInfo),
}

#[derive(Debug, Clone)]
pub enum InstallOutcome {
    /// New version installed and detached relaunch spawned; caller should exit cleanly.
    Relaunched,
    /// Platform cannot self-replace (e.g. Linux `.deb`); open this release page URL.
    OpenReleasePage(String),
}

fn parse_semver(raw: &str) -> Result<Version, String> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    Version::parse(trimmed).map_err(|e| format!("Invalid version \"{raw}\": {e}"))
}

pub fn is_newer_version(current: &str, candidate: &str) -> Result<bool, String> {
    let cur = parse_semver(current)?;
    let next = parse_semver(candidate)?;
    Ok(next > cur)
}

// Package managers own system files. Only an AppImage can replace itself.
// Read a marker beside the real executable so derivatives and multiple
// installed package managers do not affect the selected artifact.
#[cfg(any(target_os = "linux", test))]
fn linux_platform_keys(appimage: bool, package: &str) -> (&'static [&'static str], bool) {
    match package.trim() {
        "rpm" => (&["linux-x86_64-rpm"], false),
        "arch" => (&["linux-x86_64-arch"], false),
        _ if appimage => (&["linux-x86_64-appimage", "linux-x86_64"], true),
        _ => (&["linux-x86_64-deb", "linux-x86_64"], false),
    }
}

fn current_platform_keys() -> (&'static [&'static str], bool) {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        (&["darwin-aarch64"], true)
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        (&["darwin-x86_64"], true)
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        (&["windows-x86_64"], true)
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        (&["windows-aarch64", "windows-x86_64"], true)
    }
    #[cfg(target_os = "linux")]
    {
        let package = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::read_to_string(exe.with_file_name("package-format")).ok())
            .unwrap_or_default();
        linux_platform_keys(std::env::var_os("APPIMAGE").is_some(), &package)
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        target_os = "linux"
    )))]
    {
        (&[], false)
    }
}

fn select_platform_asset(
    manifest: &LatestManifest,
    keys: &[&str],
    can_self_install: bool,
) -> Option<UpdateInfo> {
    for &key in keys {
        if let Some(asset) = manifest.platforms.get(key) {
            let sig = asset
                .signature
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            return Some(UpdateInfo {
                version: manifest.version.clone(),
                notes: manifest.notes.clone(),
                pub_date: manifest.pub_date.clone(),
                url: asset.url.clone(),
                signature: sig,
                can_self_install,
            });
        }
    }
    None
}

fn decode_pubkey() -> Result<PublicKey, String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(UPDATER_PUBKEY_B64.trim())
        .map_err(|e| format!("Invalid updater public key encoding: {e}"))?;
    let text = String::from_utf8(raw)
        .map_err(|e| format!("Invalid updater public key UTF-8: {e}"))?;
    PublicKey::decode(&text).map_err(|e| format!("Invalid updater public key: {e}"))
}

pub fn verify_minisign(data: &[u8], signature_str: &str) -> Result<(), String> {
    let pk = decode_pubkey()?;
    let trimmed = signature_str.trim();
    let decoded_text = match base64::engine::general_purpose::STANDARD.decode(trimmed) {
        Ok(bytes) => String::from_utf8(bytes)
            .map_err(|e| format!("Invalid updater signature UTF-8: {e}"))?,
        Err(_) => trimmed.to_string(),
    };
    let sig = Signature::decode(&decoded_text)
        .map_err(|e| format!("Invalid updater signature format: {e}"))?;
    pk.verify(data, &sig, false)
        .map_err(|e| format!("Update signature verification failed: {e}"))
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("CompressO/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("Could not initialize HTTP client: {e}"))
}

/// Checks `latest.json` on GitHub Releases for a newer version.
pub async fn check_for_updates() -> Result<UpdateCheckResult, String> {
    let client = build_http_client(15)?;
    let resp = client
        .get(UPDATER_ENDPOINT)
        .send()
        .await
        .map_err(|e| format!("Could not check for updates: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Update check failed with HTTP {}",
            resp.status().as_u16()
        ));
    }
    let manifest: LatestManifest = resp
        .json()
        .await
        .map_err(|e| format!("Could not parse update manifest: {e}"))?;

    if !is_newer_version(CURRENT_VERSION, &manifest.version)? {
        return Ok(UpdateCheckResult::UpToDate {
            current_version: CURRENT_VERSION.to_string(),
        });
    }

    let (keys, can_self_install) = current_platform_keys();
    if let Some(info) = select_platform_asset(&manifest, keys, can_self_install) {
        Ok(UpdateCheckResult::Available(info))
    } else {
        // Manifest has a newer release, but no platform-specific updater bundle:
        // still notify the user and open the release page on click.
        Ok(UpdateCheckResult::Available(UpdateInfo {
            version: manifest.version.clone(),
            notes: manifest.notes.clone(),
            pub_date: manifest.pub_date.clone(),
            url: format!("{RELEASES_TAG_URL}/{}", manifest.version),
            signature: None,
            can_self_install: false,
        }))
    }
}

/// Downloads the signed artifact, verifies its minisign signature, installs it
/// for the current platform, and triggers a clean relaunch.
pub async fn download_and_install<F>(
    info: UpdateInfo,
    on_progress: F,
) -> Result<InstallOutcome, String>
where
    F: Fn(u8) + Send + 'static,
{
    if !info.can_self_install {
        return Ok(InstallOutcome::OpenReleasePage(format!(
            "{RELEASES_TAG_URL}/{}",
            info.version
        )));
    }

    let signature = info
        .signature
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Update manifest is missing a cryptographic signature.".to_string())?;

    // Guard dev builds on macOS before spending bandwidth downloading.
    #[cfg(target_os = "macos")]
    let target_app_bundle = {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not locate current executable: {e}"))?;
        find_macos_app_bundle(&exe).ok_or_else(|| {
            "In-app updates are only available in packaged CompressO.app builds.".to_string()
        })?
    };

    let client = build_http_client(300)?;
    let mut resp = client
        .get(&info.url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Update download failed with HTTP {}",
            resp.status().as_u16()
        ));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut data = if total > 0 {
        Vec::with_capacity(total.min(512 * 1024 * 1024) as usize)
    } else {
        Vec::new()
    };
    let mut last_pct: u8 = 0;
    on_progress(0);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Update download interrupted: {e}"))?
    {
        data.extend_from_slice(&chunk);
        if total > 0 {
            let pct = ((data.len() as f64 / total as f64) * 100.0)
                .clamp(0.0, 100.0)
                .round() as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(pct);
            }
        }
    }
    on_progress(100);

    verify_minisign(&data, signature)?;

    // Flush history and stop any running media child processes before replacing.
    crate::core::media_process::kill_running_processes();
    let app_handle = crate::core::host::AppHandle::new();
    crate::sys::history::flush_blocking(&app_handle);

    #[cfg(target_os = "macos")]
    {
        install_macos_bundle(&data, &target_app_bundle)?;
        return Ok(InstallOutcome::Relaunched);
    }

    #[cfg(target_os = "windows")]
    {
        install_windows_nsis(&data, &info.version)?;
        return Ok(InstallOutcome::Relaunched);
    }

    #[cfg(target_os = "linux")]
    {
        install_linux_appimage(&data)?;
        return Ok(InstallOutcome::Relaunched);
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Ok(InstallOutcome::OpenReleasePage(format!(
            "{RELEASES_TAG_URL}/{}",
            info.version
        )))
    }
}

/// Walks up from `CompressO.app/Contents/MacOS/CompressO` to `CompressO.app`.
pub fn find_macos_app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let ext = app_dir.extension().and_then(|e| e.to_str())?;
    if !ext.eq_ignore_ascii_case("app") {
        return None;
    }
    Some(app_dir.to_path_buf())
}

#[cfg(target_os = "macos")]
fn install_macos_bundle(tar_gz_bytes: &[u8], target_app: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};

    replace_macos_bundle(tar_gz_bytes, target_app)?;

    // Clear quarantine flag if present, then spawn detached relaunch.
    let _ = Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(target_app)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    Command::new("open")
        .arg("-n")
        .arg(target_app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Updated app installed, but relaunch failed: {e}"))?;

    Ok(())
}

#[cfg(target_os = "macos")]
fn replace_macos_bundle(tar_gz_bytes: &[u8], target_app: &Path) -> Result<(), String> {
    use flate2::read::GzDecoder;
    use std::fs;

    let parent_dir = target_app
        .parent()
        .ok_or_else(|| "Could not determine parent folder of CompressO.app.".to_string())?;
    let pid = std::process::id();
    let stage_dir = parent_dir.join(format!(".CompressO-update-{pid}"));
    let backup_app = parent_dir.join(format!(".CompressO-backup-{pid}.app"));

    let _ = fs::remove_dir_all(&stage_dir);
    let _ = fs::remove_dir_all(&backup_app);
    fs::create_dir_all(&stage_dir)
        .map_err(|e| format!("Cannot write to {}: {e}", parent_dir.display()))?;

    let unpack_result = (|| -> Result<PathBuf, String> {
        let gz = GzDecoder::new(std::io::Cursor::new(tar_gz_bytes));
        let mut archive = tar::Archive::new(gz);
        archive
            .unpack(&stage_dir)
            .map_err(|e| format!("Failed to extract update archive: {e}"))?;

        let app = stage_dir.join("CompressO.app");
        let contents = app.join("Contents");
        if !contents.join("Info.plist").is_file()
            || !contents.join("MacOS/CompressO").is_file()
            || !contents.join("MacOS/compresso-cli").is_file()
        {
            return Err("Update archive contains an incomplete CompressO.app.".to_string());
        }
        Ok(app)
    })();

    let extracted_app = match unpack_result {
        Ok(p) => p,
        Err(err) => {
            let _ = fs::remove_dir_all(&stage_dir);
            return Err(err);
        }
    };

    // Atomic swap: current -> backup, new -> current, then clean up backup.
    if let Err(e) = fs::rename(target_app, &backup_app) {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(format!("Failed to stage existing app bundle: {e}"));
    }

    if let Err(e) = fs::rename(&extracted_app, target_app) {
        // Roll back on failure so the user is never left without the app.
        let _ = fs::rename(&backup_app, target_app);
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(format!("Failed to install updated app bundle: {e}"));
    }

    let _ = fs::remove_dir_all(&backup_app);
    let _ = fs::remove_dir_all(&stage_dir);

    Ok(())
}

#[cfg(target_os = "windows")]
fn install_windows_nsis(exe_bytes: &[u8], version: &str) -> Result<(), String> {
    use std::fs;
    use std::process::{Command, Stdio};

    let tmp_path = std::env::temp_dir().join(format!("CompressO_update_{version}.exe"));
    fs::write(&tmp_path, exe_bytes)
        .map_err(|e| format!("Failed to write update installer: {e}"))?;

    Command::new(&tmp_path)
        .arg("/P")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to launch update installer: {e}"))?;

    Ok(())
}

#[cfg(target_os = "linux")]
fn install_linux_appimage(appimage_bytes: &[u8]) -> Result<(), String> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    let appimage_path = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .ok_or_else(|| "APPIMAGE environment variable is not set.".to_string())?;
    let parent = appimage_path
        .parent()
        .ok_or_else(|| "Could not determine AppImage directory.".to_string())?;
    let tmp_path = parent.join(format!(".CompressO-update-{}.AppImage", std::process::id()));

    fs::write(&tmp_path, appimage_bytes)
        .map_err(|e| format!("Failed to write updated AppImage: {e}"))?;
    fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Failed to make updated AppImage executable: {e}"))?;
    if let Err(e) = fs::rename(&tmp_path, &appimage_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace AppImage: {e}"));
    }

    Command::new(&appimage_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Updated AppImage installed, but relaunch failed: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_upgrade_preserves_existing_app_until_bundle_is_complete() {
        use flate2::{write::GzEncoder, Compression};
        use std::fs;

        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("CompressO.app");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("old"), b"previous").unwrap();
        let source = root.path().join("new");
        let bin = source.join("Contents/MacOS");
        fs::create_dir_all(&bin).unwrap();
        fs::write(source.join("Contents/Info.plist"), b"plist").unwrap();
        fs::write(bin.join("CompressO"), b"updated").unwrap();
        let archive = || {
            let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
            tar.append_dir_all("CompressO.app", &source).unwrap();
            tar.into_inner().unwrap().finish().unwrap()
        };
        assert!(replace_macos_bundle(b"broken", &target).is_err());
        assert!(replace_macos_bundle(&archive(), &target).is_err());
        assert_eq!(fs::read(target.join("old")).unwrap(), b"previous");
        fs::write(bin.join("compresso-cli"), b"cli").unwrap();
        replace_macos_bundle(&archive(), &target).unwrap();
        assert_eq!(fs::read(target.join("Contents/MacOS/CompressO")).unwrap(), b"updated");
        assert!(!target.join("old").exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[test]
    fn pinned_pubkey_decodes_cleanly() {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(UPDATER_PUBKEY_B64.trim())
            .expect("base64 pubkey");
        let text = String::from_utf8(raw).expect("utf8 pubkey");
        assert!(text.contains("6CF23E01C75678F8"));
        decode_pubkey().expect("pinned pubkey must decode");
    }

    #[test]
    fn semver_comparison_handles_v_prefix() {
        assert!(is_newer_version("5.0.0", "5.0.1").unwrap());
        assert!(is_newer_version("5.0.0", "v5.1.0").unwrap());
        assert!(!is_newer_version("5.0.0", "5.0.0").unwrap());
        assert!(!is_newer_version("5.0.0", "4.9.9").unwrap());
    }

    #[test]
    fn verify_minisign_rejects_invalid_signature() {
        let err = verify_minisign(b"hello", "not-a-valid-signature").unwrap_err();
        assert!(err.contains("Invalid updater signature"));
    }

    #[test]
    fn find_macos_app_bundle_validates_structure() {
        let bundled = Path::new("/Applications/CompressO.app/Contents/MacOS/CompressO");
        assert_eq!(
            find_macos_app_bundle(bundled).as_deref(),
            Some(Path::new("/Applications/CompressO.app"))
        );
        let dev = Path::new("/Users/niraj/Documents/compressO/gpui-app/target/debug/CompressO");
        assert_eq!(find_macos_app_bundle(dev), None);
    }

    #[test]
    fn linux_packages_select_their_own_asset_and_never_self_install() {
        for (marker, expected) in [
            ("rpm\n", "linux-x86_64-rpm"),
            ("arch\n", "linux-x86_64-arch"),
            ("", "linux-x86_64-deb"),
        ] {
            let (keys, install) = linux_platform_keys(false, marker);
            assert_eq!(keys[0], expected);
            assert!(!install);
        }
        // An inherited APPIMAGE from another launcher cannot override ownership.
        for marker in ["rpm", "arch"] {
            assert_eq!(linux_platform_keys(true, marker), linux_platform_keys(false, marker));
        }
        let (keys, install) = linux_platform_keys(true, "");
        assert_eq!(keys, ["linux-x86_64-appimage", "linux-x86_64"]);
        assert!(install);
    }

    #[test]
    fn parse_latest_json_selects_platform() {
        let raw = r#"{
            "version": "5.1.0",
            "notes": "- Faster video compression\n- Bug fixes",
            "pub_date": "2026-12-14T00:00:00Z",
            "platforms": {
                "darwin-aarch64": {
                    "signature": "sig123",
                    "url": "https://example.com/CompressO_5.1.0_aarch64.app.tar.gz"
                }
            }
        }"#;
        let manifest: LatestManifest = serde_json::from_str(raw).unwrap();
        let info = select_platform_asset(&manifest, &["darwin-aarch64"], true).unwrap();
        assert_eq!(info.version, "5.1.0");
        assert_eq!(info.signature.as_deref(), Some("sig123"));
        assert!(info.can_self_install);
    }
}

//! Desktop launch forwarding and window-state persistence.
//! CLI and MCP requests are handled separately by `sys::cli_server`.

use std::path::{Path, PathBuf};

fn is_supported_media_path(path: &Path) -> bool {
    use crate::core::contract::spec::{
        AUDIO_INPUT_EXTENSIONS, DOCUMENT_INPUT_EXTENSIONS, IMAGE_INPUT_EXTENSIONS,
        VIDEO_INPUT_EXTENSIONS,
    };
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => VIDEO_INPUT_EXTENSIONS
            .iter()
            .chain(IMAGE_INPUT_EXTENSIONS.iter())
            .chain(AUDIO_INPUT_EXTENSIONS.iter())
            .chain(DOCUMENT_INPUT_EXTENSIONS.iter())
            .any(|e| e.eq_ignore_ascii_case(ext)),
        None => false,
    }
}

/// Filter directory contents, but let the normal importer handle explicit files.
fn collect_media_paths(root: &Path) -> std::io::Result<Vec<String>> {
    let mut kept = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() && is_supported_media_path(&path) {
                kept.push(path.to_string_lossy().into_owned());
            }
        }
    }
    Ok(kept)
}

fn expand_import_paths(paths: impl Iterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        let path = Path::new(&p);
        if path.is_dir() {
            if let Ok(files) = collect_media_paths(path) {
                out.extend(files);
            }
        } else if path.is_file() {
            out.push(p);
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn argv_import_paths() -> Vec<String> {
    expand_import_paths(std::env::args().skip(1).filter(|arg| !arg.starts_with('-')))
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{start_single_instance_listener, try_forward_to_running_instance};

/// Prefer the runtime directory and fall back to a per-user temporary socket.
#[cfg(unix)]
fn single_instance_socket() -> PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        if !rt.is_empty() {
            return PathBuf::from(rt).join("compresso-gpui.sock");
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    std::env::temp_dir().join(format!("compresso-gpui-{user}.sock"))
}

/// Forward argv import paths to a running instance. Returns
/// true when a listener accepted the payload (caller exits).
#[cfg(unix)]
pub fn try_forward_to_running_instance(paths: &[String]) -> bool {
    forward_to_socket(&single_instance_socket(), paths)
}

#[cfg(unix)]
fn forward_to_socket(sock: &Path, paths: &[String]) -> bool {
    use std::io::Write as _;
    let mut stream = match std::os::unix::net::UnixStream::connect(sock) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(500)));
    if paths.is_empty()
        && (crate::sys::cli_server::is_background_launch()
            || std::env::args().any(|arg| arg == crate::sys::login_item::OPENED_AT_LOGIN_ARG))
    {
        return true;
    }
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
#[cfg(unix)]
pub fn start_single_instance_listener() -> Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>> {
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
                let _ = tx.send(parse_launch(&buf));
            });
        }
    });
    Some(rx)
}

#[cfg(unix)]
fn parse_launch(message: &str) -> (Vec<String>, bool) {
    let mut focus = false;
    let mut paths = Vec::new();
    for line in message.lines().map(str::trim) {
        match line {
            "FOCUS" => focus = true,
            "" => (),
            path => paths.push(path.to_owned()),
        }
    }
    (paths, focus)
}

#[cfg(unix)]
fn xdg_config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
}

/// Global screen coordinates and window mode to restore on launch.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedWindowBounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
    pub fullscreen: bool,
}

fn window_state_path() -> PathBuf {
    #[cfg(windows)]
    let base = crate::core::paths::app_data_dir().unwrap_or_else(std::env::temp_dir);
    #[cfg(unix)]
    let base = xdg_config_home().join("compresso-gpui");
    base.join("window-state.json")
}

pub fn load_window_state() -> Option<SavedWindowBounds> {
    read_window_state(&window_state_path())
}

fn read_window_state(path: &Path) -> Option<SavedWindowBounds> {
    let raw = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let saved = SavedWindowBounds {
        x: v.get("x")?.as_f64()? as f32,
        y: v.get("y")?.as_f64()? as f32,
        w: v.get("w")?.as_f64()? as f32,
        h: v.get("h")?.as_f64()? as f32,
        maximized: v
            .get("maximized")
            .and_then(|b| b.as_bool())
            .unwrap_or(false),
        fullscreen: v
            .get("fullscreen")
            .and_then(|b| b.as_bool())
            .unwrap_or(false),
    };
    // Reject degenerate geometry (corrupt/hand-edited files).
    if saved.w < 100.0 || saved.h < 100.0 || !saved.x.is_finite() || !saved.y.is_finite() {
        return None;
    }
    Some(saved)
}

pub fn save_window_state(saved: &SavedWindowBounds) -> Result<(), String> {
    write_window_state(&window_state_path(), saved)
}

fn write_window_state(path: &Path, saved: &SavedWindowBounds) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let body = serde_json::json!({
        "x": saved.x, "y": saved.y, "w": saved.w, "h": saved.h,
        "maximized": saved.maximized, "fullscreen": saved.fullscreen,
    })
    .to_string();
    std::fs::write(path, body).map_err(|e| format!("write {}: {e}", path.display()))
}

/// Latest window bounds mirrored from the render poll so
/// off-loop cleanup paths (window-closed observer, X11 watchdog
/// thread) can persist state without a Window handle.
static LAST_BOUNDS: std::sync::Mutex<Option<SavedWindowBounds>> = std::sync::Mutex::new(None);

pub fn store_last_bounds(b: SavedWindowBounds) {
    if let Ok(mut g) = LAST_BOUNDS.lock() {
        *g = Some(b);
    }
}

pub fn last_bounds() -> Option<SavedWindowBounds> {
    LAST_BOUNDS.lock().ok().and_then(|g| g.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_filter_folders_and_deduplicate_explicit_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("sub")).unwrap();
        let slide = root.join("sub").join("file.PPTX");
        std::fs::write(&slide, []).unwrap();
        for name in ["video.MP4", "ignore.txt", "explicit.txt"] {
            std::fs::write(root.join(name), []).unwrap();
        }
        let path = |name: &str| root.join(name).to_string_lossy().into_owned();
        let inputs = ["", "video.MP4", "missing.png", "explicit.txt"]
            .into_iter()
            .map(path);
        assert_eq!(
            expand_import_paths(inputs),
            [
                path("explicit.txt"),
                slide.to_string_lossy().into_owned(),
                path("video.MP4")
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn forwards_focus_and_paths_to_running_instance() {
        use std::io::Read;
        use std::os::unix::net::UnixListener;
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("test.sock");
        let paths = vec!["/tmp/one file.mp4".to_owned(), "/tmp/two.pdf".to_owned()];
        assert!(!forward_to_socket(&socket, &paths));
        let listener = UnixListener::bind(&socket).unwrap();
        assert!(forward_to_socket(&socket, &paths));
        let mut message = String::new();
        listener
            .accept()
            .unwrap()
            .0
            .read_to_string(&mut message)
            .unwrap();
        assert_eq!(parse_launch(&message), (paths, true));
        assert_eq!(parse_launch("FOCUS\n"), (vec![], true));
        assert_eq!(parse_launch(""), (vec![], false));
    }

    #[test]
    fn window_state_restores_bounds_and_handles_invalid_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile/window-state.json");
        let bounds = SavedWindowBounds {
            x: -720.,
            y: 20.,
            w: 1280.,
            h: 720.,
            maximized: true,
            fullscreen: false,
        };
        assert_eq!(read_window_state(&path), None);
        write_window_state(&path, &bounds).unwrap();
        assert_eq!(read_window_state(&path), Some(bounds));
        for invalid in ["{", r#"{"x":0,"y":0,"w":0,"h":720}"#] {
            std::fs::write(&path, invalid).unwrap();
            assert_eq!(read_window_state(&path), None);
        }
    }
}

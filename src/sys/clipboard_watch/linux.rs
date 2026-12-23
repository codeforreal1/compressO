//! Background clipboard changes only. Manual paste stays on GPUI's focused clipboard.
use anyhow::{ensure, Result};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::{
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        LazyLock,
    },
};
use tokio::sync::watch;

#[path = "wayland.rs"]
mod wayland;
#[path = "x11.rs"]
mod x11;

pub const OWN_COPY: &str = "application/x-compresso-copy";
const LIMIT: usize = 64 * 1024 * 1024;
static SUPPORTED: AtomicBool = AtomicBool::new(false);
static REQUESTED: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);

pub fn supported() -> bool {
    SUPPORTED.load(Ordering::Acquire)
}

pub fn request(enabled: bool) {
    REQUESTED.send_replace(enabled);
}

pub fn init(cx: &mut gpui_kit::App) {
    if crate::sys::cli_server::is_launched_for_cli() {
        return;
    }
    // Never use the XWayland clipboard to bypass a Wayland session's permissions.
    let backend = match cx.compositor_name() {
        "Wayland" => wayland::run,
        "X11" if std::env::var_os("WAYLAND_DISPLAY").is_none() => x11::run,
        _ => return,
    };
    let mut requested = REQUESTED.subscribe();
    cx.spawn(async move |cx| {
        let result = crate::core::host::spawn_blocking(move || backend(None)).await;
        if !matches!(result, Ok(Ok(()))) {
            log::debug!("Clipboard watching unavailable: {result:?}");
            return;
        }
        SUPPORTED.store(true, Ordering::Release);
        let _ = cx.update(|cx| cx.refresh_windows());
        loop {
            let enabled = *requested.borrow_and_update();
            if !enabled {
                if requested.changed().await.is_err() {
                    break;
                }
                continue;
            }
            // Closing the socket wakes an idle worker immediately, even with no copies.
            let Ok((cancel, stop)) = UnixStream::pair() else {
                break;
            };
            let mut worker = crate::core::host::spawn_blocking(move || backend(Some(stop)));
            tokio::select! {
                _ = requested.changed() => {
                    drop(cancel);
                    let _ = worker.await;
                }
                result = &mut worker => {
                    log::warn!("Clipboard monitoring stopped: {result:?}");
                    break;
                }
            }
        }
        SUPPORTED.store(false, Ordering::Release);
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

fn wait(fd: &impl AsFd, stop: &UnixStream, timeout: Option<&Timespec>) -> Result<bool> {
    let mut fds = [
        PollFd::new(fd, PollFlags::IN),
        PollFd::new(stop, PollFlags::IN),
    ];
    loop {
        match poll(&mut fds, timeout) {
            Err(rustix::io::Errno::INTR) => continue,
            result => {
                ensure!(result? != 0, "clipboard read timed out");
                return Ok(fds[1].revents().is_empty());
            }
        }
    }
}

fn cancelled(stop: &UnixStream) -> bool {
    let mut fds = [PollFd::new(stop, PollFlags::IN)];
    !matches!(poll(&mut fds, Some(&Timespec::default())), Ok(0))
}

fn media_type(formats: &[String]) -> Option<&'static str> {
    let own = format!("pid/{}", std::process::id());
    if formats
        .iter()
        .any(|f| f == OWN_COPY || f == &own || f == "x-kde-passwordManagerHint")
    {
        return None;
    }
    [
        "x-special/gnome-copied-files",
        "text/uri-list",
        "image/png",
        "image/jpeg",
        "image/webp",
        "image/gif",
    ]
    .into_iter()
    .find(|mime| formats.iter().any(|f| f == mime))
}

fn files(data: &[u8]) -> Vec<String> {
    let Ok(text) = std::str::from_utf8(data) else {
        return vec![];
    };
    if text.lines().next() == Some("cut") {
        return vec![];
    }
    let mut paths = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines().map(str::trim) {
        if !line.starts_with("file:///") && !line.starts_with("file://localhost/") {
            continue;
        }
        let Some(path) = crate::sys::fs_ops::clipboard_entry_to_path(line) else {
            continue;
        };
        let p = std::path::Path::new(&path);
        if (p.is_dir() || (p.is_file() && crate::core::probe::is_supported_media(p)))
            && seen.insert(path.clone())
        {
            paths.push(path);
        }
    }
    paths
}

fn ingest(mime: &str, data: &[u8], stop: &UnixStream) -> Result<()> {
    if data.is_empty() || data.len() > LIMIT || cancelled(stop) {
        return Ok(());
    }
    let paths = if mime.starts_with("image/") {
        let format = image::guess_format(data)?;
        ensure!(
            format.to_mime_type() == mime,
            "clipboard image format mismatch"
        );
        let Some(dir) = crate::core::paths::app_cache_dir() else {
            return Ok(());
        };
        let dir = dir.join("clipboard-import");
        std::fs::create_dir_all(&dir)?;
        let mut file = tempfile::Builder::new()
            .prefix("copied-")
            .suffix(&format!(".{}", format.extensions_str()[0]))
            .tempfile_in(dir)?;
        std::io::Write::write_all(&mut file, data)?;
        if cancelled(stop) {
            return Ok(());
        }
        vec![file.into_temp_path().keep()?.to_string_lossy().into_owned()]
    } else {
        files(data)
    };
    if !paths.is_empty() && !cancelled(stop) {
        crate::app::tray_window::ingest_drop_zone_paths(paths);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_files_and_ignore_text_private_and_own_copies() {
        let choose =
            |types: &[&str]| media_type(&types.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            choose(&["image/png", "text/uri-list"]),
            Some("text/uri-list")
        );
        assert_eq!(choose(&["image/jpeg"]), Some("image/jpeg"));
        for ty in [
            OWN_COPY,
            "x-kde-passwordManagerHint",
            &format!("pid/{}", std::process::id()),
        ] {
            assert_eq!(choose(&["image/png", ty]), None);
        }
        assert_eq!(choose(&["text/plain", "text/html"]), None);
    }

    #[test]
    fn only_copied_local_supported_files_are_imported_once() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a b.png");
        std::fs::write(&path, []).unwrap();
        let uri = format!("file://{}/a%20b.png", tmp.path().display());
        let data = format!(
            "copy\r\n{uri}\r\n{uri}\r\nfile://remote{}\nfile:///missing",
            path.display()
        );
        assert_eq!(files(data.as_bytes()), [path.to_string_lossy()]);
        assert!(files(format!("cut\n{uri}").as_bytes()).is_empty());
        assert!(files(format!("file://remote{}", path.display()).as_bytes()).is_empty());
    }

    #[test]
    fn disabling_wakes_an_idle_listener() {
        let (cancel, stop) = UnixStream::pair().unwrap();
        let (reader, _writer) = UnixStream::pair().unwrap();
        assert!(!cancelled(&stop));
        drop(cancel);
        assert!(cancelled(&stop));
        assert!(!wait(&reader, &stop, Some(&Timespec::default())).unwrap());
    }
}

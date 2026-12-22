//! Probe only on the playback worker. Never load optional VA drivers in GPUI.
use super::PreviewBackend;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const LIBRARIES: [&str; 3] = ["libdrm.so.2", "libva.so.2", "libva-drm.so.2"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Device {
    id: u32,
    driver: Option<&'static str>,
}

impl Device {
    pub(super) fn path(self) -> String {
        format!("/dev/dri/renderD{}", self.id)
    }

    // Apply the same choice to the probe and playback child only.
    pub(super) fn configure(self, cmd: &mut Command) {
        if let Some(driver) = self.driver {
            cmd.env("LIBVA_DRIVER_NAME", driver);
        }
    }
}

fn select_device(
    id: u32,
    intel: bool,
    pinned: bool,
    mut works: impl FnMut(Device) -> bool,
) -> Option<Device> {
    let default = Device { id, driver: None };
    if works(default) {
        return Some(default);
    }
    if !intel || pinned {
        return None;
    }
    // Intel's default driver can initialize successfully yet reject video
    // processing. Let libva resolve installed drivers using its normal paths.
    ["i965", "iHD"]
        .into_iter()
        .map(|name| Device {
            id,
            driver: Some(name),
        })
        .find(|device| works(*device))
}

pub(super) fn backend(ffmpeg: &Path) -> PreviewBackend {
    static DEVICE: OnceLock<Option<Device>> = OnceLock::new();
    DEVICE
        .get_or_init(|| detect(ffmpeg))
        .map_or(PreviewBackend::Default, PreviewBackend::Vaapi)
}

fn detect(ffmpeg: &Path) -> Option<Device> {
    // The Linux bundle is x86-64. ARM host libraries cannot satisfy its
    // lazy imports under emulation. Missing imports can abort FFmpeg.
    let dirs = [
        "/usr/lib/x86_64-linux-gnu",
        "/lib/x86_64-linux-gnu",
        "/usr/lib64",
        "/lib64",
        "/usr/lib",
    ];
    if !cfg!(target_arch = "x86_64")
        || !LIBRARIES
            .iter()
            .all(|lib| dirs.iter().any(|dir| Path::new(dir).join(lib).is_file()))
    {
        log::info!("[video-player] VA-API runtime unavailable, using CPU scaling");
        return None;
    }

    let mut nodes: Vec<u32> = fs::read_dir("/dev/dri")
        .ok()?
        .flatten()
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_prefix("renderD")?
                .parse()
                .ok()
        })
        .collect();
    nodes.sort_unstable();
    let deadline = Instant::now() + Duration::from_millis(1500);
    for id in nodes {
        if Instant::now() >= deadline {
            break;
        }
        let path = Device { id, driver: None }.path();
        if fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .is_err()
        {
            continue;
        }
        let intel = fs::read_to_string(format!("/sys/class/drm/renderD{id}/device/vendor"))
            .is_ok_and(|value| value.trim() == "0x8086");
        let pinned = std::env::var_os("LIBVA_DRIVER_NAME").is_some();
        if let Some(device) = select_device(id, intel, pinned, |device| {
            Instant::now() < deadline && probe(ffmpeg, device, deadline)
        }) {
            log::info!("[video-player] VA-API scaling verified on {device:?}");
            return Some(device);
        }
    }
    None
}

pub(super) fn scale(w: u32, h: u32, nv12: bool) -> String {
    let convert = if nv12 { "" } else { ",format=bgra" };
    format!("scale_vaapi=w={w}:h={h}:format=nv12,hwdownload,format=nv12{convert}")
}

fn probe(ffmpeg: &Path, device: Device, deadline: Instant) -> bool {
    // Verify a real upload, resize and transfer. The first playback attempt
    // still checks the source codec and profile independently for each file.
    let mut cmd = super::super::tools::command_for_path(ffmpeg);
    device.configure(&mut cmd);
    let child = cmd
        .args([
            "-v",
            "error",
            "-init_hw_device",
            &format!("vaapi=preview:{}", device.path()),
            "-filter_hw_device",
            "preview",
            "-f",
            "lavfi",
            "-i",
            "color=s=640x360",
            "-vf",
            &format!("format=nv12,hwupload,{}", scale(320, 180, false)),
            "-frames:v",
            "1",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    child.is_ok_and(|child| wait_for_probe(child, deadline))
}

fn wait_for_probe(mut child: Child, deadline: Instant) -> bool {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_retry_uses_the_first_working_driver_for_playback() {
        let mut attempts = Vec::new();
        let device = select_device(128, true, false, |device| {
            attempts.push(device.driver);
            device.driver == Some("i965")
        })
        .unwrap();
        assert_eq!(attempts, [None, Some("i965")]);
        let mut cmd = Command::new("unused");
        device.configure(&mut cmd);
        assert_eq!(
            cmd.get_envs().next(),
            Some(("LIBVA_DRIVER_NAME".as_ref(), Some("i965".as_ref())))
        );
        assert_eq!(device.path(), "/dev/dri/renderD128");
    }

    #[test]
    fn preserve_working_default_and_never_override_non_intel_or_pinned_drivers() {
        assert_eq!(
            select_device(128, true, false, |_| true).unwrap().driver,
            None
        );
        for (intel, pinned) in [(false, false), (true, true)] {
            assert!(select_device(128, intel, pinned, |device| device.driver.is_some()).is_none());
        }
        assert!(select_device(128, true, false, |_| false).is_none());
    }

    #[test]
    fn timed_out_probe_is_reaped() {
        let child = std::process::Command::new("sleep")
            .arg("10")
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(!wait_for_probe(child, Instant::now()));
        assert!(!Path::new(&format!("/proc/{pid}")).exists());
    }

    #[test]
    fn unavailable_device_cannot_enable_acceleration() {
        let Ok(ffmpeg) = super::super::resolve_bundled_ffmpeg() else {
            return;
        };
        assert!(!probe(
            &ffmpeg,
            Device {
                id: u32::MAX,
                driver: None
            },
            Instant::now() + Duration::from_secs(2)
        ));
    }
}

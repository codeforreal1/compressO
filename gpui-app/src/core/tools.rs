//! Bundled compression tool resolution (strictly offline, never invokes system `ffmpeg`).
//!
//! Resolves CompressO's pinned binaries (`compresso_ffmpeg`, `compresso_ffprobe`,
//! `compresso_gifski`, `compresso_pngquant`, `compresso_jpegoptim`, `compresso_cjxl`,
//! `compresso_djxl`, `compresso_heif-enc`, `compresso_heif-dec`) from:
//! 1. Extracted tool bundle in `app_data_dir()/tools/`
//! 2. Bundled `bin/` sibling of the running executable
//! 3. Development repo sidecars in `src-tauri/bin/compresso_<name>-<target>`

use std::path::PathBuf;
use std::process::Command;

use super::paths::app_data_dir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum BundledTool {
    Ffmpeg,
    Ffprobe,
    Gifski,
    Pngquant,
    Jpegoptim,
    Cjxl,
    Djxl,
    Jxlinfo,
    HeifEnc,
    HeifDec,
    Vtracer,
}

impl BundledTool {
    pub const fn bin_stem(self) -> &'static str {
        match self {
            Self::Ffmpeg => "compresso_ffmpeg",
            Self::Ffprobe => "compresso_ffprobe",
            Self::Gifski => "compresso_gifski",
            Self::Pngquant => "compresso_pngquant",
            Self::Jpegoptim => "compresso_jpegoptim",
            Self::Cjxl => "compresso_cjxl",
            Self::Djxl => "compresso_djxl",
            Self::Jxlinfo => "compresso_jxlinfo",
            Self::HeifEnc => "compresso_heif-enc",
            Self::HeifDec => "compresso_heif-dec",
            Self::Vtracer => "compresso_vtracer",
        }
    }
}

const fn target_triple() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "x86_64-apple-darwin"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "x86_64-pc-windows-msvc"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "x86_64-unknown-linux-gnu"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
    )))]
    {
        "unknown"
    }
}

fn exe_suffix() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        ".exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        ""
    }
}

/// Locate the bundled binary for `tool`. Never falls back to system PATH.
pub fn resolve_tool(tool: BundledTool) -> Result<PathBuf, String> {
    let stem = tool.bin_stem();
    let suffix = exe_suffix();
    let plain_name = format!("{stem}{suffix}");
    let suffixed_name = format!("{stem}-{}{suffix}", target_triple());

    // 1. Extracted tool bundle under app_data_dir/tools/ (supports both
    //    `tools/<plain>` and Tauri's `tools/<target>/<sha256>/<plain>`)
    if let Some(data_dir) = app_data_dir() {
        let tools_root = data_dir.join("tools");
        let direct = tools_root.join(&plain_name);
        if direct.is_file() {
            return Ok(direct);
        }
        let target_dir = tools_root.join(target_triple());
        if let Ok(entries) = std::fs::read_dir(&target_dir) {
            for entry in entries.flatten() {
                let candidate = entry.path().join(&plain_name);
                if candidate.is_file() && entry.path().join("ready.json").is_file() {
                    return Ok(candidate);
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(&tools_root) {
            for entry in entries.flatten() {
                let candidate = entry.path().join(&plain_name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }

    // 2. Sibling of executable (packaged app) or macOS .app Contents/Resources/bin
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            for rel in [
                exe_dir.join(&plain_name),
                exe_dir.join("bin").join(&plain_name),
                exe_dir.join("bin").join(&suffixed_name),
                exe_dir.join("../Resources/bin").join(&plain_name),
                exe_dir.join("../Resources/bin").join(&suffixed_name),
            ] {
                if rel.is_file() {
                    return Ok(rel);
                }
            }
            // Walk up to find repo `src-tauri/bin/` during `cargo run` / `target/debug/compresso`
            let mut cursor = exe_dir.to_path_buf();
            for _ in 0..5 {
                let dev_sidecar = cursor.join("src-tauri").join("bin").join(&suffixed_name);
                if dev_sidecar.is_file() {
                    return Ok(dev_sidecar);
                }
                if !cursor.pop() {
                    break;
                }
            }
        }
    }

    // 3. CWD-relative and compile-time repo-relative dev sidecars (`src-tauri/bin/`)
    for base in [
        PathBuf::from("src-tauri").join("bin"),
        PathBuf::from("..").join("src-tauri").join("bin"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src-tauri")
            .join("bin"),
    ] {
        let sidecar = base.join(&suffixed_name);
        if sidecar.is_file() {
            return Ok(sidecar);
        }
    }

    Err(format!(
        "Bundled tool `{plain_name}` not found in app bundle or src-tauri/bin"
    ))
}

/// Build a `std::process::Command` for a bundled CompressO tool.
pub fn tool_command(tool: BundledTool) -> Result<Command, String> {
    Ok(command_for_path(&resolve_tool(tool)?))
}

/// Shared by streaming decoders and one-shot tools. Both run without a Windows console.
pub(super) fn command_for_path(path: &std::path::Path) -> Command {
    let command = Command::new(path);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        let mut cmd = command;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd
    };
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bundled_ffprobe_and_ffmpeg() {
        assert!(resolve_tool(BundledTool::Ffprobe).is_ok());
        assert!(resolve_tool(BundledTool::Ffmpeg).is_ok());
    }
}

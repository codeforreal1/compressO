//! Bundled tool command builder (`tool_bundle::command` & `tool_bundle::command_plain`).
//!
//! Preserves the exact public API expected by `ffmpeg.rs`, `ffprobe.rs`, `image.rs`,
//! `image_codecs.rs`, `hardware_encoder.rs`, and `waveform.rs` while resolving strictly
//! from CompressO's bundled binaries (never system PATH).

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Serialize;

use super::host::AppHandle;
use super::tools::{resolve_tool, BundledTool};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub ready: bool,
    pub phase: String,
    pub message: String,
    pub progress: f64,
}

pub fn is_ready(_app: &AppHandle) -> bool {
    resolve_tool(BundledTool::Ffmpeg).is_ok() && resolve_tool(BundledTool::Ffprobe).is_ok()
}

pub fn get_tool_status(app: AppHandle) -> ToolStatus {
    let ready = is_ready(&app);
    ToolStatus {
        ready,
        phase: if ready { "ready" } else { "error" }.to_string(),
        message: if ready {
            "Bundled tools ready".to_string()
        } else {
            "Bundled compression tools not found".to_string()
        },
        progress: if ready { 1.0 } else { 0.0 },
    }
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
        "heif-enc" | "compresso_heif-enc" => Ok(BundledTool::HeifEnc),
        "heif-dec" | "compresso_heif-dec" => Ok(BundledTool::HeifDec),
        other => Err(format!("Unknown bundled tool: {other}")),
    }
}

pub fn resolve_tool_path(tool: &str) -> Result<PathBuf, String> {
    resolve_tool(map_tool(tool)?)
}

/// Build a configured `std::process::Command` for a bundled tool (matching `tauri_plugin_shell` defaults).
pub fn command(_app: &AppHandle, tool: &str) -> Result<Command, String> {
    command_plain(tool)
}

/// Plain-host variant (identical to `command` in native GPUI).
pub fn command_plain(tool: &str) -> Result<Command, String> {
    let path = resolve_tool_path(tool)?;
    let mut cmd = Command::new(path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(cmd)
}

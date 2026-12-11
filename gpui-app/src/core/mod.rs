//! Native CompressO Rust backend modules (Tauri-free).
//!
//! Ported directly from `src-tauri/src/{core,sys}` slice-by-slice:
//! - Slice 1: `paths`, `settings`, `presets`, `history` (persistence + OS actions)
//! - Slice 2+: `tool_bundle`, `ffprobe`, `media_process`, `ffmpeg`, `image`, ...

pub mod history;
pub mod paths;
pub mod presets;
pub mod probe;
pub mod settings;
pub mod tools;
pub mod video_compress;

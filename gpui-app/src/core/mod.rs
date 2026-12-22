//! Native CompressO Rust backend modules (Tauri-free).
//!
//! Ported directly from `src-tauri/src/{core,sys}` slice-by-slice:
//! - Slice 1: `paths`, `settings`, `presets`, `history` (persistence + OS actions)
//! - Slice 2+: `tool_bundle`, `ffprobe`, `media_process`, `ffmpeg`, `image`, ...

#[allow(dead_code)]
pub mod batch;
#[allow(dead_code)]
pub mod compression_status;
mod compression_job;
#[allow(dead_code)]
pub mod contract;
#[allow(dead_code)]
pub mod cpu_limit;
#[allow(dead_code)]
pub mod document;
mod document_progress;
#[allow(dead_code)]
pub mod domain;
pub mod metadata;
#[allow(dead_code)]
pub mod drop_queue;
#[allow(dead_code)]
pub mod ffmpeg;
#[allow(dead_code)]
pub mod ffprobe;
#[allow(dead_code)]
pub mod hardware_encoder;
pub mod history;
#[allow(dead_code)]
pub mod host;
#[allow(dead_code)]
pub mod image;
#[allow(dead_code)]
pub mod image_codecs;
#[allow(dead_code)]
pub mod image_dynamic_range;
#[allow(dead_code)]
pub mod image_dynamic_range_portable;
#[allow(dead_code)]
pub mod image_info;
#[allow(dead_code)]
pub mod media_process;
#[allow(dead_code)]
pub mod ooxml;
pub mod office_preview;
#[allow(dead_code)]
pub mod orientation;
pub mod paths;
#[allow(dead_code)]
pub mod planning;
pub mod presets;
pub mod probe;
#[allow(dead_code)]
pub mod queue_runner;
#[allow(dead_code)]
pub mod session;
pub mod settings;
#[allow(dead_code)]
pub mod tool_bundle;
pub mod tools;
pub mod ui_migration;
pub mod video_compress;
pub mod video_player;
#[allow(dead_code)]
pub mod video_dynamic_range;
#[allow(dead_code)]
pub mod waveform;

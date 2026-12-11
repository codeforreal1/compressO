//! Temporary Stage B2 stub for `ImageCompressor` (replaced by the real 2,556-line
//! `src-tauri/src/core/image.rs` in Stage B3).

use std::process::Command;

use super::domain::{ImageCompressionConfig, ImageCompressionResult};
use super::host::AppHandle;

pub struct ImageCompressor;

impl ImageCompressor {
    pub fn new(_app: &AppHandle) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn new_plain() -> Result<Self, String> {
        Ok(Self)
    }

    pub fn with_owner_window_opt(self, _owner: Option<&str>) -> Self {
        self
    }

    pub fn get_gifski_command(&self) -> Result<Command, String> {
        super::tool_bundle::command_plain("gifski")
    }

    pub async fn compress_image(
        &self,
        _config: &ImageCompressionConfig,
        _cancel_ids: Option<Vec<String>>,
    ) -> Result<ImageCompressionResult, String> {
        Err("ImageCompressor lands in Stage B3".to_string())
    }
}

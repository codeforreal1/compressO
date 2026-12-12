// FFI to the Swift library in `swift-library/` (compiled & linked by `build.rs`).
// Only the image dynamic-range functions are bridged (the tray popover and
// login-item Swift is Tauri-UI-specific and intentionally not ported).

// `swift-bridge` resolves `std::ffi::c_void` through `super::`
use std;

#[swift_bridge::bridge]
pub mod ffi {
    extern "Swift" {
        fn imageDynamicRangeInfo(path: String) -> String;
        fn processImageDynamicRange(
            inputPath: String,
            outputPath: String,
            mode: String,
            intensity: f32,
            stripMetadata: bool,
            sdrOutputPath: String,
        ) -> String;
        fn encodeHdrJpeg(
            basePath: String,
            hdrPath: String,
            outputPath: String,
            quality: u8,
            stripMetadata: bool,
        ) -> String;
    }
}

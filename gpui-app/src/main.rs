#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

//! CompressO GPUI application entry point.
//!
//! The production app (`app::run`) is the only entry point; the legacy
//! spike shell was removed once parity landed. The dev component
//! gallery is behind the `gallery` cargo feature and never ships in
//! production builds:
//! `cargo run --features gallery -- --gallery [component] [--theme light|dark]`.

#[cfg(feature = "gallery")]
mod gallery;
mod app;
mod bridge;
#[cfg(target_os = "macos")]
mod macos;
pub mod core;
mod i18n;
pub mod sys;
mod theme;
mod ui_scale;
mod ui;
pub mod utils;

fn main() {
    // A tracing child must never initialize GPUI or forward a second launch.
    if let Some(result) = core::image::run_svg_worker() {
        if let Err(err) = result {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    #[cfg(feature = "gallery")]
    {
        if let Some(opts) = gallery::parse_args() {
            gallery::run(opts);
            return;
        }
    }
    app::run();
}

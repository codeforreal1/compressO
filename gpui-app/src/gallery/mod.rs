//! Dev-only Component Parity Gallery:
//! `--gallery <component> [--theme light|dark] [--accent R,G,B] [--snapshot out.png]`
//!
//! Renders the exact same layout, spacing, labels, and variants as the React
//! reference gallery (`src/dev/ButtonGallery.tsx`) for pixel-accurate Before/After diffs.
//! When `--snapshot <path>` is passed, captures directly from Metal via
//! `Window::render_to_image()` and exits cleanly.

pub mod button;

use std::path::PathBuf;

use gpui_kit::component::{Root, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{point, px, size, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions};

use crate::ui::tokens::DEFAULT_PRIMARY_RGB;
use crate::ui::{CompressoAssets, UiAccent};

#[derive(Debug, Clone)]
pub struct GalleryOpts {
    pub component: String,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub snapshot: Option<PathBuf>,
}

/// Parse `--gallery <name> [--theme light|dark] [--accent R,G,B] [--snapshot path]` from args.
pub fn parse_args() -> Option<GalleryOpts> {
    let args: Vec<String> = std::env::args().collect();
    let idx = args.iter().position(|a| a == "--gallery")?;
    let component = args
        .get(idx + 1)
        .cloned()
        .unwrap_or_else(|| "button".to_string());
    let mut dark = true;
    let mut accent = DEFAULT_PRIMARY_RGB;
    let mut snapshot = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--theme" {
            if let Some(t) = args.get(i + 1) {
                dark = t != "light";
            }
            i += 2;
            continue;
        }
        if args[i] == "--accent" {
            if let Some(raw) = args.get(i + 1) {
                let parts: Vec<u8> = raw
                    .split(|c| c == ',' || c == ' ')
                    .filter_map(|s| s.trim().parse::<u8>().ok())
                    .collect();
                if parts.len() == 3 {
                    accent = (parts[0], parts[1], parts[2]);
                }
            }
            i += 2;
            continue;
        }
        if args[i] == "--snapshot" {
            if let Some(p) = args.get(i + 1) {
                snapshot = Some(PathBuf::from(p));
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    Some(GalleryOpts {
        component,
        dark,
        accent,
        snapshot,
    })
}

/// Launch the standalone GPUI Component Parity Gallery window.
pub fn run(opts: GalleryOpts) {
    gpui_kit::application()
        .with_assets(CompressoAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::ui::fonts::register(cx);
            UiAccent::set(cx, opts.accent);
            crate::theme::apply_mode(
                cx,
                if opts.dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
            );

            let title = format!(
                "CompressO Gallery — {} ({})",
                opts.component,
                if opts.dark { "dark" } else { "light" }
            );
            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(120.0), px(80.0)),
                    size(px(880.0), px(680.0)),
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let initial_dark = opts.dark;
            let initial_accent = opts.accent;
            let snapshot_path = opts.snapshot.clone();
            cx.activate(true);
            gpui_kit::open_window(window_options, cx, move |window, cx| {
                let view = cx.new(|_cx| {
                    button::ButtonGalleryView::new(initial_dark, initial_accent, snapshot_path)
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

//! Embedded Poppins font registration (Regular, Medium, SemiBold, Bold, Italic).
//!
//! All TTFs are bundled directly into the binary so CompressO stays 100% offline
//! and renders true font weights cleanly across macOS, Linux, and Windows.

use std::borrow::Cow;

static POPPINS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/poppins/Poppins-Regular.ttf");
static POPPINS_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/poppins/Poppins-Medium.ttf");
static POPPINS_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/poppins/Poppins-SemiBold.ttf");
static POPPINS_BOLD: &[u8] = include_bytes!("../../assets/fonts/poppins/Poppins-Bold.ttf");
static POPPINS_ITALIC: &[u8] = include_bytes!("../../assets/fonts/poppins/Poppins-Italic.ttf");

/// Register all bundled Poppins weights with GPUI's text system.
/// Call once during `application().run(|cx| { ... })` before opening windows.
pub fn register(cx: &gpui_kit::App) {
    let fonts = vec![
        Cow::Borrowed(POPPINS_REGULAR),
        Cow::Borrowed(POPPINS_MEDIUM),
        Cow::Borrowed(POPPINS_SEMIBOLD),
        Cow::Borrowed(POPPINS_BOLD),
        Cow::Borrowed(POPPINS_ITALIC),
    ];
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        eprintln!("ui::fonts: failed to register Poppins TTFs: {err:?}");
    }
}

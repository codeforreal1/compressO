//! Keeps a webview's timers running while its window is hidden, minimized, or occluded.
//!
//! Each platform's webview exposes this differently, or not at all: macOS has WKWebView's
//! `backgroundThrottling` policy; Windows' WebView2 is Chromium and takes browser flags; Linux's
//! WebKitGTK has no equivalent setting.

use tauri::{utils::config::BackgroundThrottlingPolicy, Manager, Runtime, WebviewWindowBuilder};

/// WebView2 has no background throttling setting, but it is Chromium, so these flags stop it from
/// slowing timers & renderers in hidden, minimized, or occluded windows.
///
/// Passing custom arguments replaces wry's default WebView2 arguments, so they are repeated here.
/// Ignored outside Windows.
const UNTHROTTLED_BROWSER_ARGS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,",
    "CalculateNativeWinOcclusion,IntensiveWakeUpThrottling ",
    "--disable-background-timer-throttling ",
    "--disable-renderer-backgrounding ",
    "--disable-backgrounding-occluded-windows",
);

/// Keeps this window's webview at full speed while its window is in the background.
///
/// `background_throttling` only applies to WKWebView (macOS 14+/iOS 17+), so Windows' WebView2 gets
/// the Chromium flags above. Linux's WebKitGTK has no public way to opt out: once its window is
/// hidden or minimized, the page's timers align to 1 Hz (compression runs in Rust, so it is not
/// slowed down there).
pub fn disable_background_throttling<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        .additional_browser_args(UNTHROTTLED_BROWSER_ARGS)
}

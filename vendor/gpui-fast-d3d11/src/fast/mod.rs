// Modified by CompressO for GPU backdrop blur. See vendor/README.md.
// Modified by Longbridge for gpui-fast.
//! Everything gpui-fast adds to the D3D11 renderer lives under this module.
//!
//! zed-industries/zed#67885 moved the renderer out of `gpui_windows` into this
//! crate, so the renderer-side half of gpui-fast's Windows code moved with it.
//! As in `gpui_windows::fast`, upstream files only call into this module; the
//! window-side half stays in `gpui_windows::fast` and reaches this one through
//! the `pub` items re-exported from [`crate::fast`].

mod backdrop_pass;
pub mod composition;
pub(crate) mod composition_scene;
pub mod device_recovery;
pub(crate) mod draw_state;
pub(crate) mod dynamic_textures;
pub(crate) mod frame;
pub(crate) mod globals;
pub(crate) mod layers;
pub(crate) mod occlusion;
pub(crate) mod opaque_tiles;
pub(crate) mod partial;
pub mod popup_surface;
pub(crate) mod rounded_clip;

/// The D3D11 device of a session, for the window side's device-removal wake
/// (`gpui_windows::fast::frame_schedule`).
pub fn device(session: &crate::D3D11Session) -> windows::Win32::Graphics::Direct3D11::ID3D11Device {
    session.devices.device.clone()
}

/// Releases the renderer's cached layer tiles, e.g. when the window's scale factor changes.
pub fn release_tiles(renderer: &mut crate::D3D11Renderer) {
    layers::release_tiles(renderer);
}

/// Whether the renderer presents through DirectComposition, which popup surfaces need.
pub fn composes(renderer: &crate::D3D11Renderer) -> bool {
    renderer.direct_composition.is_some()
}

/// The present trace `gpui_windows`' native tests install; `None` outside of them.
static PRESENT_HOOK: std::sync::OnceLock<fn(windows::Win32::Foundation::HWND, bool, i32)> =
    std::sync::OnceLock::new();

/// Installs the present trace of `gpui_windows`' native tests.
#[doc(hidden)]
pub fn set_present_hook(hook: fn(windows::Win32::Foundation::HWND, bool, i32)) {
    PRESENT_HOOK.get_or_init(|| hook);
}

/// Forwarded to by `D3D11Renderer::present` with the result of `Present`.
pub(crate) fn on_present(
    hwnd: windows::Win32::Foundation::HWND,
    direct_composition: bool,
    status: i32,
) {
    if let Some(hook) = PRESENT_HOOK.get() {
        hook(hwnd, direct_composition, status);
    }
}

/// The device-removal trace `gpui_windows`' native tests install.
static DEVICE_REMOVED_HOOK: std::sync::OnceLock<fn(i32)> = std::sync::OnceLock::new();

/// Installs the device-removal trace of `gpui_windows`' native tests.
#[doc(hidden)]
pub fn set_device_removed_hook(hook: fn(i32)) {
    DEVICE_REMOVED_HOOK.get_or_init(|| hook);
}

/// Forwarded to by `D3D11Session::device_monitor` with `GetDeviceRemovedReason`'s status.
pub(crate) fn on_device_removed(status: i32) {
    if let Some(hook) = DEVICE_REMOVED_HOOK.get() {
        hook(status);
    }
}

/// Lets the dynamic texture backend drop its device when the platform goes
/// headless (`fast::dynamic_textures::release_device`).
pub fn release_dynamic_texture_device() {
    dynamic_textures::release_device();
}

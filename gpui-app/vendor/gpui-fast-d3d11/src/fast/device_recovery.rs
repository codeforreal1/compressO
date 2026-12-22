// Modified by Longbridge for gpui-fast.
//! Keeps a window alive when its renderer fails to resize or to recover from a lost device.
//!
//! Upstream treats any failed resize as a lost device, and panics when a window's renderer
//! cannot be rebuilt on the devices the session recreated. Both crash in the field:
//!
//! - a resize that runs out of memory (`E_OUTOFMEMORY`) on a healthy device invalidates the
//!   devices, and the rebuild then allocates the same size and fails the same way;
//! - after a GPU reset (`DXGI_ERROR_DEVICE_RESET`), the renderer's retries all reuse the one set
//!   of devices the session recreated, which a driver still recovering may lose again.
//!
//! So a resize is retried at the next frame unless the device is lost, a failed rebuild asks the
//! session's device monitor for new devices a few times before giving up, and a renderer left
//! without its devices or render target skips drawing instead of unwrapping them.
//!
//! The window side (frame requests, the `WM_GPUI_GPU_DEVICE_LOST` handler) lives in
//! `gpui_windows::fast::device_recovery`.

use std::sync::atomic::Ordering;

use anyhow::Error;
use gpui::{DevicePixels, Size};

use crate::{D3D11Renderer, D3D11Session};

/// How many times in a row a window asks for new devices before it gives up.
const MAX_FAILED_RECOVERIES: u32 = 5;

#[derive(Default)]
pub struct RecoveryState {
    /// Rebuilds that failed since the window last recovered.
    failed_recoveries: u32,
    /// The size a failed resize left the renderer without buffers for.
    pending_resize: Option<Size<DevicePixels>>,
}

impl RecoveryState {
    fn recovered(&mut self) {
        self.failed_recoveries = 0;
        self.pending_resize = None;
    }

    /// Counts a failed rebuild; `false` once the window has used up its attempts.
    fn failed(&mut self) -> bool {
        self.failed_recoveries += 1;
        self.failed_recoveries < MAX_FAILED_RECOVERIES
    }
}

/// Forwarded to by `D3D11Renderer::resize`: invalidates the devices only when the resize
/// failed because the device is lost, and otherwise keeps the size to retry at the next frame.
pub(crate) fn resize(renderer: &mut D3D11Renderer, size: Size<DevicePixels>) {
    if renderer.fast_recovery.pending_resize.is_some() {
        // `try_resize` skips the size it already holds, and it records the size before resizing.
        renderer.width = 0;
    }
    let Err(error) = renderer.try_resize(size) else {
        renderer.fast_recovery.pending_resize = None;
        return;
    };
    if is_device_lost(renderer) {
        log::error!("Failed to resize renderer, invalidating devices: {error:#}");
        renderer.fast_recovery.pending_resize = None;
        renderer.invalidate_devices.store(true, Ordering::Release);
    } else {
        log::error!(
            "Failed to resize renderer to {}x{}, retrying at the next frame: {error:#}",
            size.width.0,
            size.height.0
        );
        renderer.fast_recovery.pending_resize = Some(size);
    }
}

/// Whether a failed resize is waiting to be retried at the next frame.
pub fn pending_resize(renderer: &D3D11Renderer) -> bool {
    renderer.fast_recovery.pending_resize.is_some()
}

/// Retries a resize that failed; called before drawing a frame.
pub fn retry_resize(renderer: &mut D3D11Renderer) {
    if let Some(size) = renderer.fast_recovery.pending_resize {
        resize(renderer, size);
    }
}

/// Rebuilds the renderer on the session's new devices, and returns whether it can draw again.
/// A failed rebuild asks the device monitor for new devices again, up to
/// `MAX_FAILED_RECOVERIES` times in a row, and then panics.
pub fn recover(session: &D3D11Session, renderer: &mut D3D11Renderer) -> bool {
    let Err(error) = session.recover_renderer(renderer) else {
        renderer.fast_recovery.recovered();
        return true;
    };
    let device_lost = unsafe { session.devices.device.GetDeviceRemovedReason() }.err();
    let retry = renderer.fast_recovery.failed();
    log::error!(
        "Failed to recover renderer from lost device (attempt {} of {MAX_FAILED_RECOVERIES}), \
         new device lost: {device_lost:?}: {error:#}",
        renderer.fast_recovery.failed_recoveries,
    );
    if !retry {
        recovery_failed(error);
    }
    renderer.invalidate_devices.store(true, Ordering::Release);
    false
}

/// Whether the renderer has the devices and the render target a frame draws with: a failed
/// rebuild or resize leaves it without them until it recovers.
pub fn can_draw(renderer: &D3D11Renderer) -> bool {
    renderer.devices.is_some()
        && renderer
            .resources
            .as_ref()
            .is_some_and(|resources| resources.render_target_view.is_some())
}

/// Panics with the whole chain of `error`, which names the step that failed and its `HRESULT`.
pub fn recovery_failed(error: Error) -> ! {
    panic!("Device lost: {error:#}");
}

fn is_device_lost(renderer: &D3D11Renderer) -> bool {
    renderer
        .devices
        .as_ref()
        .is_none_or(|devices| unsafe { devices.device.GetDeviceRemovedReason() }.is_err())
}

#[cfg(test)]
mod tests {
    use super::{MAX_FAILED_RECOVERIES, RecoveryState};

    #[test]
    fn a_window_gives_up_after_its_failed_recoveries() {
        let mut state = RecoveryState::default();
        for _ in 1..MAX_FAILED_RECOVERIES {
            assert!(state.failed());
        }
        assert!(!state.failed());
    }

    #[test]
    fn recovering_resets_the_attempts() {
        let mut state = RecoveryState::default();
        for _ in 1..MAX_FAILED_RECOVERIES {
            assert!(state.failed());
        }
        state.recovered();
        assert!(state.failed());
    }
}

// Modified by Longbridge for gpui-fast.
//! The global constant buffer written only when it changes.
//!
//! Upstream maps the global parameters buffer with `D3D11_MAP_WRITE_DISCARD`
//! at the start of every frame, which makes the driver rename the buffer and
//! copy the parameters, yet they only change with the viewport size. A dynamic
//! buffer keeps its contents until it is mapped again, so a frame whose
//! parameters are the ones already in the buffer skips the map.
//!
//! What the buffer holds is kept with the buffer ([`UploadedGlobals`] in
//! `DirectXGlobalElements`), not with a frame's state: the renderer draws
//! more than one target through the same buffer — the window, the other
//! GPUI surfaces of window composition, and popups shown beyond the window,
//! each with a frame state of its own and a viewport of its own size — and
//! the buffer holds what the last of them wrote.

use std::cell::Cell;

use anyhow::{Context as _, Result};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, ID3D11DeviceContext,
};

use crate::directx_renderer::{DirectXGlobalElements, GlobalParams};

const SIZE: usize = size_of::<GlobalParams>();

/// The bytes last written to the global params buffer it is kept with.
/// Recovering from a lost device makes a new buffer, and with it a new
/// `DirectXGlobalElements` holding none.
#[derive(Default)]
pub(crate) struct UploadedGlobals(Cell<Option<[u8; SIZE]>>);

/// Forwarded to by `DirectXRenderer::pre_draw` in place of its globals write.
pub(crate) fn write_globals(
    globals: &DirectXGlobalElements,
    device_context: &ID3D11DeviceContext,
    [params]: &[GlobalParams; 1],
) -> Result<()> {
    let buffer = globals
        .global_params_buffer
        .as_ref()
        .context("global params buffer missing")?;
    // SAFETY: `GlobalParams` is `repr(C)` and made of 4-byte scalars with its
    // padding spelled out as fields, so all of its bytes are initialized.
    let bytes: [u8; SIZE] = unsafe { std::mem::transmute_copy::<GlobalParams, [u8; SIZE]>(params) };
    let uploaded = &globals.fast_uploaded.0;
    if uploaded.get() == Some(bytes) {
        return Ok(());
    }
    uploaded.set(None);
    unsafe {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        device_context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.pData as *mut u8, SIZE);
        device_context.Unmap(buffer, 0);
    }
    uploaded.set(Some(bytes));
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::{Context as _, Result};
    use windows::Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{
                D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_USAGE_STAGING,
                D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
            },
        },
    };

    use super::{SIZE, write_globals};
    use crate::directx_renderer::{DirectXGlobalElements, GlobalParams};

    fn create_device() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
        [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
            .into_iter()
            .find_map(|driver_type| {
                let mut device = None;
                let mut context = None;
                unsafe {
                    D3D11CreateDevice(
                        None,
                        driver_type,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )
                }
                .ok()?;
                Some((device?, context?))
            })
    }

    fn params(width: f32, height: f32) -> GlobalParams {
        let viewport = windows::Win32::Graphics::Direct3D11::D3D11_VIEWPORT {
            Width: width,
            Height: height,
            MaxDepth: 1.,
            ..Default::default()
        };
        crate::fast::frame::scene_globals(&viewport, false)
    }

    /// The viewport size the global params buffer holds.
    fn read_viewport(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        globals: &DirectXGlobalElements,
    ) -> Result<[f32; 2]> {
        let buffer = globals.global_params_buffer.as_ref().context("buffer")?;
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: SIZE as u32,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut staging: Option<ID3D11Buffer> = None;
        unsafe { device.CreateBuffer(&desc, None, Some(&mut staging))? };
        let staging = staging.context("staging buffer")?;
        unsafe {
            context.CopyResource(&staging, buffer);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let params = std::ptr::read_unaligned(mapped.pData as *const GlobalParams);
            context.Unmap(&staging, 0);
            Ok(params.viewport_size)
        }
    }

    /// The window and a popup take turns drawing through the one buffer:
    /// each draw finds its own viewport size there, though its parameters
    /// are the ones it wrote on its last draw.
    #[test]
    fn surfaces_drawn_in_turn_each_find_their_own_viewport() -> Result<()> {
        let Some((device, context)) = create_device() else {
            eprintln!("no Direct3D device; skipped");
            return Ok(());
        };
        let globals = DirectXGlobalElements::new(&device)?;
        for _ in 0..2 {
            write_globals(&globals, &context, &[params(545., 274.)])?;
            assert_eq!(read_viewport(&device, &context, &globals)?, [545., 274.]);
            write_globals(&globals, &context, &[params(423., 576.)])?;
            assert_eq!(read_viewport(&device, &context, &globals)?, [423., 576.]);
        }
        Ok(())
    }
}

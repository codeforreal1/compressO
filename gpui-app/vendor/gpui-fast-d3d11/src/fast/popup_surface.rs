// Modified by Longbridge for gpui-fast.
//! What a popup's window shows: a swap chain of its own on a DirectComposition
//! target of its window, drawn with its owner's renderer.
//!
//! The renderer draws the popup's scene the way window composition draws a
//! surface other than the window's (`fast::composition`): it is lent the
//! popup's render target for the draw. A popup also differs in size from
//! the window, so it lends its depth buffer and viewport too, and its own
//! frame state, whose tile cache and buffers then follow the popup's scene
//! rather than alternating with the window's. The global params buffer is
//! not lent: the window and every popup write the same one, and what it
//! holds is kept with it (`fast::globals`), so each draw writes its own
//! viewport size whenever another surface wrote last.

#[cfg(feature = "native-popup-blur")]
#[path = "popup_effect.rs"]
mod popup_effect;

use std::mem;

use anyhow::{Context as _, Result};
use gpui::{Scene, WindowBackgroundAppearance};
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct3D11::{
            D3D11_VIEWPORT, ID3D11DepthStencilView, ID3D11Device, ID3D11RenderTargetView,
            ID3D11Texture2D,
        },
        DirectComposition::{IDCompositionDevice, IDCompositionTarget, IDCompositionVisual},
        Dxgi::{DXGI_PRESENT, DXGI_SWAP_CHAIN_FLAG, IDXGISwapChain1},
    },
};

use crate::{
    D3D11Renderer as DirectXRenderer,
    directx_renderer::{
        BUFFER_COUNT, RENDER_TARGET_FORMAT, create_depth_stencil_texture_and_view,
        create_render_target_and_its_view, create_swap_chain_for_composition,
    },
    fast::frame::FrameState,
};

/// A popup window's swap chain and what drawing into it takes.
pub struct Surface {
    /// The devices it was made on: once the renderer's differ (a lost
    /// device was replaced), it is made again.
    device: ID3D11Device,
    comp_device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    render_target: Option<ID3D11Texture2D>,
    render_target_view: Option<ID3D11RenderTargetView>,
    depth_stencil_texture: Option<ID3D11Texture2D>,
    depth_stencil_view: Option<ID3D11DepthStencilView>,
    viewport: D3D11_VIEWPORT,
    frame: FrameState,
    width: u32,
    height: u32,
    /// The visual tree changed and is not committed yet.
    uncommitted: bool,
    #[cfg(feature = "native-popup-blur")]
    material: Option<std::rc::Rc<popup_effect::Material>>,
}

/// Draws `scene` into the surface of popup window `hwnd`, `width` by
/// `height` device pixels, making or remaking it first if needed, and
/// presents it. Returns whether it drew: not while the renderer cannot.
pub fn draw(
    renderer: &mut DirectXRenderer,
    slot: &mut Option<Surface>,
    hwnd: HWND,
    width: u32,
    height: u32,
    scene: &Scene,
) -> Result<bool> {
    if renderer.skip_draws || !crate::fast::device_recovery::can_draw(renderer) {
        return Ok(false);
    }
    let comp_device = renderer
        .direct_composition
        .as_ref()
        .context("DirectComposition is disabled")?
        .comp_device
        .clone();
    let devices = renderer.devices.as_ref().context("devices missing")?;
    if slot.as_ref().is_some_and(|surface| {
        surface.device != devices.device || surface.comp_device != comp_device
    }) {
        // Its window's target goes first: a window takes one target.
        *slot = None;
    }
    let surface = match slot {
        Some(surface) => surface,
        None => slot.insert(Surface::new(renderer, &comp_device, hwnd, width, height)?),
    };
    surface.resize(renderer, width, height)?;

    lend(renderer, surface)?;
    #[cfg(feature = "native-popup-blur")]
    {
        renderer.native_popup = popup_effect::update(hwnd, scene, &mut surface.material);
    }
    let drawn = renderer.render(scene, WindowBackgroundAppearance::Transparent);
    #[cfg(feature = "native-popup-blur")]
    {
        renderer.native_popup = false;
    }
    lend(renderer, surface)?;
    drawn?;
    unsafe { surface.swap_chain.Present(0, DXGI_PRESENT(0)) }
        .ok()
        .context("presenting a popup's swap chain")?;
    if mem::take(&mut surface.uncommitted) {
        unsafe { comp_device.Commit() }.context("committing a popup's visual")?;
    }
    Ok(true)
}

/// Exchanges what the renderer draws into with what `surface` does.
fn lend(renderer: &mut DirectXRenderer, surface: &mut Surface) -> Result<()> {
    let resources = renderer.resources.as_mut().context("resources missing")?;
    mem::swap(
        &mut resources.render_target_view,
        &mut surface.render_target_view,
    );
    mem::swap(
        &mut resources.depth_stencil_view,
        &mut surface.depth_stencil_view,
    );
    mem::swap(&mut resources.viewport, &mut surface.viewport);
    mem::swap(&mut renderer.fast_frame, &mut surface.frame);
    Ok(())
}

impl Surface {
    fn new(
        renderer: &DirectXRenderer,
        comp_device: &IDCompositionDevice,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let devices = renderer.devices.as_ref().context("devices missing")?;
        let swap_chain = create_swap_chain_for_composition(
            &devices.dxgi_factory,
            &devices.device,
            width,
            height,
        )?;
        let target = unsafe { comp_device.CreateTargetForHwnd(hwnd, false) }
            .context("making a popup's composition target")?;
        let visual = unsafe { comp_device.CreateVisual() }?;
        unsafe {
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
        }
        let mut surface = Surface {
            device: devices.device.clone(),
            comp_device: comp_device.clone(),
            _target: target,
            _visual: visual,
            swap_chain,
            render_target: None,
            render_target_view: None,
            depth_stencil_texture: None,
            depth_stencil_view: None,
            viewport: D3D11_VIEWPORT::default(),
            frame: FrameState::for_adapter(&renderer.atlas, &devices.adapter),
            width,
            height,
            uncommitted: true,
            #[cfg(feature = "native-popup-blur")]
            material: None,
        };
        surface.make_views(&devices.device)?;
        Ok(surface)
    }

    /// Gives the swap chain `width` by `height` buffers, if it has others.
    fn resize(&mut self, renderer: &DirectXRenderer, width: u32, height: u32) -> Result<()> {
        if self.width == width && self.height == height {
            return Ok(());
        }
        let device = &renderer.devices.as_ref().context("devices missing")?.device;
        self.render_target_view = None;
        self.render_target = None;
        self.depth_stencil_view = None;
        self.depth_stencil_texture = None;
        unsafe {
            self.swap_chain.ResizeBuffers(
                BUFFER_COUNT as u32,
                width,
                height,
                RENDER_TARGET_FORMAT,
                DXGI_SWAP_CHAIN_FLAG(0),
            )
        }
        .context("resizing a popup's swap chain")?;
        self.width = width;
        self.height = height;
        self.make_views(device)
    }

    fn make_views(&mut self, device: &ID3D11Device) -> Result<()> {
        let (render_target, render_target_view) =
            create_render_target_and_its_view(&self.swap_chain, device)?;
        let (depth_stencil_texture, depth_stencil_view) =
            create_depth_stencil_texture_and_view(device, self.width, self.height)?;
        self.render_target = Some(render_target);
        self.render_target_view = render_target_view;
        self.depth_stencil_texture = Some(depth_stencil_texture);
        self.depth_stencil_view = depth_stencil_view;
        self.viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: self.width as f32,
            Height: self.height as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        Ok(())
    }
}

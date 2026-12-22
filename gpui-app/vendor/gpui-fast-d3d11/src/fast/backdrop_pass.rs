//! CompressO: copy only the background under a backdrop quad. The SRV never
//! aliases a render target and is unbound before we reuse the scratch texture.
use super::frame::Target;
use crate::backdrop::region;
use windows::{Win32::Graphics::Direct3D11::*, core::Interface};

pub(crate) struct Scratch {
    desc: D3D11_TEXTURE2D_DESC,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

pub(crate) fn capture(
    target: &Target,
    quad: &gpui::Quad,
    cache: &mut Option<Scratch>,
) -> Option<()> {
    let context = target.device_context;
    let device = target.device;
    let mut views = [None];
    let mut depth = None;
    // SAFETY: query one live render target, and retain it until it is rebound.
    let src: ID3D11Texture2D = unsafe {
        context.OMGetRenderTargets(Some(&mut views), Some(&mut depth));
        views[0].as_ref()?.GetResource().ok()?.cast().ok()?
    };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { src.GetDesc(&mut desc) };
    if desc.SampleDesc.Count != 1 || desc.ArraySize != 1 {
        return None;
    }
    let [x, y, w, h] = region(quad, desc.Width, desc.Height)?;
    if cache
        .as_ref()
        .is_none_or(|s| s.desc.Width != w || s.desc.Height != h || s.desc.Format != desc.Format)
    {
        // SAFETY: valid single-sample 2D crop with the source's format.
        unsafe {
            let support = device.CheckFormatSupport(desc.Format).ok()?;
            if support & D3D11_FORMAT_SUPPORT_MIP_AUTOGEN.0 as u32 == 0 {
                return None;
            }
            desc.Width = w;
            desc.Height = h;
            desc.MipLevels = (1 + w.max(h).ilog2()).min(8);
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.CPUAccessFlags = 0;
            desc.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32;
            let mut texture = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .ok()?;
            let texture = texture?;
            let mut view = None;
            device
                .CreateShaderResourceView(&texture, None, Some(&mut view))
                .ok()?;
            *cache = Some(Scratch {
                desc,
                texture,
                view: view?,
            });
        }
    }
    let dst = cache.as_ref()?;
    let rect = D3D11_BOX {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
        front: 0,
        back: 1,
    };
    // SAFETY: same format, non-overlapping subresources, exact in-bounds crop.
    // Restore the render and depth targets before drawing the frosted surface.
    unsafe {
        context.OMSetRenderTargets(None, None);
        context.CopySubresourceRegion(&dst.texture, 0, 0, 0, 0, &src, 0, Some(&rect));
        context.GenerateMips(&dst.view);
        context.OMSetRenderTargets(Some(&views), depth.as_ref());
        context.PSSetSamplers(2, Some(std::slice::from_ref(&target.globals.sampler)));
        context.PSSetShaderResources(14, Some(&[Some(dst.view.clone())]));
    }
    Some(())
}

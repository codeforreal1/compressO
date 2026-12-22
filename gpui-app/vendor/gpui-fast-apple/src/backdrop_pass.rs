//! CompressO: snapshot a padded crop, downsample on the GPU, then resume
//! painting with the original depth, viewport and rounded clip stack.
use super::*;
use objc2_metal::{MTLBlitCommandEncoder, MTLOrigin, MTLSize};

pub(crate) struct Pass<'a> {
    pub preserve: bool,
    pub encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    pub command_buffer: &'a ProtocolObject<dyn MTLCommandBuffer>,
    pub texture: &'a ProtocolObject<dyn MTLTexture>,
    pub depth: &'a ProtocolObject<dyn MTLTexture>,
}

impl MetalRenderer {
    pub(super) fn sample_backdrop(
        &mut self,
        pass: &mut Pass,
        q: &gpui::Quad,
        size: Size<DevicePixels>,
        scale: f32,
        viewport: MTLViewport,
        clips: &[crate::fast::rounded_clip::Clip],
    ) -> Result<()> {
        let src = pass.texture;
        let Some([x, y, w, h]) = backdrop::region(q, src.width() as u32, src.height() as u32)
        else {
            return Ok(());
        };
        let (w, h) = (w as usize, h as usize);
        if self.backdrop.as_ref().is_none_or(|t| {
            t.width() != w || t.height() != h || t.pixelFormat() != src.pixelFormat()
        }) {
            let desc = MTLTextureDescriptor::new();
            // SAFETY: region is clamped to the source target dimensions.
            unsafe {
                desc.setWidth(w);
                desc.setHeight(h);
                desc.setMipmapLevelCount((w.max(h).ilog2() as usize + 1).min(8));
            }
            desc.setPixelFormat(src.pixelFormat());
            desc.setStorageMode(MTLStorageMode::Private);
            desc.setUsage(MTLTextureUsage::ShaderRead);
            self.backdrop = self.device.newTextureWithDescriptor(&desc);
        }
        let Some(dst) = &self.backdrop else {
            self.backdrop_failed.store(true, Ordering::Relaxed);
            return Ok(());
        };
        self.sampled_backdrop = true;
        pass.encoder.endEncoding();
        let blit = pass.command_buffer.blitCommandEncoder();
        if let Some(blit) = &blit {
            // SAFETY: matching formats, one slice, bounded source, destination exactly w by h.
            unsafe {
                blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    src,0,0,MTLOrigin{x:x as usize,y:y as usize,z:0},MTLSize{width:w,height:h,depth:1},
                    dst,0,0,MTLOrigin{x:0,y:0,z:0});
            }
            blit.generateMipmapsForTexture(dst);
            blit.endEncoding();
        }
        let enc = new_command_encoder_for_texture(
            pass.command_buffer,
            src,
            pass.depth,
            size,
            MTLClearColor {
                red: 0.,
                green: 0.,
                blue: 0.,
                alpha: 0.,
            },
            true,
            true,
        )?;
        enc.setViewport(viewport);
        enc.setDepthStencilState(Some(&self.depth_test_state));
        // SAFETY: Metal copies the same global values as at the start of the frame.
        unsafe {
            enc.setVertexBytes_length_atIndex(
                ptr::NonNull::from(&size).cast(),
                mem::size_of_val(&size),
                GlobalInputIndex::ViewportSize as usize,
            );
            enc.setVertexBytes_length_atIndex(
                ptr::NonNull::from(&scale).cast(),
                mem::size_of_val(&scale),
                GlobalInputIndex::DepthScale as usize,
            );
            if blit.is_some() {
                enc.setFragmentTexture_atIndex(Some(dst), 15);
            }
        }
        pass.encoder = enc;
        crate::fast::rounded_clip::bind(&pass.encoder, clips, &self.device)
    }
}

//! The speeding ticket photos: one small texture with a cell per speed trap, each drawn once by an extra scene pass from the trap's camera.

use crate::frame::DEPTH;
use crate::target::TextureTarget;
use ui::{photo_spot, PHOTOS, PHOTO_PX};

pub(crate) struct Sheet {
    target: TextureTarget,
    depth: wgpu::TextureView,
}

impl Sheet {
    pub(crate) fn new(device: &wgpu::Device) -> Sheet {
        let size = [0, 1].map(|k| (PHOTOS[k] as f32 * PHOTO_PX[k]) as u32);
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ticket photo depth"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Sheet { target: TextureTarget::new(device, (size[0], size[1])), depth: depth.create_view(&Default::default()) }
    }

    pub(crate) fn view(&self) -> &wgpu::TextureView {
        self.target.view()
    }

    pub(crate) fn pass<'a>(&'a self, enc: &'a mut wgpu::CommandEncoder, cell: usize) -> wgpu::RenderPass<'a> {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ticket photo"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.target.view(),
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        let ([x, y], [w, h]) = (photo_spot(cell), PHOTO_PX);
        pass.set_viewport(x, y, w, h, 0.0, 1.0);
        pass.set_scissor_rect(x as u32, y as u32, w as u32, h as u32);
        pass
    }
}

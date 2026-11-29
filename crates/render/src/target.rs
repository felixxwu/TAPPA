//! Offscreen colour textures a pass can draw into and later be sampled or read back: where the map and minimap get rendered.

use crate::probe::{read_back, staging};

pub struct TextureTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl TextureTarget {
    pub fn new(device: &wgpu::Device, size: (u32, u32)) -> TextureTarget {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::frame::COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        TextureTarget { texture, view }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// A colour-only pass that clears to `clear`, or keeps what is there when it is `None`.
    pub fn pass<'a>(&'a self, enc: &'a mut wgpu::CommandEncoder, clear: Option<wgpu::Color>) -> wgpu::RenderPass<'a> {
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("offscreen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }

    /// The texture as tightly packed RGBA8 rows, for tests and screenshots.
    pub async fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        let (w, h) = (self.texture.width() as usize, self.texture.height() as usize);
        let row = (w * 4).next_multiple_of(256);
        let buf = staging(device, (row * h) as u64);
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(h as u32) } },
            wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        let bytes = read_back(device, &buf).await;
        (0..h).flat_map(|y| bytes[y * row..y * row + w * 4].iter().copied()).collect()
    }
}

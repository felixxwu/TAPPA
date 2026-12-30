//! Draws the UI's quad list over the finished frame in one instanced draw: solid fills, glyphs from the font atlas, the minimap image, the car preview strip.

use ui::Quad;

pub struct UiPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    atlas_view: wgpu::TextureView,
    image_texture: wgpu::Texture,
    image: wgpu::TextureView,
    preview: wgpu::TextureView,
    photos: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    screen: wgpu::Buffer,
    instances: wgpu::Buffer,
    capacity: usize,
    count: u32,
}

impl UiPass {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, width: u32, height: u32, coverage: &[u8]) -> UiPass {
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui atlas"),
            size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &atlas, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            coverage,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width.max(1)), rows_per_image: Some(height.max(1)) },
            wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        );
        let screen = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui screen"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/ui.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let atlas_view = atlas.create_view(&Default::default());
        let image_texture = new_image(device, queue, 1, 1, &[0, 0, 0, 0]);
        let image = image_texture.create_view(&Default::default());
        let preview = new_image(device, queue, 1, 1, &[0, 0, 0, 0]).create_view(&Default::default());
        let photos = preview.clone();
        let bind_group = make_bind_group(device, &layout, &screen, &atlas_view, &image, &preview, &photos);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ui"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2, 4 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Quad>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attrs }],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let capacity = 1024;
        UiPass { pipeline, layout, atlas_view, image_texture, image, preview, photos, bind_group, screen, instances: instance_buffer(device, capacity), capacity, count: 0 }
    }

    pub fn set_image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32, rgba: &[u8]) {
        if width == 0 || height == 0 {
            return;
        }
        if (self.image_texture.width(), self.image_texture.height()) == (width, height) {
            write_image(queue, &self.image_texture, rgba);
            return;
        }
        self.image_texture = new_image(device, queue, width, height, rgba);
        self.image = self.image_texture.create_view(&Default::default());
        self.bind_group = make_bind_group(device, &self.layout, &self.screen, &self.atlas_view, &self.image, &self.preview, &self.photos);
    }

    pub fn set_preview(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) {
        self.preview = view.clone();
        self.bind_group = make_bind_group(device, &self.layout, &self.screen, &self.atlas_view, &self.image, &self.preview, &self.photos);
    }

    pub fn set_photos(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) {
        self.photos = view.clone();
        self.bind_group = make_bind_group(device, &self.layout, &self.screen, &self.atlas_view, &self.image, &self.preview, &self.photos);
    }

    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, quads: &[Quad], logical: [f32; 2]) {
        if quads.len() > self.capacity {
            self.capacity = quads.len().next_power_of_two();
            self.instances = instance_buffer(device, self.capacity);
        }
        queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[logical[0], logical[1], 0.0, 0.0]));
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(quads));
        self.count = quads.len() as u32;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..4, 0..self.count);
    }
}

fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui quads"),
        size: (capacity * std::mem::size_of::<Quad>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn new_image(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32, rgba: &[u8]) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui image"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_image(queue, &tex, rgba);
    tex
}

fn write_image(queue: &wgpu::Queue, tex: &wgpu::Texture, rgba: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(tex.width() * 4), rows_per_image: Some(tex.height()) },
        tex.size(),
    );
}

fn make_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, screen: &wgpu::Buffer, atlas: &wgpu::TextureView, image: &wgpu::TextureView, preview: &wgpu::TextureView, photos: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ui"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(atlas) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(image) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(preview) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(photos) },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_the_same_size_reuses_the_texture() {
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(crate::Gpu::new(false))) else { return };
        let mut pass = UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 1, 1, &[255]);
        pass.set_image(&gpu.device, &gpu.queue, 2, 2, &[10; 16]);
        let first = pass.image_texture.clone();
        pass.set_image(&gpu.device, &gpu.queue, 2, 2, &[20; 16]);
        assert_eq!(pass.image_texture, first);
        pass.set_image(&gpu.device, &gpu.queue, 3, 1, &[30; 12]);
        assert_ne!(pass.image_texture, first);
    }
}

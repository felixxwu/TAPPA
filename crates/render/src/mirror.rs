//! The rear-view mirror: a second scene pass from a rear-facing camera into its own target, composited as a top-centre inset.

use crate::frame::{COLOR, DEPTH};
use bytemuck::{cast_slice, Pod, Zeroable};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub width_frac: f32,
    pub aspect: f32,
    pub top_frac: f32,
    pub eye_height_m: f32,
    pub eye_back_m: f32,
    pub pitch_down_deg: f32,
    pub fov_deg: f32,
    pub away: f32,
}

impl Config {
    pub fn from_config(c: &config::Config) -> Config {
        let f = |k: &str| c.f64(k) as f32;
        Config {
            width_frac: f("mirror_width_frac"),
            aspect: f("mirror_aspect").max(0.01),
            top_frac: f("mirror_top_frac"),
            eye_height_m: f("mirror_eye_height_m"),
            eye_back_m: f("mirror_eye_back_m"),
            pitch_down_deg: f("mirror_pitch_down_deg"),
            fov_deg: f("mirror_fov_deg"),
            away: 0.0,
        }
    }

    pub fn rect(&self, size: [u32; 2]) -> [u32; 4] {
        inset(size, self.width_frac, self.aspect, self.top_frac)
    }
}

pub fn inset(size: [u32; 2], width_frac: f32, aspect: f32, top_frac: f32) -> [u32; 4] {
    ui::stretch::mirror_inset([size[0] as f32, size[1] as f32], width_frac, aspect, top_frac).map(|v| v as u32)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Quad {
    rect: [f32; 4],
    canvas: [f32; 4],
}

struct Target {
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    size: (u32, u32),
    _color: wgpu::Texture,
    _depth: wgpu::Texture,
}

impl Target {
    fn new(device: &wgpu::Device, (w, h): (u32, u32)) -> Target {
        let tex = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = tex("mirror color", COLOR, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = tex("mirror depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        Target { color_view, depth_view, size: (w.max(1), h.max(1)), _color: color, _depth: depth }
    }
}

pub struct Pass {
    target: Option<Target>,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    bind_group: Option<wgpu::BindGroup>,
    rect: [u32; 4],
}

impl Pass {
    pub fn new(device: &wgpu::Device) -> Pass {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mirror quad"),
            size: std::mem::size_of::<Quad>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mirror"),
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
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mirror"), source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/mirror.wgsl").into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mirror"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mirror"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        Pass { target: None, pipeline, layout, uniform, bind_group: None, rect: [0; 4] }
    }

    pub fn prepare(&mut self, device: &wgpu::Device, rect: [u32; 4]) {
        self.rect = rect;
        let size = (rect[2].max(1), rect[3].max(1));
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let target = Target::new(device, size);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mirror"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&target.color_view) },
            ],
        });
        self.target = Some(target);
        self.bind_group = Some(bind_group);
    }

    pub fn views(&self) -> Option<(&wgpu::TextureView, &wgpu::TextureView)> {
        self.target.as_ref().map(|t| (&t.color_view, &t.depth_view))
    }

    pub fn composite(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, target_size: [u32; 2], away: f32) {
        let Some(bind_group) = &self.bind_group else { return };
        let r = self.rect;
        let q = Quad { rect: [r[0] as f32, r[1] as f32 - away * (r[1] + r[3]) as f32, r[2] as f32, r[3] as f32], canvas: [target_size[0].max(1) as f32, target_size[1].max(1) as f32, 0.0, 0.0] };
        queue.write_buffer(&self.uniform, 0, cast_slice(&[q]));
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mirror inset"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..4, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inset_is_centred_at_the_top_and_keeps_its_aspect() {
        let r = inset([1000, 500], 0.4, 2.0, 0.05);
        assert_eq!(r, [300, 25, 400, 200]);
    }

    #[test]
    fn the_inset_never_falls_off_a_small_target() {
        for size in [[1, 1], [4, 2], [17, 5], [64, 64]] {
            let r = inset(size, 0.36, 3.0, 0.025);
            assert!(r[2] >= 1 && r[3] >= 1);
            assert!(r[0] + r[2] <= size[0] && r[1] + r[3] <= size[1], "{size:?} -> {r:?}");
        }
    }
}

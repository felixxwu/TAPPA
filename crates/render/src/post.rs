//! The PS1 post-process (colour grade, vignette, 5-bit ordered dither) and the stretch maths for the logical frame.

use crate::frame::COLOR;
use bytemuck::{cast_slice, Pod, Zeroable};

/// The colour grade; `Default` is GameConfig's authored look, which the app overwrites from `Config`.
#[derive(Clone, Copy, Debug)]
pub struct Grade {
    pub amount: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub shadow_tint: [f32; 3],
    pub highlight_tint: [f32; 3],
    pub vignette_strength: f32,
    pub vignette_radius: f32,
}

impl Default for Grade {
    fn default() -> Grade {
        Grade {
            amount: 0.6,
            saturation: 0.85,
            contrast: 1.1,
            shadow_tint: [0.75, 0.72, 0.66],
            highlight_tint: [1.0, 0.97, 0.9],
            vignette_strength: 0.6,
            vignette_radius: 0.6,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    a: [f32; 4],
    b: [f32; 4],
    shadow_tint: [f32; 4],
    highlight_tint: [f32; 4],
}

fn uniform(virtual_resolution: [f32; 2], g: &Grade) -> Uniform {
    let t = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
    Uniform {
        a: [virtual_resolution[0], virtual_resolution[1], g.amount, g.saturation],
        b: [g.contrast, g.vignette_strength, g.vignette_radius, 0.0],
        shadow_tint: t(g.shadow_tint),
        highlight_tint: t(g.highlight_tint),
    }
}

/// Godot's `DisplayStretch.logical_size`: the frame is `design_height` tall and as wide as the window's aspect allows once its width is divided by `stretch`.
pub fn logical_size(window: (u32, u32), stretch: f32, design_height: f32) -> (u32, u32) {
    let h = design_height.max(1.0);
    if window.1 == 0 {
        return (h as u32, h as u32);
    }
    let w = (h * window.0 as f32 / window.1 as f32 / stretch.max(0.01)).round();
    (w.max(1.0) as u32, h as u32)
}

fn scene_view(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

fn bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, uniform: &wgpu::Buffer, scene: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(scene) },
        ],
    })
}

/// The scene is drawn into `view()`; `run` grades and dithers it onto the final colour texture.
pub struct Post {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    scene: wgpu::TextureView,
}

impl Post {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32), virtual_resolution: [f32; 2], grade: &Grade) -> Post {
        let scene = scene_view(device, size);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, cast_slice(&[uniform(virtual_resolution, grade)]));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bind_group = bind_group(device, &layout, &buffer, &scene);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/ps1_post_process.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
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
        Post { pipeline, layout, bind_group, uniform: buffer, scene }
    }

    /// Gives the scene a new size, keeping the pipeline and grade.
    pub fn resize(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        self.scene = scene_view(device, size);
        self.bind_group = bind_group(device, &self.layout, &self.uniform, &self.scene);
    }

    pub fn set(&self, queue: &wgpu::Queue, virtual_resolution: [f32; 2], grade: &Grade) {
        queue.write_buffer(&self.uniform, 0, cast_slice(&[uniform(virtual_resolution, grade)]));
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.scene
    }

    pub fn run(&self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_narrows_the_logical_frame_by_the_factor() {
        assert_eq!(logical_size((1920, 1080), 1.15, 400.0), (618, 400));
        assert_eq!(logical_size((1920, 1080), 1.0, 400.0), (711, 400));
        assert_eq!(logical_size((100, 0), 1.15, 400.0), (400, 400));
        assert_eq!(logical_size((1, 1000), 1.15, 400.0).0, 1);
    }

    #[test]
    fn default_grade_is_the_authored_config() {
        let toml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/game.toml")).unwrap();
        let value = |key: &str| -> Vec<f32> {
            let line = toml.lines().find(|l| l.starts_with(&format!("{key} "))).unwrap();
            line.split_once('=').unwrap().1.trim().trim_matches(|c| c == '[' || c == ']').split(',').map(|v| v.trim().parse().unwrap()).collect()
        };
        let g = Grade::default();
        assert_eq!(value("grade_amount"), [g.amount]);
        assert_eq!(value("grade_saturation"), [g.saturation]);
        assert_eq!(value("grade_contrast"), [g.contrast]);
        assert_eq!(value("grade_shadow_tint")[..3], g.shadow_tint);
        assert_eq!(value("grade_highlight_tint")[..3], g.highlight_tint);
        assert_eq!(value("grade_vignette_strength"), [g.vignette_strength]);
        assert_eq!(value("grade_vignette_radius"), [g.vignette_radius]);
    }

    #[test]
    fn grade_lands_in_the_uniform() {
        let u = uniform([480.0, 360.0], &Grade { amount: 0.3, ..Default::default() });
        assert_eq!(u.a[..3], [480.0, 360.0, 0.3]);
    }
}

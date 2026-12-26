//! The PS1 post-process (colour grade, vignette, 5-bit ordered dither) and the stretch maths for the logical frame.

use crate::frame::COLOR;
use crate::glare::{self, Dazzle};
use crate::motion::Motion;
use bytemuck::{cast_slice, Pod, Zeroable};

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
            saturation: 0.9,
            contrast: 1.0,
            shadow_tint: [0.75, 0.72, 0.66],
            highlight_tint: [1.0, 0.97, 0.9],
            vignette_strength: 0.5,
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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MotionUniform {
    to_last: [[f32; 4]; 4],
    share: [f32; 4],
}

const CORNER_DIST: f32 = std::f32::consts::SQRT_2;

fn uniform(virtual_resolution: [f32; 2], g: &Grade) -> Uniform {
    let t = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
    Uniform {
        a: [virtual_resolution[0], virtual_resolution[1], g.amount, g.saturation],
        b: [g.contrast, g.vignette_strength, g.vignette_radius.min(CORNER_DIST - 0.001), 0.0],
        shadow_tint: t(g.shadow_tint),
        highlight_tint: t(g.highlight_tint),
    }
}

pub fn logical_size(window: (u32, u32), stretch: f32, design_height: f32) -> (u32, u32) {
    let [w, h] = ui::stretch::logical_size([window.0 as i32, window.1 as i32], stretch, design_height);
    (w as u32, h as u32)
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

fn bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, uniform: &wgpu::Buffer, motion: &wgpu::Buffer, glare: &wgpu::Buffer, scene: &wgpu::TextureView, depth: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(scene) },
            wgpu::BindGroupEntry { binding: 2, resource: motion.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
            wgpu::BindGroupEntry { binding: 4, resource: glare.as_entire_binding() },
        ],
    })
}

pub struct Post {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    motion: wgpu::Buffer,
    glare: wgpu::Buffer,
    scene: wgpu::TextureView,
}

impl Post {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, depth: &wgpu::TextureView, size: (u32, u32), virtual_resolution: [f32; 2], grade: &Grade) -> Post {
        let scene = scene_view(device, size);
        let uniform_buffer = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let buffer = uniform_buffer("post", std::mem::size_of::<Uniform>());
        let motion = uniform_buffer("motion blur", std::mem::size_of::<MotionUniform>());
        let glare = uniform_buffer("headlight glare", std::mem::size_of::<glare::Uniform>());
        queue.write_buffer(&buffer, 0, cast_slice(&[uniform(virtual_resolution, grade)]));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let seen_by_both = |e: wgpu::BindGroupLayoutEntry| wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ..e };
        let uniform_type = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let texture_type = |filterable| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[entry(0, uniform_type), entry(1, texture_type(true)), entry(2, uniform_type), seen_by_both(entry(3, texture_type(false))), seen_by_both(entry(4, uniform_type))],
        });
        let bind_group = bind_group(device, &layout, &buffer, &motion, &glare, &scene, depth);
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
        Post { pipeline, layout, bind_group, uniform: buffer, motion, glare, scene }
    }

    pub fn resize(&mut self, device: &wgpu::Device, depth: &wgpu::TextureView, size: (u32, u32)) {
        self.scene = scene_view(device, size);
        self.bind_group = bind_group(device, &self.layout, &self.uniform, &self.motion, &self.glare, &self.scene, depth);
    }

    pub fn set(&self, queue: &wgpu::Queue, virtual_resolution: [f32; 2], grade: &Grade) {
        queue.write_buffer(&self.uniform, 0, cast_slice(&[uniform(virtual_resolution, grade)]));
    }

    pub fn set_motion(&self, queue: &wgpu::Queue, m: &Motion) {
        queue.write_buffer(&self.motion, 0, cast_slice(&[MotionUniform { to_last: m.to_last, share: [m.share, 0.0, 0.0, 0.0] }]));
    }

    pub fn set_glare(&self, queue: &wgpu::Queue, dazzles: Vec<Dazzle>, look: &crate::car::LampLook) -> usize {
        let (u, count) = glare::uniform(dazzles, look);
        queue.write_buffer(&self.glare, 0, cast_slice(&[u]));
        count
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
    fn vignette_radius_stays_below_the_corner_distance() {
        let u = uniform([480.0, 360.0], &Grade { vignette_radius: 2.0, ..Default::default() });
        assert!(u.b[2] < CORNER_DIST);
    }

    #[test]
    fn grade_lands_in_the_uniform() {
        let u = uniform([480.0, 360.0], &Grade { amount: 0.3, ..Default::default() });
        assert_eq!(u.a[..3], [480.0, 360.0, 0.3]);
    }
}

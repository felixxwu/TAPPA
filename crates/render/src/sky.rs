//! The panorama sky: one full-screen triangle drawn first in the main pass, behind everything the level draws.

use crate::cull::Camera;
use crate::frame::{COLOR, DEPTH};
use crate::texture::upload_rgba8;
use assets::texture::Texture;
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::{DMat3, DVec3};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    ray: [[f32; 4]; 4],
    fog: [f32; 4],
}

/// Turns a screen point (x, y, 1) into a world-space view direction. It uses only the rotation and projection in `view_proj`, never its translation, so a camera far from the origin gets no float rounding jitter.
fn ray_matrix(view_proj: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let col = |c: usize| DVec3::new(view_proj[c][0] as f64, view_proj[c][1] as f64, view_proj[c][3] as f64);
    let inv = DMat3::from_cols(col(0), col(1), col(2)).inverse();
    let c = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32, 0.0];
    [c(inv.x_axis), c(inv.y_axis), c(inv.z_axis), [0.0; 4]]
}

pub struct Sky {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    _texture: wgpu::Texture,
}

impl Sky {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, panorama: &Texture) -> Result<Sky, String> {
        let texture = upload_rgba8(device, queue, panorama)?;
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/sky.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: Default::default(),
                bias: Default::default(),
            }),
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
        Ok(Sky { pipeline, bind_group, uniform, _texture: texture })
    }

    pub fn set_camera(&self, queue: &wgpu::Queue, camera: &Camera, fog: [f32; 4]) {
        let u = Uniform { ray: ray_matrix(&camera.view_proj), fog };
        queue.write_buffer(&self.uniform, 0, cast_slice(&[u]));
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DVec3};

    #[test]
    fn view_direction_is_exact_for_a_camera_far_from_the_origin() {
        let (eye, fwd) = (DVec3::new(448.5, -62.2, -1715.8), DVec3::new(0.3, 0.1, -1.0).normalize());
        let view = DMat4::look_to_rh(eye, fwd, DVec3::Y);
        let vp = (DMat4::perspective_rh(1.0, 1.5, 0.1, 4000.0) * view).as_mat4().to_cols_array_2d();
        let m = ray_matrix(&vp);
        let got = glam::Vec3::new(m[2][0], m[2][1], m[2][2]).normalize();
        assert!((got - fwd.as_vec3()).length() < 1e-5, "{got:?} vs {fwd:?}");
    }
}

//! A cheap glow round the bright parts of the finished picture, menus and HUD included: it is blurred at a fraction of the screen's size, then added on top.

use crate::stats::Row;
use bytemuck::cast_slice;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub threshold: f32,
    pub strength: f32,
    pub darken: f32,
}

impl Look {
    pub fn from_config(c: &config::Config) -> Look {
        Look { threshold: c.f64("bloom_threshold").clamp(0.0, 0.99) as f32, strength: c.f64("bloom_strength").max(0.0) as f32, darken: c.f64("bloom_darken").clamp(0.0, 1.0) as f32 }
    }

    pub fn is_on(&self) -> bool {
        self.strength > 0.0
    }
}

const SIZE_DIVISORS: [u32; 4] = [2, 4, 8, 16];

pub fn level_sizes((w, h): (u32, u32)) -> [(u32, u32); SIZE_DIVISORS.len()] {
    SIZE_DIVISORS.map(|d| ((w / d).max(1), (h / d).max(1)))
}

pub fn stats_row(look: Look, soft: bool, ui_quads: u64) -> Option<Row> {
    let (down, up, copy_and_glow, ui_again) = (SIZE_DIVISORS.len() as u32 - 1, SIZE_DIVISORS.len() as u32 - 2, 2, 1);
    let fullscreen = down + up + copy_and_glow + soft as u32;
    look.is_on().then(|| Row { name: "bloom", count: 1, lods: Vec::new(), tris: fullscreen as u64 + ui_quads * 2, draws: fullscreen + ui_again })
}

struct Level {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

pub struct Bloom {
    frame: wgpu::RenderPipeline,
    soft: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    bright: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    widen: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    look: wgpu::Buffer,
    format: wgpu::TextureFormat,
    scene: wgpu::BindGroup,
    levels: Vec<Level>,
    softened: Level,
}

impl Bloom {
    pub fn new(device: &wgpu::Device, source: &wgpu::TextureView, size: (u32, u32), format: wgpu::TextureFormat, look: Look) -> Bloom {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/bloom.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom"),
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("bloom"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let blend = |src_factor| {
            let part = wgpu::BlendComponent { src_factor, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
            Some(wgpu::BlendState { color: part, alpha: part })
        };
        let pipeline = |entry_point, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bloom"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::COLOR })],
                }),
                multiview: None,
                cache: None,
            })
        };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("bloom"), size: 16, usage: wgpu::BufferUsages::UNIFORM, mapped_at_creation: true });
        buffer.slice(..).get_mapped_range_mut().copy_from_slice(cast_slice(&[look.threshold, look.strength, look.darken, 0.0]));
        buffer.unmap();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("bloom"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let (scene, levels, softened) = targets(device, &layout, &sampler, &buffer, format, source, size);
        Bloom {
            frame: pipeline("fs_frame", None),
            soft: pipeline("fs_soft", None),
            copy: pipeline("fs_copy", None),
            bright: pipeline("fs_bright", None),
            blur: pipeline("fs_blur", None),
            widen: pipeline("fs_blur", blend(wgpu::BlendFactor::One)),
            glow: pipeline("fs_glow", blend(wgpu::BlendFactor::OneMinusDst)),
            layout,
            sampler,
            look: buffer,
            format,
            scene,
            levels,
            softened,
        }
    }

    pub fn set_source(&mut self, device: &wgpu::Device, source: &wgpu::TextureView, size: (u32, u32)) {
        (self.scene, self.levels, self.softened) = targets(device, &self.layout, &self.sampler, &self.look, self.format, source, size);
    }

    pub fn prepare(&self, enc: &mut wgpu::CommandEncoder, soft: bool, ui: &mut dyn FnMut(&mut wgpu::RenderPass<'_>)) {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let last = self.levels.len() - 1;
        if soft {
            self.pass(enc, &self.softened, clear, &self.soft, &self.scene, &mut |_| {});
        }
        self.pass(enc, &self.levels[0], clear, &self.copy, &self.scene, ui);
        for to in 1..=last {
            let pipeline = if to == 1 { &self.bright } else { &self.blur };
            self.pass(enc, &self.levels[to], clear, pipeline, &self.levels[to - 1].group, &mut |_| {});
        }
        for to in (1..last).rev() {
            self.pass(enc, &self.levels[to], wgpu::LoadOp::Load, &self.widen, &self.levels[to + 1].group, &mut |_| {});
        }
    }

    fn pass(&self, enc: &mut wgpu::CommandEncoder, to: &Level, load: wgpu::LoadOp<wgpu::Color>, pipeline: &wgpu::RenderPipeline, from: &wgpu::BindGroup, over: &mut dyn FnMut(&mut wgpu::RenderPass<'_>)) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("bloom"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &to.view, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, from, &[]);
        pass.draw(0..3, 0..1);
        over(&mut pass);
    }

    pub fn draw_frame(&self, pass: &mut wgpu::RenderPass<'_>, soft: bool) {
        let (pipeline, picture) = if soft { (&self.copy, &self.softened.group) } else { (&self.frame, &self.scene) };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, picture, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn add_glow(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.glow);
        pass.set_bind_group(0, &self.levels[1].group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn targets(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, look: &wgpu::Buffer, format: wgpu::TextureFormat, source: &wgpu::TextureView, size: (u32, u32)) -> (wgpu::BindGroup, Vec<Level>, Level) {
    let group = |view: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: look.as_entire_binding() },
            ],
        })
    };
    let level = |(width, height)| {
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("bloom"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let group = group(&view);
        Level { view, group }
    };
    let sizes = level_sizes(size);
    (group(source), sizes.map(level).into(), level(sizes[0]))
}

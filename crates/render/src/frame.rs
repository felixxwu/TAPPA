//! The `Renderer`: builds and warms pipelines at boot, then each frame uploads within budget, culls on the GPU and draws the batches.

use crate::batches::{Assets, Batches, Kind};
use crate::buffers::Buffers;
use crate::cull::Camera;
use crate::probe::{read_back, staging};
use crate::stream::{InstanceChange, Stream};
use crate::texture::upload_rgba8;
use bytemuck::{cast_slice, Zeroable};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Config {
    pub width: u32,
    pub height: u32,
    pub max_instances: u32,
    pub upload_budget_bytes: usize,
}

impl Default for Config {
    fn default() -> Config {
        Config { width: 640, height: 360, max_instances: 262_144, upload_budget_bytes: 4 << 20 }
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub batches: Batches,
    pub textures: Vec<wgpu::Texture>,
    pub color: wgpu::Texture,
    buffers: Buffers,
    stream: Stream,
    args_template: Vec<u32>,
    high_water: u32,
    cull_pipeline: wgpu::ComputePipeline,
    cull_bg: wgpu::BindGroup,
    mesh_pipeline: wgpu::RenderPipeline,
    draw_bg: wgpu::BindGroup,
    batch_bg: wgpu::BindGroup,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

fn layout_entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BufferBindingType, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: None },
        count: None,
    }
}

fn bind(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets) -> Result<Renderer, String> {
        Renderer::with_config(device, queue, assets, Config::default())
    }

    pub fn with_config(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets, cfg: Config) -> Result<Renderer, String> {
        let (batches, vertices, indices) = Batches::build(assets)?;
        let buffers = Buffers::new(device, assets, &batches, &vertices, &indices, cfg.max_instances)?;
        let textures = assets.textures.iter().map(|t| upload_rgba8(device, queue, t)).collect::<Result<Vec<_>, _>>()?;

        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let rw = wgpu::BufferBindingType::Storage { read_only: false };
        let uniform = wgpu::BufferBindingType::Uniform;
        let (compute, vertex) = (wgpu::ShaderStages::COMPUTE, wgpu::ShaderStages::VERTEX);
        let cull_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull"),
            entries: &[
                layout_entry(0, compute, uniform, false),
                layout_entry(1, compute, ro, false),
                layout_entry(2, compute, rw, false),
                layout_entry(3, compute, rw, false),
            ],
        });
        let draw_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw0"),
            entries: &[
                layout_entry(0, vertex, uniform, false),
                layout_entry(1, vertex, ro, false),
                layout_entry(2, vertex, ro, false),
                layout_entry(3, vertex, ro, false),
            ],
        });
        let batch_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw1"),
            entries: &[layout_entry(0, vertex, uniform, true)],
        });
        let cull_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cull"),
            layout: &cull_bgl,
            entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible), bind(3, &buffers.args)],
        });
        let draw_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw0"),
            layout: &draw_bgl,
            entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible), bind(3, &buffers.vertices)],
        });
        let batch_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw1"),
            layout: &batch_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffers.base,
                    offset: 0,
                    size: wgpu::BufferSize::new(4),
                }),
            }],
        });

        let module = |label: &str, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) })
        };
        let cull_module = module("cull", include_str!("../shaders/cull.wgsl"));
        let mesh_module = module("mesh", include_str!("../shaders/mesh.wgsl"));
        let cull_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cull"),
            bind_group_layouts: &[&cull_bgl],
            push_constant_ranges: &[],
        });
        let draw_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("draw"),
            bind_group_layouts: &[&draw_bgl, &batch_bgl],
            push_constant_ranges: &[],
        });
        let cull_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("cull"),
            layout: Some(&cull_layout),
            module: &cull_module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&draw_layout),
            vertex: wgpu::VertexState {
                module: &mesh_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &mesh_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });

        let target = |label, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: cfg.width, height: cfg.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let color = target("color", COLOR);
        let color_view = color.create_view(&Default::default());
        let depth_view = target("depth", DEPTH).create_view(&Default::default());

        let args_template = batches.args();
        let mut renderer = Renderer {
            device: device.clone(),
            queue: queue.clone(),
            batches,
            textures,
            color,
            buffers,
            stream: Stream::new(cfg.upload_budget_bytes),
            args_template,
            high_water: 0,
            cull_pipeline,
            cull_bg,
            mesh_pipeline,
            draw_bg,
            batch_bg,
            color_view,
            depth_view,
        };
        renderer.warm();
        Ok(renderer)
    }

    /// One tiny offscreen draw per pipeline, so no driver compiles anything mid-game.
    fn warm(&mut self) {
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.cull_pipeline);
            pass.set_bind_group(0, &self.cull_bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        {
            let mut pass = self.begin_main_pass(&mut enc);
            pass.set_pipeline(&self.mesh_pipeline);
            pass.set_bind_group(0, &self.draw_bg, &[]);
            pass.set_bind_group(1, &self.batch_bg, &[0]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
    }

    fn begin_main_pass<'a>(&'a self, enc: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }

    pub fn batch_count(&self) -> u32 {
        self.batches.list.len() as u32
    }

    pub fn instance_capacity(&self) -> u32 {
        self.buffers.capacity
    }

    pub fn alloc_slot(&mut self, level: usize) -> Option<u32> {
        self.buffers.terrain[level].pool.alloc()
    }

    pub fn free_slot(&mut self, level: usize, slot: u32) {
        self.buffers.terrain[level].pool.release(slot);
    }

    /// Changes still waiting on the upload budget.
    pub fn pending(&self) -> usize {
        self.stream.pending()
    }

    fn apply(&mut self, change: InstanceChange) {
        let record = std::mem::size_of::<crate::cull::Instance>() as u64;
        match change {
            InstanceChange::Set(i, inst) if i < self.buffers.capacity => {
                self.queue.write_buffer(&self.buffers.instances, i as u64 * record, cast_slice(&[inst]));
                self.high_water = self.high_water.max(i + 1);
            }
            InstanceChange::Clear(i) if i < self.buffers.capacity => {
                let zero = crate::cull::Instance::zeroed();
                self.queue.write_buffer(&self.buffers.instances, i as u64 * record, cast_slice(&[zero]));
            }
            InstanceChange::TerrainVertices { level, slot, mut bytes } => {
                let Some(t) = self.buffers.terrain.get(level as usize) else { return };
                if slot as u64 * t.slot_bytes >= t.buffer.size() || bytes.len() as u64 > t.slot_bytes {
                    return;
                }
                bytes.resize(bytes.len().next_multiple_of(4), 0);
                self.queue.write_buffer(&t.buffer, slot as u64 * t.slot_bytes, &bytes);
            }
            _ => {}
        }
    }

    /// Records this frame's uploads, the cull pass and the main pass into `enc`; the caller submits it.
    pub fn frame(&mut self, camera: &Camera, changes: &[InstanceChange], enc: &mut wgpu::CommandEncoder) {
        self.stream.push(changes);
        for change in self.stream.take() {
            self.apply(change);
        }
        let mut cam = *camera;
        cam.info[0] = self.buffers.capacity;
        cam.info[1] = self.batch_count();
        self.queue.write_buffer(&self.buffers.camera, 0, cast_slice(&[cam]));
        self.queue.write_buffer(&self.buffers.args, 0, cast_slice(&self.args_template));

        if self.high_water > 0 {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.cull_pipeline);
            pass.set_bind_group(0, &self.cull_bg, &[]);
            pass.dispatch_workgroups(self.high_water.div_ceil(64), 1, 1);
        }
        let mut pass = self.begin_main_pass(enc);
        pass.set_pipeline(&self.mesh_pipeline);
        pass.set_bind_group(0, &self.draw_bg, &[]);
        for (b, batch) in self.batches.list.iter().enumerate() {
            if batch.kind == Kind::Mesh {
                pass.set_bind_group(1, &self.batch_bg, &[b as u32 * 256]);
                pass.draw_indexed_indirect(&self.buffers.args, b as u64 * 20);
            }
        }
    }

    /// Visible instances per batch from the last submitted frame.
    pub async fn read_counts(&self) -> Vec<u32> {
        let size = self.args_template.len() as u64 * 4;
        let read = staging(&self.device, size.max(4));
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.buffers.args, 0, &read, 0, size);
        self.queue.submit([enc.finish()]);
        let bytes = read_back(&self.device, &read).await;
        let words: &[u32] = cast_slice(&bytes[..size as usize]);
        (0..self.batches.list.len()).map(|b| words[b * 5 + 1]).collect()
    }
}

//! A tiny GPU scene (cull compute pass, three indirect draws, readback) that proves the renderer's path works on an adapter.

use crate::cull::{Camera, Instance};
use crate::frame::{bind, layout_entry};
use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

const GRID: u32 = 10;
const BATCHES: u32 = 3;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const CUBE_VERTS: [[f32; 3]; 8] = [
    [-0.5, -0.5, -0.5], [0.5, -0.5, -0.5], [0.5, 0.5, -0.5], [-0.5, 0.5, -0.5],
    [-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.5, 0.5, 0.5], [-0.5, 0.5, 0.5],
];
const CUBE_INDICES: [u16; 36] = [
    0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6, 0, 4, 5, 0, 5, 1,
    3, 2, 6, 3, 6, 7, 0, 3, 7, 0, 7, 4, 1, 5, 6, 1, 6, 2,
];

pub struct ProbeResult {
    pub counts: Vec<u32>,
    pub lit_pixels: u32,
}

pub struct Probe;

impl Probe {
    pub const SIZE: u32 = 64;

    pub fn scene() -> (Vec<Instance>, Camera) {
        let mut records = Vec::new();
        for i in 0..GRID * GRID * GRID {
            let (x, y, z) = (i % GRID, (i / GRID) % GRID, i / (GRID * GRID));
            let mesh_id = i % BATCHES;
            records.push(Instance {
                rows: [
                    [1.0, 0.0, 0.0, 2.0 * x as f32],
                    [0.0, 1.0, 0.0, 2.0 * y as f32],
                    [0.0, 0.0, 1.0, 2.0 * z as f32],
                ],
                mesh_id,
                draw_distance: if mesh_id == 1 { 20.0 } else { 1000.0 },
                lod_range: 0.0,
                custom: 0.0,
            });
        }
        let planes = [
            [1.0, 0.0, 0.0, -3.5],
            [-1.0, 0.0, 0.0, 15.5],
            [0.0, 1.0, 0.0, 1.5],
            [0.0, -1.0, 0.0, 9.5],
            [0.0, 0.0, 1.0, 100.0],
            [0.0, 0.0, -1.0, 100.0],
        ];
        let view_proj = glam::Mat4::orthographic_rh(-2.0, 20.0, -2.0, 20.0, -50.0, 50.0);
        let camera = Camera {
            planes,
            pos_radius: [0.0, 0.0, 0.0, 1.0],
            view_proj: view_proj.to_cols_array_2d(),
            info: [records.len() as u32, BATCHES, 0, 0],
        };
        (records, camera)
    }

    pub async fn run(device: &wgpu::Device, queue: &wgpu::Queue) -> ProbeResult {
        let (records, camera) = Self::scene();
        let buffers = SceneBuffers::new(device, &records, &camera);
        let cull = CullPass::new(device, &buffers);
        let draw = DrawPass::new(device, &buffers);
        let target = color_target(device);
        let args_read = staging(device, buffers.args.size());
        let pixels_read = staging(device, (Probe::SIZE * Probe::SIZE * 4) as u64);

        let mut enc = device.create_command_encoder(&Default::default());
        cull.record(&mut enc, records.len() as u32);
        draw.record(&mut enc, &buffers, &target.create_view(&Default::default()));
        enc.copy_buffer_to_buffer(&buffers.args, 0, &args_read, 0, buffers.args.size());
        copy_pixels(&mut enc, &target, &pixels_read);
        queue.submit([enc.finish()]);

        let args_bytes = read_back(device, &args_read).await;
        let pixel_bytes = read_back(device, &pixels_read).await;
        let args_out: &[u32] = cast_slice(&args_bytes);
        let counts = (0..BATCHES as usize).map(|b| args_out[b * 5 + 1]).collect();
        let lit_pixels = pixel_bytes.chunks(4).filter(|p| p[0] > 0).count() as u32;
        ProbeResult { counts, lit_pixels }
    }
}

struct SceneBuffers {
    camera: wgpu::Buffer,
    instances: wgpu::Buffer,
    visible: wgpu::Buffer,
    args: wgpu::Buffer,
    visible_bases: wgpu::Buffer,
    batch_base: wgpu::Buffer,
    verts: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl SceneBuffers {
    fn new(device: &wgpu::Device, records: &[Instance], camera: &Camera) -> SceneBuffers {
        use wgpu::BufferUsages as Usage;
        let cap = records.len() as u32;
        let filled = |label, contents: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
        let args: Vec<u32> = (0..BATCHES).flat_map(|_| [CUBE_INDICES.len() as u32, 0, 0, 0, 0]).collect();
        let visible_bases: Vec<u32> = (0..BATCHES).map(|b| b * cap).collect();
        let mut batch_base = vec![0u32; (BATCHES * 64) as usize];
        for b in 0..BATCHES {
            batch_base[(b * 64) as usize] = b * cap;
        }
        SceneBuffers {
            camera: filled("camera", cast_slice(&[*camera]), Usage::UNIFORM),
            instances: filled("instances", cast_slice(records), Usage::STORAGE),
            visible: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("visible"),
                size: (cap * BATCHES * 4) as u64,
                usage: Usage::STORAGE,
                mapped_at_creation: false,
            }),
            args: filled("args", cast_slice(&args), Usage::STORAGE | Usage::INDIRECT | Usage::COPY_SRC),
            visible_bases: filled("visible bases", cast_slice(&visible_bases), Usage::STORAGE),
            batch_base: filled("batch_base", cast_slice(&batch_base), Usage::UNIFORM),
            verts: filled("verts", cast_slice(&CUBE_VERTS), Usage::VERTEX),
            indices: filled("indices", cast_slice(&CUBE_INDICES), Usage::INDEX),
        }
    }
}

struct CullPass {
    pipeline: wgpu::ComputePipeline,
    bindings: wgpu::BindGroup,
}

impl CullPass {
    fn new(device: &wgpu::Device, buffers: &SceneBuffers) -> CullPass {
        let uniform = wgpu::BufferBindingType::Uniform;
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let entry = |binding, ty| layout_entry(binding, wgpu::ShaderStages::COMPUTE, ty, false);
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull"),
            entries: &[entry(0, uniform), entry(1, storage(true)), entry(2, storage(false)), entry(3, storage(false)), entry(4, storage(true))],
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[
                bind(0, &buffers.camera),
                bind(1, &buffers.instances),
                bind(2, &buffers.visible),
                bind(3, &buffers.args),
                bind(4, &buffers.visible_bases),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cull"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/cull.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("cull"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        CullPass { pipeline, bindings }
    }

    fn record(&self, enc: &mut wgpu::CommandEncoder, instances: u32) {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.dispatch_workgroups(instances.div_ceil(64), 1, 1);
    }
}

struct DrawPass {
    pipeline: wgpu::RenderPipeline,
    scene: wgpu::BindGroup,
    batch: wgpu::BindGroup,
}

impl DrawPass {
    fn new(device: &wgpu::Device, buffers: &SceneBuffers) -> DrawPass {
        let uniform = wgpu::BufferBindingType::Uniform;
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        let entry = |binding, ty, dynamic| layout_entry(binding, wgpu::ShaderStages::VERTEX, ty, dynamic);
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw0"),
            entries: &[entry(0, uniform, false), entry(1, storage, false), entry(2, storage, false)],
        });
        let batch_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("draw1"),
            entries: &[entry(0, uniform, true)],
        });
        let scene = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &scene_bgl,
            entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible)],
        });
        let batch = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &batch_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffers.batch_base,
                    offset: 0,
                    size: wgpu::BufferSize::new(4),
                }),
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("probe"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/probe.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&scene_bgl, &batch_bgl],
            push_constant_ranges: &[],
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("probe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        DrawPass { pipeline, scene, batch }
    }

    fn record(&self, enc: &mut wgpu::CommandEncoder, buffers: &SceneBuffers, view: &wgpu::TextureView) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.scene, &[]);
        pass.set_vertex_buffer(0, buffers.verts.slice(..));
        pass.set_index_buffer(buffers.indices.slice(..), wgpu::IndexFormat::Uint16);
        for b in 0..BATCHES {
            pass.set_bind_group(1, &self.batch, &[b * 256]);
            pass.draw_indexed_indirect(&buffers.args, (b * 20) as u64);
        }
    }
}

fn color_target(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d { width: Probe::SIZE, height: Probe::SIZE, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn copy_pixels(enc: &mut wgpu::CommandEncoder, target: &wgpu::Texture, pixels: &wgpu::Buffer) {
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: pixels,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(Probe::SIZE * 4),
                rows_per_image: Some(Probe::SIZE),
            },
        },
        wgpu::Extent3d { width: Probe::SIZE, height: Probe::SIZE, depth_or_array_layers: 1 },
    );
}

pub(crate) fn staging(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("staging"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) async fn read_back(device: &wgpu::Device, buf: &wgpu::Buffer) -> Vec<u8> {
    let (tx, rx) = futures_channel::oneshot::channel();
    buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::Wait);
    rx.await.expect("map callback dropped").expect("map failed");
    let data = buf.slice(..).get_mapped_range().to_vec();
    buf.unmap();
    data
}

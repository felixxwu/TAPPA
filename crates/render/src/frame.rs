//! The `Renderer`: builds and warms pipelines at boot, then each frame uploads within budget, culls on the GPU and draws the batches.

use crate::batches::{Assets, Batches, Kind, Pipe};
use crate::buffers::Buffers;
use crate::car::{Car, CarPipes, CarSource};
use crate::cull::Camera;
use crate::effects::EffectsPass;
use crate::motion::Motion;
use crate::post::{Grade, Post};
use crate::props::{Props, PropsSource};
use crate::sky::Sky;
use crate::material::Materials;
use crate::probe::{read_back, staging};
use crate::target::read_texture;
use crate::stats::{add, tally, FrameStats, Readback, Row};
use crate::stream::{InstanceChange, Stream};
use crate::texture::upload_rgba8;
use bytemuck::{cast_slice, Zeroable};

pub(crate) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Config {
    pub width: u32,
    pub height: u32,
    pub max_instances: u32,
    pub upload_budget_bytes: usize,
    pub gl: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config { width: 640, height: 360, max_instances: 262_144, upload_budget_bytes: 1 << 20, gl: false }
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub batches: Batches,
    places: Vec<(usize, [f32; 3], f32)>,
    pub textures: Vec<wgpu::Texture>,
    pub color: wgpu::Texture,
    buffers: Buffers,
    stream: Stream,
    instance_changes: wgpu::Buffer,
    args_template: Vec<u32>,
    high_water: u32,
    mirror: Vec<crate::cull::Instance>,
    cull_pipeline: Option<wgpu::ComputePipeline>,
    cull_bg: Option<wgpu::BindGroup>,
    gl: bool,
    culled: crate::gl::Culled,
    words: Vec<u32>,
    pipelines: Vec<wgpu::RenderPipeline>,
    materials: Materials,
    draw_bg: wgpu::BindGroup,
    terrain_bgs: Vec<wgpu::BindGroup>,
    batch_bg: wgpu::BindGroup,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    sky: Option<Sky>,
    night_sky: Option<Sky>,
    night_mix: f32,
    sky_fog: [f32; 4],
    car_pipes: std::sync::Arc<CarPipes>,
    car: Option<Car>,
    ghost: Option<Car>,
    players: Vec<(String, Car)>,
    cockpit: Option<Car>,
    props: Option<Props>,
    effects: Option<EffectsPass>,
    labels: Option<crate::labels::LabelPass>,
    post: Option<Post>,
    glares: usize,
    debug: Option<crate::debug::DebugPass>,
    pub stats_on: bool,
    pub gpu_timer: Option<std::sync::Arc<crate::gpu_timer::GpuTimer>>,
    stats: Option<Readback>,
    stats_camera: Option<Camera>,
    sheet_height: i64,
    mirror_cam: Option<Camera>,
    mirror_cfg: crate::mirror::Config,
    mirror_pass: crate::mirror::Pass,
    mirror_drawn: bool,
    photos: Option<crate::photos::Sheet>,
    photo: Option<(usize, Camera)>,
    photo_drawn: bool,
}

pub(crate) fn layout_entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BufferBindingType, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: None },
        count: None,
    }
}

pub(crate) fn bind(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }
}

const CLUSTER_GAP: u32 = 64;
const GHOST_REACH_M: f32 = 4.0;

fn frame_targets(device: &wgpu::Device, (width, height): (u32, u32)) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView) {
    let target = |label, format| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    };
    let color = target("color", COLOR);
    let color_view = color.create_view(&Default::default());
    let depth_view = target("depth", DEPTH).create_view(&Default::default());
    (color, color_view, depth_view)
}

fn changes_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("instance changes"), size, usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn begin_scene_pass<'a>(enc: &'a mut wgpu::CommandEncoder, label: &str, color: &wgpu::TextureView, depth: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
    })
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets) -> Result<Renderer, String> {
        Renderer::with_config(device, queue, assets, Config::default())
    }

    pub fn with_config(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets, cfg: Config) -> Result<Renderer, String> {
        let (batches, vertices, indices) = Batches::build(assets, cfg.gl)?;
        let buffers = Buffers::new(device, queue, assets, &batches, &vertices, &indices, cfg.max_instances, cfg.gl)?;
        let gl = cfg.gl;
        let capacity = buffers.capacity;
        let textures = assets.textures.iter().map(|t| upload_rgba8(device, queue, t)).collect::<Result<Vec<_>, _>>()?;

        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let rw = wgpu::BufferBindingType::Storage { read_only: false };
        let uniform = wgpu::BufferBindingType::Uniform;
        let (compute, vertex) = (wgpu::ShaderStages::COMPUTE, wgpu::ShaderStages::VERTEX);
        let group = |label, entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
        let camera_entry = layout_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, uniform, false);
        let terrain_entry = wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: vertex,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let draw_bgl = if gl {
            group("draw0", &[camera_entry])
        } else {
            group("draw0", &[camera_entry, layout_entry(1, vertex, ro, false), layout_entry(2, vertex, ro, false), layout_entry(3, vertex, ro, false)])
        };
        let terrain_bgl = if gl { group("draw0 terrain", &[camera_entry, terrain_entry]) } else { draw_bgl.clone() };
        let batch_bgl = group("draw1", &[layout_entry(0, vertex, uniform, true)]);
        let cull = (!gl).then(|| {
            let bgl = group("cull", &[layout_entry(0, compute, uniform, false), layout_entry(1, compute, ro, false), layout_entry(2, compute, rw, false), layout_entry(3, compute, rw, false), layout_entry(4, compute, ro, false)]);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cull"),
                layout: &bgl,
                entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible), bind(3, &buffers.args), bind(4, &buffers.bases)],
            });
            (bgl, bg)
        });
        let draw_group = |vertices: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("draw0"),
                layout: &draw_bgl,
                entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible), bind(3, vertices)],
            })
        };
        let draw_bg = if gl {
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("draw0"), layout: &draw_bgl, entries: &[bind(0, &buffers.camera)] })
        } else {
            draw_group(&buffers.vertices)
        };
        let terrain_bgs = buffers
            .terrain
            .iter()
            .map(|t| match &t.texture {
                Some(tex) => device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("draw0 terrain"),
                    layout: &terrain_bgl,
                    entries: &[bind(0, &buffers.camera), wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) }],
                }),
                None => draw_group(&t.buffer),
            })
            .collect();
        let materials = Materials::new(device, queue, assets, &textures)?;
        let batch_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("draw1"),
            layout: &batch_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffers.base,
                    offset: 0,
                    size: wgpu::BufferSize::new(16),
                }),
            }],
        });

        let module = |label: &str, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) })
        };
        let level = |label, src: &str| module(label, crate::gl::level_source(src, gl));
        let modules = [
            level("mesh", include_str!("../shaders/mesh.wgsl")),
            level("terrain", include_str!("../shaders/terrain.wgsl")),
            level("cover", include_str!("../shaders/cover.wgsl")),
            level("tree", include_str!("../shaders/tree.wgsl")),
            level("prop", include_str!("../shaders/prop.wgsl")),
        ];
        let draw_layout = |bgl: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("draw"),
                bind_group_layouts: &[bgl, &batch_bgl, &materials.layout],
                push_constant_ranges: &[],
            })
        };
        let (mesh_layout, terrain_layout) = (draw_layout(&draw_bgl), draw_layout(&terrain_bgl));
        let cull_pipeline = cull.as_ref().map(|(bgl, _)| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cull"), bind_group_layouts: &[bgl], push_constant_ranges: &[] });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("cull"),
                layout: Some(&layout),
                module: &module("cull", include_str!("../shaders/cull.wgsl").into()),
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let cull_bg = cull.map(|(_, bg)| bg);
        let vertex_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let instance_attrs = wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32];
        let vertex_layout = wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<crate::batches::Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &vertex_attrs };
        let instance_layout = wgpu::VertexBufferLayout { array_stride: crate::gl::GL_INSTANCE_BYTES, step_mode: wgpu::VertexStepMode::Instance, attributes: &instance_attrs };
        let pipelines = modules
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let one_sided = i == Pipe::Terrain as usize || i == Pipe::Tree as usize;
                let terrain = i == Pipe::Terrain as usize;
                let buffers: &[wgpu::VertexBufferLayout] = match (gl, terrain) {
                    (false, _) => &[],
                    (true, true) => &[instance_layout.clone()],
                    (true, false) => &[vertex_layout.clone(), instance_layout.clone()],
                };
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("level"),
                    layout: Some(if terrain { &terrain_layout } else { &mesh_layout }),
                    vertex: wgpu::VertexState { module: m, entry_point: Some("vs"), compilation_options: Default::default(), buffers },
                    primitive: wgpu::PrimitiveState {
                        cull_mode: one_sided.then_some(wgpu::Face::Back),
                        front_face: wgpu::FrontFace::Cw,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: true,
                        depth_compare: wgpu::CompareFunction::Greater,
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: m,
                        entry_point: Some("fs"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    }),
                    multiview: None,
                    cache: None,
                })
            })
            .collect();

        let (color, color_view, depth_view) = frame_targets(device, (cfg.width, cfg.height));

        let args_template = batches.args();
        let words = args_template.clone();
        let mut renderer = Renderer {
            device: device.clone(),
            queue: queue.clone(),
            batches,
            textures,
            color,
            buffers,
            stream: Stream::new(cfg.upload_budget_bytes),
            instance_changes: changes_buffer(device, 1 << 16),
            args_template,
            places: Vec::new(),
            high_water: 0,
            mirror: vec![crate::cull::Instance::zeroed(); capacity as usize],
            cull_pipeline,
            cull_bg,
            gl,
            culled: Default::default(),
            words,
            pipelines,
            materials,
            draw_bg,
            terrain_bgs,
            batch_bg,
            color_view,
            depth_view,
            sky: None,
            night_sky: None,
            night_mix: 0.0,
            sky_fog: [0.0; 4],
            car_pipes: CarPipes::new(device),
            car: None,
            ghost: None,
            players: Vec::new(),
            cockpit: None,
            props: None,
            effects: None,
            labels: None,
            post: None,
            glares: 0,
            debug: None,
            stats_on: false,
            stats: None,
            stats_camera: None,
            sheet_height: assets.material.layers.first().map_or(512, |s| s[0].height as i64),
            mirror_cam: None,
            mirror_cfg: crate::mirror::Config::from_config(&config::Config::defaults()),
            mirror_pass: crate::mirror::Pass::new(device),
            mirror_drawn: false,
            photos: None,
            photo: None,
            photo_drawn: false,
            gpu_timer: None,
        };
        renderer.warm_level();
        let any_car = Car::new(device, queue, &renderer.car_pipes, &crate::cockpit::source())?;
        renderer.warm(|pass| any_car.warm(pass));
        Ok(renderer)
    }

    fn warm_level(&mut self) {
        let mut enc = self.device.create_command_encoder(&Default::default());
        if let (Some(pipeline), Some(bg)) = (&self.cull_pipeline, &self.cull_bg) {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        self.mirror_pass.prepare(&self.device, [0, 0, 1, 1]);
        self.mirror_pass.composite(&self.queue, &mut enc, &self.color_view, [1, 1], 0.0);
        self.queue.submit([enc.finish()]);
        if !self.gl {
            self.warm(|pass| {
                pass.set_bind_group(0, &self.draw_bg, &[]);
                pass.set_bind_group(1, &self.batch_bg, &[0]);
                pass.set_bind_group(2, &self.materials.bind_group, &[]);
                for p in &self.pipelines {
                    pass.set_pipeline(p);
                    pass.draw(0..3, 0..1);
                }
            });
        }
    }

    fn warm(&self, draw: impl FnOnce(&mut wgpu::RenderPass<'_>)) {
        let (_, color, depth) = frame_targets(&self.device, (1, 1));
        let mut enc = self.device.create_command_encoder(&Default::default());
        draw(&mut begin_scene_pass(&mut enc, "warm", &color, &depth));
        self.queue.submit([enc.finish()]);
    }

    fn begin_main_pass<'a>(&'a self, enc: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        begin_scene_pass(enc, "main", self.post.as_ref().map_or(&self.color_view, |p| p.view()), &self.depth_view)
    }

    pub fn set_tree_sheet(&self, layer: u32, levels: &[assets::texture::Texture; crate::batches::SHEET_LEVELS]) {
        self.materials.set_sheet(&self.queue, layer, levels);
    }

    pub fn set_params(&self, params: &[[f32; 4]]) {
        self.materials.set_params(params);
        if let Some(props) = &self.props {
            props.set_params(params);
        }
    }

    pub fn set_sky(&mut self, panorama: &assets::texture::Texture) -> Result<(), String> {
        let sky = Sky::new(&self.device, &self.queue, panorama)?;
        self.warm(|pass| sky.draw(pass));
        self.sky = Some(sky);
        Ok(())
    }

    pub fn set_night_sky(&mut self, panorama: &assets::texture::Texture) -> Result<(), String> {
        let sky = Sky::new(&self.device, &self.queue, panorama)?;
        self.warm(|pass| sky.draw(pass));
        self.night_sky = Some(sky);
        Ok(())
    }

    pub fn set_sky_look(&mut self, night_mix: f32, fog: [f32; 4]) {
        (self.night_mix, self.sky_fog) = (night_mix.clamp(0.0, 1.0), fog);
    }

    pub fn set_props(&mut self, source: &PropsSource) -> Result<(), String> {
        let props = Props::new(&self.device, &self.queue, source)?;
        self.warm(|pass| props.warm(pass));
        self.props = Some(props);
        Ok(())
    }

    pub fn set_crowd(&mut self, rows: &[Vec<f32>]) {
        if let Some(props) = &mut self.props {
            props.set_crowd(&self.queue, rows);
        }
    }

    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        if let Some(props) = &mut self.props {
            props.set_arrow(&self.queue, rows);
        }
    }

    pub fn set_beam(&mut self, foot: Option<[f32; 3]>) {
        if let Some(props) = &mut self.props {
            props.set_beam(&self.queue, foot);
        }
    }

    pub fn set_racing_line(&mut self, chevrons: &[crate::props::Chevron]) {
        if let Some(props) = &mut self.props {
            props.set_racing_line(&self.queue, chevrons);
        }
    }

    pub fn set_tape(&mut self, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        if let Some(props) = &mut self.props {
            props.set_tape(&self.queue, tapes, coins, seconds);
        }
    }

    pub fn set_car(&mut self, source: &CarSource) -> Result<(), String> {
        let car = Car::players(&self.device, &self.queue, &self.car_pipes, source, true)?;
        self.car = Some(car);
        Ok(())
    }

    pub fn set_car_dents(&mut self, wheels: &[(crate::car::WheelMount, glam::Vec3)], push: Option<&dyn Fn(glam::Vec3) -> glam::Vec3>) {
        if let Some(car) = &mut self.car {
            car.set_dents(&self.queue, wheels, push);
        }
    }

    pub fn set_ghost(&mut self, source: Option<&CarSource>, alpha: f32) -> Result<(), String> {
        self.ghost = source.map(|s| Car::ghost(&self.device, &self.queue, &self.car_pipes, s, alpha, false)).transpose()?;
        Ok(())
    }

    pub fn set_cockpit(&mut self) -> Result<(), String> {
        let mut c = Car::players(&self.device, &self.queue, &self.car_pipes, &crate::cockpit::source(), false)?;
        (c.visible, c.label) = (false, Some("cockpit"));
        self.cockpit = Some(c);
        Ok(())
    }

    pub fn cockpit_mut(&mut self) -> Option<&mut Car> {
        self.cockpit.as_mut()
    }

    pub fn ghost_mut(&mut self) -> Option<&mut Car> {
        self.ghost.as_mut()
    }

    pub fn set_player_ghost(&mut self, id: &str, source: Option<&CarSource>, alpha: f32) -> Result<(), String> {
        self.players.retain(|(i, _)| i != id);
        if let Some(s) = source {
            let car = Car::ghost(&self.device, &self.queue, &self.car_pipes, s, alpha, true)?;
            self.players.push((id.to_string(), car));
        }
        Ok(())
    }

    pub fn set_player_dents(&mut self, id: &str, wheels: &[(crate::car::WheelMount, glam::Vec3)], push: Option<&dyn Fn(glam::Vec3) -> glam::Vec3>) {
        if let Some((_, car)) = self.players.iter_mut().find(|(i, _)| i == id) {
            car.set_dents(&self.queue, wheels, push);
        }
    }

    pub fn player_ghost_mut(&mut self, id: &str) -> Option<&mut Car> {
        self.players.iter_mut().find(|(i, _)| i == id).map(|(_, c)| c)
    }

    pub fn player_ids(&self) -> Vec<String> {
        self.players.iter().map(|(i, _)| i.clone()).collect()
    }

    pub fn car(&self) -> Option<&Car> {
        self.car.as_ref()
    }

    pub fn car_mut(&mut self) -> Option<&mut Car> {
        self.car.as_mut()
    }

    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[crate::labels::Sign]) {
        if self.labels.is_none() {
            let labels = crate::labels::LabelPass::new(&self.device, &self.queue, font);
            self.warm(|pass| labels.warm(pass));
            self.labels = Some(labels);
        }
        if let Some(labels) = &mut self.labels {
            labels.set_signs(&self.device, font, signs);
        }
    }

    pub fn set_debug(&mut self, shapes: Option<(&[crate::debug::DebugVertex], &[crate::debug::DebugVertex])>) {
        match shapes {
            Some((triangles, lines)) => self.debug.get_or_insert_with(|| crate::debug::DebugPass::new(&self.device)).set(&self.queue, triangles, lines),
            None => self.debug = None,
        }
    }

    pub fn set_effects(&mut self) {
        let effects = EffectsPass::new(&self.device);
        self.warm(|pass| effects.warm(pass));
        self.effects = Some(effects);
    }

    pub fn effects_mut(&mut self) -> Option<&mut EffectsPass> {
        self.effects.as_mut()
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size == (self.color.width(), self.color.height()) || size.0 == 0 || size.1 == 0 {
            return;
        }
        (self.color, self.color_view, self.depth_view) = frame_targets(&self.device, size);
        if let Some(p) = &mut self.post {
            p.resize(&self.device, &self.depth_view, size);
        }
    }

    pub fn set_post(&mut self, virtual_resolution: [f32; 2], grade: &Grade) {
        match &self.post {
            Some(p) => p.set(&self.queue, virtual_resolution, grade),
            None => {
                let size = (self.color.width(), self.color.height());
                self.post = Some(Post::new(&self.device, &self.queue, &self.depth_view, size, virtual_resolution, grade));
            }
        }
    }

    pub fn draw_over(&self, enc: &mut wgpu::CommandEncoder, draw: &mut dyn FnMut(&mut wgpu::RenderPass<'_>)) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        draw(&mut pass);
    }

    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.color_view
    }

    pub fn read_color(&self) -> impl std::future::Future<Output = Vec<u8>> + 'static {
        read_texture(&self.device, &self.queue, &self.color)
    }

    pub fn batch_count(&self) -> u32 {
        self.batches.list.len() as u32
    }

    fn with_info(&self, camera: &Camera, target_height: u32) -> Camera {
        let mut cam = *camera;
        cam.info[0] = self.buffers.capacity;
        cam.info[1] = self.batch_count();
        cam.info[2] = target_height;
        cam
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

    pub fn pending(&self) -> usize {
        self.stream.pending()
    }

    fn apply_all(&mut self, changes: Vec<InstanceChange>) {
        let record = std::mem::size_of::<crate::cull::Instance>() as u64;
        let mut slots: Vec<(u32, crate::cull::Instance)> = Vec::new();
        for change in changes {
            match change {
                InstanceChange::Set(i, inst) if i < self.buffers.capacity => {
                    self.high_water = self.high_water.max(i + 1);
                    slots.push((i, inst));
                }
                InstanceChange::Clear(i) if i < self.buffers.capacity => slots.push((i, crate::cull::Instance::zeroed())),
                InstanceChange::TerrainVertices { level, slot, mut bytes } => {
                    let Some(t) = self.buffers.terrain.get(level as usize) else { continue };
                    if slot as u64 * t.slot_bytes >= t.bytes || bytes.len() as u64 > t.slot_bytes {
                        continue;
                    }
                    bytes.resize(bytes.len().next_multiple_of(4), 0);
                    match &t.texture {
                        Some(texture) => crate::gl::write_texels(&self.queue, texture, slot as u64 * t.slot_bytes / 16, &bytes),
                        None => self.queue.write_buffer(&t.buffer, slot as u64 * t.slot_bytes, &bytes),
                    }
                }
                _ => {}
            }
        }
        let mut touched: Vec<u32> = Vec::with_capacity(slots.len());
        for (i, inst) in slots {
            self.mirror[i as usize] = inst;
            touched.push(i);
        }
        if self.gl {
            return;
        }
        touched.sort_unstable();
        touched.dedup();
        let mut staged: Vec<crate::cull::Instance> = Vec::new();
        let mut runs: Vec<(u64, u64, u64)> = Vec::new();
        let mut n = 0;
        while n < touched.len() {
            let start = touched[n];
            let mut end = start;
            while n + 1 < touched.len() && touched[n + 1] - end <= CLUSTER_GAP {
                n += 1;
                end = touched[n];
            }
            n += 1;
            let run = &self.mirror[start as usize..=end as usize];
            runs.push((staged.len() as u64 * record, start as u64 * record, run.len() as u64 * record));
            staged.extend_from_slice(run);
        }
        if runs.is_empty() {
            return;
        }
        let bytes: &[u8] = cast_slice(&staged);
        if self.instance_changes.size() < bytes.len() as u64 {
            self.instance_changes = changes_buffer(&self.device, (bytes.len() as u64).next_power_of_two());
        }
        self.queue.write_buffer(&self.instance_changes, 0, bytes);
        let mut enc = self.device.create_command_encoder(&Default::default());
        for (from, to, bytes) in runs {
            enc.copy_buffer_to_buffer(&self.instance_changes, from, &self.buffers.instances, to, bytes);
        }
        self.queue.submit([enc.finish()]);
    }

    pub fn set_places(&mut self, places: Vec<(usize, [f32; 3], f32)>) {
        self.places = places;
    }

    pub fn rewrite_mesh(&mut self, mesh: usize, vertices: &[crate::batches::Vertex], full: u32, coarse: &[(f32, u32, u32)]) {
        let Some(c) = self.batches.coarse.iter_mut().find(|c| c.mesh == mesh) else { return };
        let base = self.batches.list[c.batch].base_vertex as u64;
        self.queue.write_buffer(&self.buffers.vertices, base * std::mem::size_of::<crate::batches::Vertex>() as u64, cast_slice(vertices));
        let first = c.levels[0].1;
        c.levels = std::iter::once((0.0, first, full)).chain(coarse.iter().map(|&(e, from, count)| (e, first + from, count))).collect();
    }

    fn args_for(&self, cam: &Camera) -> Vec<u32> {
        let mut args = self.args_template.clone();
        let (eye, px) = (glam::Vec3::new(cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]), cam.px_per_m());
        for c in &self.batches.coarse {
            let near = self.places.iter().filter(|p| p.0 == c.mesh).map(|p| glam::Vec3::from(p.1).distance(eye) - p.2).fold(f32::MAX, f32::min);
            if near == f32::MAX {
                continue;
            }
            let (_, first, count) = c.levels[props::level_for(c.levels[1..].iter().map(|l| l.0), near, px)];
            (args[c.batch * 5], args[c.batch * 5 + 2]) = (count, first);
        }
        args
    }

    pub fn set_motion(&self, motion: Option<Motion>) {
        if let Some(post) = &self.post {
            post.set_motion(&self.queue, &motion.unwrap_or(Motion::STILL));
        }
    }

    pub fn set_mirror(&mut self, camera: Option<Camera>, cfg: crate::mirror::Config) {
        self.mirror_cam = camera;
        self.mirror_cfg = cfg;
    }

    pub fn take_photo(&mut self, cell: usize, camera: Camera) {
        self.photo = Some((cell, camera));
    }

    pub fn photos(&self) -> Option<&wgpu::TextureView> {
        self.photos.as_ref().map(|s| s.view())
    }

    fn draw_photo(&mut self) {
        self.photo_drawn = false;
        let Some((cell, camera)) = self.photo.take() else { return };
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.upload_scene(&camera, ui::PHOTO_PX[1] as u32, &mut enc);
        self.photo_drawn = true;
        let hidden = self.car.as_mut().map(|c| (std::mem::take(&mut c.body_hidden), std::mem::take(&mut c.wheels_hidden)));
        let sheet = self.photos.take().unwrap_or_else(|| crate::photos::Sheet::new(&self.device));
        self.draw_scene(&mut sheet.pass(&mut enc, cell), &camera.view_proj, false);
        self.photos = Some(sheet);
        if let (Some(car), Some((body, wheels))) = (self.car.as_mut(), hidden) {
            (car.body_hidden, car.wheels_hidden) = (body, wheels);
        }
        self.queue.submit([enc.finish()]);
    }

    fn upload_scene(&mut self, camera: &Camera, target_height: u32, enc: &mut wgpu::CommandEncoder) {
        let cam = self.with_info(camera, target_height);
        self.queue.write_buffer(&self.buffers.camera, 0, cast_slice(&[cam]));
        let mut args = self.args_for(&cam);
        if self.gl {
            self.culled.run(&self.mirror, self.high_water as usize, &cam, &mut args);
            if !self.culled.instances.is_empty() {
                self.queue.write_buffer(&self.buffers.gl_instances, 0, cast_slice(&self.culled.instances));
            }
            self.words = args;
        } else {
            self.queue.write_buffer(&self.buffers.args, 0, cast_slice(&args));
        }
        if let (Some(pipeline), Some(bg), true) = (&self.cull_pipeline, &self.cull_bg, self.high_water > 0) {
            let starts_frame = self.gpu_timer.as_ref().filter(|_| !self.mirror_drawn && !self.photo_drawn).map(|t| t.frame_start(enc));
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: starts_frame });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(self.high_water.div_ceil(64), 1, 1);
        }
        if let Some(sky) = &self.sky {
            sky.set_camera(&self.queue, &cam, self.sky_fog, 1.0);
        }
        if let Some(sky) = &self.night_sky {
            sky.set_camera(&self.queue, &cam, self.sky_fog, self.night_mix);
        }
        let headlights = self.car.as_ref().map_or_else(Default::default, |c| {
            let flash = self.effects.as_ref().map_or_else(Default::default, |fx| fx.fx.flash(c.light.world));
            c.headlights(flash)
        });
        self.materials.set_headlights(&headlights);
        if let Some(props) = &mut self.props {
            props.upload(&self.queue, &cam, headlights);
        }
        let eye = [cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]];
        for car in self.car.iter().chain(&self.ghost).chain(self.players.iter().map(|(_, c)| c).filter(|c| c.visible)) {
            car.upload(&self.queue, &cam.view_proj, eye, &headlights);
        }
        if let Some(cockpit) = self.cockpit.as_ref().filter(|c| c.visible) {
            cockpit.upload(&self.queue, &cam.view_proj, eye, &Default::default());
        }
        let mut bodies: Vec<_> = self.car.iter().chain(&self.ghost).chain(self.players.iter().map(|(_, c)| c)).filter(|c| c.visible).filter_map(Car::body_box).collect();
        bodies.sort_by(|a, b| a.distance(eye.into()).total_cmp(&b.distance(eye.into())));
        self.materials.set_body_boxes(&bodies);
        self.materials.flush(&self.queue);
        let nearest_ghost_m = self
            .ghost
            .iter()
            .chain(self.players.iter().map(|(_, c)| c))
            .filter(|c| c.visible)
            .map(|c| glam::Vec3::from_slice(&c.pose[9..]))
            .filter(|&centre| cam.sees(centre, GHOST_REACH_M))
            .map(|centre| centre.distance(eye.into()))
            .reduce(f32::min);
        if let Some(fx) = &mut self.effects {
            let light = self.car.as_ref().map(|c| c.light).unwrap_or_default();
            fx.fx.no_dust = bodies;
            fx.fx.nearest_ghost_m = nearest_ghost_m;
            fx.upload(&self.queue, &cam, &light, &headlights);
        }
        if let Some(labels) = &mut self.labels {
            labels.upload(&self.queue, &cam.view_proj, [cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]]);
        }
    }

    fn draw_scene(&self, pass: &mut wgpu::RenderPass<'_>, view_proj: &[[f32; 4]; 4], main: bool) {
        let (day_draws, night_draws) = self.sky_draws();
        if let (Some(sky), true) = (&self.sky, day_draws) {
            sky.draw(pass);
        }
        if let (Some(sky), true) = (&self.night_sky, night_draws) {
            sky.draw(pass);
        }
        pass.set_bind_group(2, &self.materials.bind_group, &[]);
        pass.set_index_buffer(self.buffers.indices.slice(..), wgpu::IndexFormat::Uint32);
        let mut current: Option<Pipe> = None;
        for (b, batch) in self.batches.list.iter().enumerate() {
            let visible = self.words[b * 5 + 1];
            if self.gl && visible == 0 {
                continue;
            }
            if current != Some(batch.pipe) {
                pass.set_pipeline(&self.pipelines[batch.pipe as usize]);
                current = Some(batch.pipe);
            }
            match batch.kind {
                Kind::Mesh => pass.set_bind_group(0, &self.draw_bg, &[]),
                Kind::Terrain(level) => pass.set_bind_group(0, &self.terrain_bgs[level as usize], &[]),
            }
            pass.set_bind_group(1, &self.batch_bg, &[b as u32 * 256]);
            if self.gl {
                let (count, first) = (self.words[b * 5], self.words[b * 5 + 2]);
                let from = self.culled.first[b] as u64 * crate::gl::GL_INSTANCE_BYTES;
                let instances = self.buffers.gl_instances.slice(from..from + visible as u64 * crate::gl::GL_INSTANCE_BYTES);
                match batch.kind {
                    Kind::Mesh => {
                        pass.set_vertex_buffer(0, self.buffers.vertices.slice(..));
                        pass.set_vertex_buffer(1, instances);
                    }
                    Kind::Terrain(_) => pass.set_vertex_buffer(0, instances),
                }
                pass.draw_indexed(first..first + count, 0, 0..visible);
            } else {
                pass.draw_indexed_indirect(&self.buffers.args, b as u64 * 20);
            }
        }
        if let Some(props) = &self.props {
            props.draw(pass);
        }
        if let Some(labels) = &self.labels {
            labels.draw(pass);
        }
        if let Some(car) = &self.car {
            car.draw(pass);
        }
        if let Some(fx) = &self.effects {
            fx.draw_behind_ghosts(pass);
        }
        if let Some(g) = &self.ghost {
            g.draw(pass);
        }
        for (_, p) in &self.players {
            p.draw(pass);
        }
        if let Some(fx) = &self.effects {
            fx.draw_before_ghosts(pass);
        }
        if main {
            if let Some(c) = &self.cockpit {
                c.draw(pass);
            }
        }
        if let Some(car) = &self.car {
            car.draw_flares(pass);
        }
        if let Some(g) = &self.ghost {
            g.draw_flares(pass);
        }
        for (_, p) in &self.players {
            p.draw_flares(pass);
        }
        if main {
            if let Some(debug) = &self.debug {
                debug.draw(&self.queue, view_proj, pass);
            }
        }
    }

    pub fn change(&mut self, changes: Vec<InstanceChange>) {
        self.stream.push(changes);
    }

    pub fn frame(&mut self, camera: &Camera, changes: &[InstanceChange], enc: &mut wgpu::CommandEncoder) {
        self.stream.push(changes.to_vec());
        let taken = self.stream.take();
        self.apply_all(taken);
        self.mirror_drawn = false;
        self.draw_photo();
        if let Some(mcam) = self.mirror_cam {
            let rect = self.mirror_cfg.rect([self.color.width(), self.color.height()]);
            self.mirror_pass.prepare(&self.device, rect);
            let mut menc = self.device.create_command_encoder(&Default::default());
            self.upload_scene(&mcam, rect[3], &mut menc);
            if let Some((color_view, depth_view)) = self.mirror_pass.views() {
                self.mirror_drawn = true;
                {
                    let mut pass = menc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("mirror scene"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: color_view,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: depth_view,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    self.draw_scene(&mut pass, &mcam.view_proj, false);
                }
                self.queue.submit([menc.finish()]);
            }
        }
        self.upload_scene(camera, self.color.height(), enc);
        {
            let mut pass = self.begin_main_pass(enc);
            self.draw_scene(&mut pass, &camera.view_proj, true);
        }
        if let Some(post) = &self.post {
            let cars = || self.car.iter().chain(&self.ghost).chain(self.players.iter().map(|(_, c)| c)).filter(|c| c.visible);
            let dazzles = cars().flat_map(|c| crate::glare::dazzles(&c.lamps, &c.pose, c.light.world, camera)).collect();
            let look = cars().next().map(|c| c.lamps.look).unwrap_or_default();
            self.glares = post.set_glare(&self.queue, dazzles, &look);
            post.run(enc, &self.color_view);
        }
        if self.mirror_drawn {
            self.mirror_pass.composite(&self.queue, enc, &self.color_view, [self.color.width(), self.color.height()], self.mirror_cfg.away);
        }
        if self.stats_on {
            self.stats_camera = Some(self.with_info(camera, self.color.height()));
            if !self.gl {
                let size = (self.args_template.len() as u64 * 4).max(4);
                let rb = self.stats.get_or_insert_with(|| Readback::new(staging(&self.device, size)));
                if rb.take_copy_slot() {
                    enc.copy_buffer_to_buffer(&self.buffers.args, 0, &rb.buf, 0, size);
                }
            }
        }
    }

    fn sky_draws(&self) -> (bool, bool) {
        let both = self.night_sky.is_some();
        (self.night_mix < 1.0 || !both, both && self.night_mix > 0.0)
    }

    pub fn poll_stats(&self) -> Option<FrameStats> {
        let words = if self.gl { self.words.clone() } else { self.stats.as_ref()?.poll(&self.device)? };
        let mut rows = self.batch_rows(&words);
        if self.sky.is_some() {
            let (day, night) = self.sky_draws();
            add(&mut rows, "sky", (0, 0), 1, 1, day as u32 + night as u32);
        }
        if let Some(p) = &self.props {
            p.stats(&mut rows);
        }
        if let Some(l) = &self.labels {
            let n = l.draw_calls() as u32;
            add(&mut rows, "sign text", (0, 0), n as u64, l.tris(), n);
        }
        for c in self.car.iter().chain(&self.ghost).filter(|c| c.visible) {
            c.stats(&mut rows);
        }
        for (_, c) in self.players.iter().filter(|(_, c)| c.visible) {
            let mut own = Vec::new();
            c.stats(&mut own);
            add(&mut rows, "player ghosts", (0, 0), 1, own.iter().map(|r| r.tris).sum(), own.iter().map(|r| r.draws).sum());
        }
        if let Some(f) = &self.effects {
            f.stats(&mut rows);
        }
        let (tris, draws) = (rows.iter().map(|r| r.tris).sum::<u64>(), rows.iter().map(|r| r.draws).sum::<u32>());
        if let Some(c) = self.cockpit.as_ref().filter(|c| c.visible) {
            c.stats(&mut rows);
        }
        if let Some(d) = &self.debug {
            d.stats(&mut rows);
        }
        if self.post.is_some() {
            add(&mut rows, "post process", (0, 0), 1, 1, 1);
            add(&mut rows, "headlight glare", (0, 0), self.glares as u64, 0, 0);
        }
        if self.mirror_drawn {
            add(&mut rows, "mirror", (0, 0), 1, tris + 2, draws + 1);
        }
        if self.photo_drawn {
            add(&mut rows, "ticket photo", (0, 0), 1, tris, draws);
        }
        Some(tally(&self.batches.list, &words, rows))
    }

    fn batch_rows(&self, words: &[u32]) -> Vec<Row> {
        const TERRAIN: usize = 4;
        const TREE_LEVELS: usize = crate::batches::SHEET_LEVELS;
        let mut rows = Vec::new();
        let (mut tree, mut cover) = ([0u64; TREE_LEVELS], [0u64; 2]);
        if let Some(cam) = &self.stats_camera {
            let (eye, y) = (glam::Vec3::new(cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]), cam.px_per_m());
            let sheet = self.sheet_height as f32;
            for r in self.mirror.iter().filter(|r| r.draw_distance > 0.0) {
                let batch = &self.batches.list[(r.mesh_id & 0xFF_FFFF) as usize];
                if !matches!(batch.pipe, Pipe::Tree | Pipe::Cover) {
                    continue;
                }
                let c = glam::Vec3::from(r.center());
                let d = c.distance(eye);
                if d > r.draw_distance || !cam.sees(c, cam.pos_radius[3]) {
                    continue;
                }
                if batch.pipe == Pipe::Cover {
                    cover[(r.custom > 0.5) as usize] += 1;
                } else {
                    let height = glam::Vec3::new(r.rows[0][1], r.rows[1][1], r.rows[2][1]).length();
                    let level = (sheet / (height * y / d.max(1.0))).log2().round().clamp(0.0, TREE_LEVELS as f32 - 1.0);
                    tree[level as usize] += 1;
                }
            }
        }
        for (b, batch) in self.batches.list.iter().enumerate() {
            let (count, indices, first) = (words[b * 5 + 1] as u64, words[b * 5], words[b * 5 + 2]);
            let tris = indices as u64 / 3 * count;
            match (batch.kind, batch.pipe) {
                (Kind::Terrain(l), _) => add(&mut rows, "terrain", (l as usize, TERRAIN), count, tris, 1),
                (_, Pipe::Tree) => add(&mut rows, "trees", (0, 0), count, tris, 1),
                (_, Pipe::Cover) => add(&mut rows, "ground cover", (0, 0), count, tris, 1),
                _ if self.batches.row_names.iter().any(|n| n.0 == b) => {
                    let name = self.batches.row_names.iter().find(|n| n.0 == b).map_or("", |n| n.1);
                    add(&mut rows, name, (0, 0), count, tris, count as u32);
                }
                _ => {
                    let coarse = self.batches.coarse.iter().find(|c| c.batch == b);
                    let level = coarse.and_then(|c| c.levels.iter().position(|l| (l.1, l.2) == (first, indices))).unwrap_or(0);
                    add(&mut rows, "buildings", (level, 1 + crate::props::PART_ERRORS_M.len()), count, tris, 1);
                }
            }
        }
        for r in &mut rows {
            match r.name {
                "trees" => r.lods = tree.to_vec(),
                "ground cover" => r.lods = cover.to_vec(),
                _ => {}
            }
        }
        rows
    }

    pub async fn read_counts(&self) -> Vec<u32> {
        if self.gl {
            return (0..self.batches.list.len()).map(|b| self.words[b * 5 + 1]).collect();
        }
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

//! The `Renderer`: builds and warms pipelines at boot, then each frame uploads within budget, culls on the GPU and draws the batches.

use crate::batches::{Assets, Batches, Kind, Pipe};
use crate::buffers::Buffers;
use crate::car::{Car, CarSource};
use crate::cull::Camera;
use crate::effects::EffectsPass;
use crate::post::{Grade, Post};
use crate::props::{Props, PropsSource};
use crate::sky::Sky;
use crate::material::Materials;
use crate::probe::{read_back, staging};
use crate::stats::{add, tally, FrameStats, Readback, Row};
use crate::stream::{InstanceChange, Stream};
use crate::texture::upload_rgba8;
use bytemuck::{cast_slice, Zeroable};

pub(crate) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Depth is reversed (1 at the near plane, 0 at the far one, compared with Greater) so a float depth buffer keeps its precision at distance and thin decals do not z-fight.
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Config {
    pub width: u32,
    pub height: u32,
    pub max_instances: u32,
    pub upload_budget_bytes: usize,
    /// Cull on the CPU and draw without storage buffers, compute or indirect draws (`Gpu::gl`).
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
    args_template: Vec<u32>,
    high_water: u32,
    mirror: Vec<crate::cull::Instance>,
    cull_pipeline: Option<wgpu::ComputePipeline>,
    cull_bg: Option<wgpu::BindGroup>,
    gl: bool,
    culled: crate::gl::Culled,
    /// GL path: the last frame's draw records (five words per batch, the second the visible count), standing in for the GPU's args buffer.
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
    night: bool,
    sky_fog: [f32; 4],
    car: Option<Car>,
    ghost: Option<Car>,
    /// Other players' cars, drawn see-through like the pace ghost.
    players: Vec<(String, Car)>,
    /// The cockpit camera's interior, posed at the eye; hidden unless that camera is in use.
    cockpit: Option<Car>,
    props: Option<Props>,
    effects: Option<EffectsPass>,
    labels: Option<crate::labels::LabelPass>,
    post: Option<Post>,
    debug: Option<crate::debug::DebugPass>,
    /// Set while the P overlay's perf page is up: each frame then copies the draw arguments for `poll_stats` when no read is in flight.
    pub stats_on: bool,
    stats: Option<Readback>,
    stats_camera: Option<Camera>,
    sheet_height: i64,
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

/// Instance slots closer than this go up in one write, the gap re-sent from the mirror.
const CLUSTER_GAP: u32 = 64;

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

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets) -> Result<Renderer, String> {
        Renderer::with_config(device, queue, assets, Config::default())
    }

    pub fn with_config(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets, cfg: Config) -> Result<Renderer, String> {
        let (batches, vertices, indices) = Batches::build(assets, cfg.gl)?;
        let buffers = Buffers::new(device, assets, &batches, &vertices, &indices, cfg.max_instances, cfg.gl)?;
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
            let bgl = group("cull", &[layout_entry(0, compute, uniform, false), layout_entry(1, compute, ro, false), layout_entry(2, compute, rw, false), layout_entry(3, compute, rw, false)]);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cull"),
                layout: &bgl,
                entries: &[bind(0, &buffers.camera), bind(1, &buffers.instances), bind(2, &buffers.visible), bind(3, &buffers.args)],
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
                    size: wgpu::BufferSize::new(16), // WebGL needs uniforms in multiples of 16 bytes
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
            night: false,
            sky_fog: [0.0; 4],
            car: None,
            ghost: None,
            players: Vec::new(),
            cockpit: None,
            props: None,
            effects: None,
            labels: None,
            post: None,
            debug: None,
            stats_on: false,
            stats: None,
            stats_camera: None,
            sheet_height: assets.material.layers.first().map_or(512, |s| s[0].height as i64),
        };
        renderer.warm();
        Ok(renderer)
    }

    /// One tiny offscreen draw per pipeline, so no driver compiles anything mid-game.
    fn warm(&mut self) {
        let mut enc = self.device.create_command_encoder(&Default::default());
        if let (Some(pipeline), Some(bg)) = (&self.cull_pipeline, &self.cull_bg) {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        {
            let mut pass = self.begin_main_pass(&mut enc);
            // The GL path links its level pipelines when they are made and has no vertex-less draws to warm them with.
            if !self.gl {
                pass.set_bind_group(0, &self.draw_bg, &[]);
                pass.set_bind_group(1, &self.batch_bg, &[0]);
                pass.set_bind_group(2, &self.materials.bind_group, &[]);
                for p in &self.pipelines {
                    pass.set_pipeline(p);
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some(props) = &self.props {
                props.draw(&mut pass);
            }
            if let Some(car) = &self.car {
                car.draw(&mut pass);
                car.draw_flares(&mut pass);
            }
        }
        self.queue.submit([enc.finish()]);
    }

    fn begin_main_pass<'a>(&'a self, enc: &'a mut wgpu::CommandEncoder) -> wgpu::RenderPass<'a> {
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.post.as_ref().map_or(&self.color_view, |p| p.view()),
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }

    /// Replaces the material numbers (see `params.rs`), e.g. the clock the tree sway reads.
    pub fn set_params(&self, params: &[[f32; 4]]) {
        self.materials.set_params(&self.queue, params);
        if let Some(props) = &self.props {
            props.set_params(params);
        }
    }

    /// Draws the panorama behind the level; call again to swap it (weather).
    pub fn set_sky(&mut self, panorama: &assets::texture::Texture) -> Result<(), String> {
        self.sky = Some(Sky::new(&self.device, &self.queue, panorama)?);
        Ok(())
    }

    /// A second panorama that `set_sky_look` can swap in.
    pub fn set_night_sky(&mut self, panorama: &assets::texture::Texture) -> Result<(), String> {
        self.night_sky = Some(Sky::new(&self.device, &self.queue, panorama)?);
        Ok(())
    }

    /// Which panorama the weather wants, and the fog colour and cover laid over it.
    pub fn set_sky_look(&mut self, night: bool, fog: [f32; 4]) {
        (self.night, self.sky_fog) = (night, fog);
    }

    /// Adds the hand-built props (fences, hedges, log piles, beacons) to every frame.
    pub fn set_props(&mut self, source: &PropsSource) -> Result<(), String> {
        self.props = Some(Props::new(&self.device, &self.queue, source)?);
        Ok(())
    }

    /// Poses the spectators drawn from `PropsSource::crowd`; see `Props::set_crowd`.
    pub fn set_crowd(&mut self, rows: &[Vec<f32>]) {
        if let Some(props) = &mut self.props {
            props.set_crowd(&self.queue, rows);
        }
    }

    /// Hides the for-sale cars of `PropsSource::stock` marked in `hidden`.
    pub fn set_stock_hidden(&mut self, hidden: &[bool]) {
        if let Some(props) = &mut self.props {
            props.set_stock_hidden(hidden);
        }
    }

    /// Places the sat-nav arrow drawn from `PropsSource::arrow`, or hides it.
    pub fn set_arrow(&mut self, rows: Option<[f32; 12]>) {
        if let Some(props) = &mut self.props {
            props.set_arrow(&self.queue, rows);
        }
    }

    /// Stands the sat nav's column of light on the destination, or hides it.
    pub fn set_beam(&mut self, foot: Option<[f32; 3]>) {
        if let Some(props) = &mut self.props {
            props.set_beam(&self.queue, foot);
        }
    }

    /// Lays the racing line along `points`; empty hides it.
    pub fn set_racing_line(&mut self, chevrons: &[crate::props::Chevron]) {
        if let Some(props) = &mut self.props {
            props.set_racing_line(&self.queue, chevrons);
        }
    }

    /// Stretches a tape between each pair of ground points and stands a coin at each coin point; empty hides them.
    pub fn set_tape(&mut self, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        if let Some(props) = &mut self.props {
            props.set_tape(&self.queue, tapes, coins, seconds);
        }
    }

    /// Adds the car to every frame; pose it through `car_mut`.
    pub fn set_car(&mut self, source: &CarSource) -> Result<(), String> {
        self.car = Some(Car::new(&self.device, &self.queue, source)?);
        self.warm();
        Ok(())
    }

    /// A see-through car drawn after everything solid (the stage's pace ghost); `None` removes it.
    pub fn set_ghost(&mut self, source: Option<&CarSource>, alpha: f32) -> Result<(), String> {
        self.ghost = source.map(|s| Car::ghost(&self.device, &self.queue, s, alpha)).transpose()?;
        Ok(())
    }

    /// Builds the cockpit interior (`cockpit::source`), hidden until shown.
    pub fn set_cockpit(&mut self) -> Result<(), String> {
        let mut c = Car::new(&self.device, &self.queue, &crate::cockpit::source())?;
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

    /// Shows another player's car as a see-through ghost under `id`; `None` removes it.
    pub fn set_player_ghost(&mut self, id: &str, source: Option<&CarSource>, alpha: f32) -> Result<(), String> {
        self.players.retain(|(i, _)| i != id);
        if let Some(s) = source {
            self.players.push((id.to_string(), Car::ghost(&self.device, &self.queue, s, alpha)?));
        }
        Ok(())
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

    /// Puts `signs` on the world as real text drawn with the scene; replaces the previous set.
    pub fn set_signs(&mut self, font: &ui::FontMetrics, signs: &[crate::labels::Sign]) {
        self.labels = (!signs.is_empty()).then(|| crate::labels::LabelPass::new(&self.device, &self.queue, font, signs));
    }

    /// The debug view's see-through triangles and lines for the coming frames; `None` draws nothing.
    pub fn set_debug(&mut self, shapes: Option<(&[crate::debug::DebugVertex], &[crate::debug::DebugVertex])>) {
        match shapes {
            Some((triangles, lines)) => self.debug.get_or_insert_with(|| crate::debug::DebugPass::new(&self.device)).set(&self.queue, triangles, lines),
            None => self.debug = None,
        }
    }

    /// Adds dust, tyre marks and rain to every frame; feed it through `effects_mut`.
    pub fn set_effects(&mut self) {
        self.effects = Some(EffectsPass::new(&self.device));
    }

    pub fn effects_mut(&mut self) -> Option<&mut EffectsPass> {
        self.effects.as_mut()
    }

    /// Re-makes the colour, depth and post targets at `size`; whoever shows `color_view` must rebind it.
    pub fn resize(&mut self, size: (u32, u32)) {
        if size == (self.color.width(), self.color.height()) || size.0 == 0 || size.1 == 0 {
            return;
        }
        (self.color, self.color_view, self.depth_view) = frame_targets(&self.device, size);
        if let Some(p) = &mut self.post {
            p.resize(&self.device, size);
        }
    }

    /// Runs the PS1 grade and dither over every frame; `virtual_resolution` is the dither grid, not a render size.
    pub fn set_post(&mut self, virtual_resolution: [f32; 2], grade: &Grade) {
        match &self.post {
            Some(p) => p.set(&self.queue, virtual_resolution, grade),
            None => {
                let size = (self.color.width(), self.color.height());
                self.post = Some(Post::new(&self.device, &self.queue, size, virtual_resolution, grade));
            }
        }
    }

    /// Hook for the UI: runs `draw` in a pass over the finished frame (after `Post`), at the renderer's logical size, keeping what is there.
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

    /// The last frame's colour as tightly packed RGBA8 rows.
    pub async fn read_color(&self) -> Vec<u8> {
        let (w, h) = (self.color.width() as usize, self.color.height() as usize);
        let row = (w * 4).next_multiple_of(256);
        let read = staging(&self.device, (row * h) as u64);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.color, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(h as u32) },
            },
            wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let bytes = read_back(&self.device, &read).await;
        (0..h).flat_map(|y| bytes[y * row..y * row + w * 4].iter().copied()).collect()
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

    /// Applies one frame's changes; instance slots that sit side by side go up in a single write, because thousands of tiny writes cost far more than the bytes.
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
        let mut n = 0;
        while n < touched.len() {
            let start = touched[n];
            let mut end = start;
            while n + 1 < touched.len() && touched[n + 1] - end <= CLUSTER_GAP {
                n += 1;
                end = touched[n];
            }
            n += 1;
            self.queue.write_buffer(&self.buffers.instances, start as u64 * record, cast_slice(&self.mirror[start as usize..=end as usize]));
        }
    }

    /// Where each mesh with `coarse` levels stands, as (mesh, centre, radius); one not listed draws in full.
    pub fn set_places(&mut self, places: Vec<(usize, [f32; 3], f32)>) {
        self.places = places;
    }

    /// Replaces the vertices of a mesh built with room for them and with `coarse` levels: the first `full` are full detail, each of `coarse` is (error, first vertex, count).
    /// Its finest index list must count straight up from 0.
    pub fn rewrite_mesh(&mut self, mesh: usize, vertices: &[crate::batches::Vertex], full: u32, coarse: &[(f32, u32, u32)]) {
        let Some(c) = self.batches.coarse.iter_mut().find(|c| c.mesh == mesh) else { return };
        let base = self.batches.list[c.batch].base_vertex as u64;
        self.queue.write_buffer(&self.buffers.vertices, base * std::mem::size_of::<crate::batches::Vertex>() as u64, cast_slice(vertices));
        let first = c.levels[0].1;
        c.levels = std::iter::once((0.0, first, full)).chain(coarse.iter().map(|&(e, from, count)| (e, first + from, count))).collect();
    }

    /// The indirect args with each such mesh's index range set for its distance.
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

    /// Records this frame's uploads, the cull pass and the main pass into `enc`; the caller submits it.
    pub fn frame(&mut self, camera: &Camera, changes: &[InstanceChange], enc: &mut wgpu::CommandEncoder) {
        self.stream.push(changes);
        let taken = self.stream.take();
        self.apply_all(taken);
        let mut cam = *camera;
        cam.info[0] = self.buffers.capacity;
        cam.info[1] = self.batch_count();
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
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(self.high_water.div_ceil(64), 1, 1);
        }
        let sky = self.night_sky.as_ref().filter(|_| self.night).or(self.sky.as_ref());
        if let Some(sky) = sky {
            sky.set_camera(&self.queue, &cam, self.sky_fog);
        }
        let headlights = self.car.as_ref().map_or_else(Default::default, |c| c.headlights());
        self.materials.set_headlights(&self.queue, &headlights);
        if let Some(props) = &mut self.props {
            props.upload(&self.queue, &cam, headlights);
        }
        for car in self.car.iter().chain(&self.ghost).chain(self.players.iter().map(|(_, c)| c).filter(|c| c.visible)).chain(self.cockpit.iter().filter(|c| c.visible)) {
            car.upload(&self.queue, &cam.view_proj, [cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]]);
        }
        if let Some(fx) = &mut self.effects {
            let light = self.car.as_ref().map(|c| c.light).unwrap_or_default();
            fx.upload(&self.queue, &cam.view_proj, [cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]], &light, &headlights);
        }
        if let Some(labels) = &mut self.labels {
            labels.upload(&self.queue, &cam.view_proj, [cam.pos_radius[0], cam.pos_radius[1], cam.pos_radius[2]]);
        }
        let mut pass = self.begin_main_pass(enc);
        if let Some(sky) = self.night_sky.as_ref().filter(|_| self.night).or(self.sky.as_ref()) {
            sky.draw(&mut pass);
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
            props.draw(&mut pass);
        }
        if let Some(labels) = &self.labels {
            labels.draw(&mut pass);
        }
        if let Some(car) = &self.car {
            car.draw(&mut pass);
        }
        // Smoke, flames and rain leave no depth, so anything solid drawn after them would paint over them.
        if let Some(fx) = &self.effects {
            fx.draw(&mut pass);
        }
        if let Some(g) = &self.ghost {
            g.draw(&mut pass);
        }
        for (_, p) in &self.players {
            p.draw(&mut pass);
        }
        // Last of the solid things: nothing in the world stands between the eye and the dash.
        if let Some(c) = &self.cockpit {
            c.draw(&mut pass);
        }
        if let Some(car) = &self.car {
            car.draw_flares(&mut pass);
        }
        if let Some(debug) = &self.debug {
            debug.draw(&self.queue, &cam.view_proj, &mut pass);
        }
        drop(pass);
        if let Some(post) = &self.post {
            post.run(enc, &self.color_view);
        }
        if self.stats_on {
            self.stats_camera = Some(cam);
            if !self.gl {
                let size = (self.args_template.len() as u64 * 4).max(4);
                let rb = self.stats.get_or_insert_with(|| Readback::new(staging(&self.device, size)));
                if rb.take_copy_slot() {
                    enc.copy_buffer_to_buffer(&self.buffers.args, 0, &rb.buf, 0, size);
                }
            }
        }
    }

    /// The stats of a frame drawn a few frames ago once its read-back lands, else `None`; call once a frame after the frame is submitted.
    pub fn poll_stats(&self) -> Option<FrameStats> {
        let words = if self.gl { self.words.clone() } else { self.stats.as_ref()?.poll(&self.device)? };
        let mut rows = self.batch_rows(&words);
        if self.sky.is_some() {
            add(&mut rows, "sky", (0, 0), 1, 1, 1);
        }
        if let Some(p) = &self.props {
            p.stats(&mut rows);
        }
        if let Some(l) = &self.labels {
            let n = l.draw_calls() as u32;
            add(&mut rows, "sign text", (0, 0), n as u64, l.tris(), n);
        }
        for c in self.car.iter().chain(&self.ghost).chain(&self.cockpit).filter(|c| c.visible) {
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
        if let Some(d) = &self.debug {
            d.stats(&mut rows);
        }
        if self.post.is_some() {
            add(&mut rows, "post process", (0, 0), 1, 1, 1);
        }
        // The batches are counted by `tally`; the rest comes from the rows.
        let batched: u32 = self.batches.list.len() as u32;
        let extra = rows.iter().map(|r| r.draws).sum::<u32>().saturating_sub(batched);
        let mut stats = tally(&self.batches.list, &words, extra);
        stats.rows = rows;
        Some(stats)
    }

    /// Rows for what the batches draw. Trees and ground cover pick their level in the shader, so their split is worked out again here.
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
                if d > r.draw_distance || cam.planes.iter().any(|p| p[0] * c.x + p[1] * c.y + p[2] * c.z + p[3] < -cam.pos_radius[3]) {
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

    /// Visible instances per batch from the last submitted frame.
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

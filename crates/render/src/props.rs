//! Hand-built level props (fences, hedges, log piles, teleport beacons): world-space merged meshes drawn after the instanced level, a few draws in all.

use crate::cull::Camera;
use crate::frame::{COLOR, DEPTH};
use crate::texture::upload_rgba8;
use assets::texture::Texture;
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::Vec3;
use std::cell::Cell;
use std::f32::consts::TAU;

pub use props::{big_parts, clear_of_road, fences, log_pile, PropMesh, PropVertex, Surface, LOG_DETAIL, PART_ERRORS_M};
use props::{leaf_pixels, net_pixels, vertex, LOG_BASE_DARK, LOG_BASE_HEIGHT_M};

const BEACON_WIDTH: f32 = 1.5;
// Where the 1.5 m width drops under a pixel (565 × 1.5).
const BEACON_DRAW_M: f32 = 850.0;
const BEACON_DEPTH: f32 = 0.15;
const BEACON_BODY: f32 = 2.4;
const BEACON_TIP: f32 = 0.9;
const BEACON_HOVER: f32 = 2.2;
const BEACON_SPIN: f32 = 1.2;
const BEACON_BOB_M: f32 = 0.25;
const BEACON_BOB_HZ: f32 = 0.4;
// The sat nav's column of light over the destination.
const BEAM_RADIUS: f32 = 1.5;
const BEAM_HEIGHT: f32 = 400.0;
const BEAM_GLOW: [f32; 3] = [0.12, 0.114, 0.084];
const FRAME_BYTES: usize = 96 + 64 + 80;

/// Every beacon of one colour: an obelisk spinning and bobbing over each spot.
pub struct Beacons {
    pub tint: [f32; 3],
    pub spots: Vec<[f32; 3]>,
}

#[derive(Default)]
pub struct PropsSource {
    pub meshes: Vec<PropMesh>,
    pub beacons: Vec<Beacons>,
    /// One mesh per spectator model, feet at y 0; posed each frame by `Props::set_crowd`.
    pub crowd: Vec<Vec<PropVertex>>,
    /// The sat-nav arrow's mesh (one draw, one instance, posed by `Props::set_arrow`); empty for none.
    pub arrow: Vec<PropVertex>,
    /// For-sale cars in world space, one merged draw each; `Props::set_stock_hidden` drops the ones sold.
    pub stock: Vec<PropMesh>,
    pub atlases: Vec<Texture>,
}

const SURFACES: [Surface; 5] = [Surface::Leaf, Surface::Bark, Surface::Plain, Surface::Net, Surface::Crowd];

const CROWD_CAPACITY: usize = 1024;

fn obelisk(tint: [f32; 3]) -> Vec<PropVertex> {
    let (w, d) = (BEACON_WIDTH * 0.5, BEACON_DEPTH * 0.5);
    let top = [Vec3::new(-w, BEACON_BODY, -d), Vec3::new(w, BEACON_BODY, -d), Vec3::new(w, BEACON_BODY, d), Vec3::new(-w, BEACON_BODY, d)];
    let bot = [Vec3::new(-w, 0.0, -d), Vec3::new(w, 0.0, -d), Vec3::new(w, 0.0, d), Vec3::new(-w, 0.0, d)];
    let tip = Vec3::new(0.0, -BEACON_TIP, 0.0);
    let mut tris = vec![[top[0], top[1], top[2]], [top[0], top[2], top[3]]];
    for i in 0..4 {
        let j = (i + 1) % 4;
        tris.push([top[i], top[j], bot[j]]);
        tris.push([top[i], bot[j], bot[i]]);
        tris.push([bot[i], bot[j], tip]);
    }
    let light = Vec3::new(0.5, 0.7, 0.3).normalize();
    let mut out = Vec::new();
    for [a, b, c] in tris {
        let mut n = (b - a).cross(c - a).normalize();
        if n.dot(a - Vec3::new(0.0, BEACON_BODY * 0.5, 0.0)) <= 0.0 {
            n = -n;
        }
        let k = (n.dot(light) * 0.5 + 0.5).clamp(0.0, 1.0);
        let col = [tint[0] + 0.16 * k, tint[1] + 0.16 * k, tint[2] + 0.18 * k];
        for p in [a, b, c] {
            out.push(vertex(p, [0.0; 2], col));
        }
    }
    out
}

fn tube(sides: usize) -> Vec<PropVertex> {
    let at = |i: usize, y: f32| {
        let (s, c) = (i as f32 / sides as f32 * TAU).sin_cos();
        vertex(Vec3::new(c * BEAM_RADIUS, y, s * BEAM_RADIUS), [0.0; 2], BEAM_GLOW)
    };
    (0..sides).flat_map(|i| [at(i, 0.0), at(i + 1, 0.0), at(i + 1, BEAM_HEIGHT), at(i, 0.0), at(i + 1, BEAM_HEIGHT), at(i, BEAM_HEIGHT)]).collect()
}

/// Room for this many tape vertices (about 40 tapes of posts and sagging ribbon).
const TAPE_VERTS: usize = 16384;
const TAPE_RED: [f32; 3] = [0.85, 0.1, 0.08];
const TAPE_WHITE: [f32; 3] = [0.95, 0.95, 0.92];
const POST_COLOR: [f32; 3] = [0.35, 0.25, 0.15];
/// Ribbon width, stripe length, the gap between posts, the post's height and thickness, and how far the ribbon droops mid-span, in metres.
const TAPE_HEIGHT_M: f32 = 0.08;
const TAPE_STRIPE_M: f32 = 0.5;
const POST_GAP_M: f32 = 3.5;
const POST_HEIGHT_M: f32 = 1.1;
const POST_HALF_M: f32 = 0.03;
const TAPE_SAG_M: f32 = 0.15;

/// Posts across each pair of ground points with a red and white ribbon drooping between them; no collision.
/// Ground between the ends is taken as a straight line, fine for the few metres a junction road is wide.
fn tape_mesh(tapes: &[[[f32; 3]; 2]]) -> Vec<PropVertex> {
    let mut out = Vec::new();
    for t in tapes {
        let (a, b) = (Vec3::from(t[0]), Vec3::from(t[1]));
        let posts = ((b - a).length() / POST_GAP_M).ceil().max(1.0) as usize;
        let stripes = (((b - a).length() / posts as f32) / TAPE_STRIPE_M).ceil().max(1.0) as usize;
        if out.len() + (posts + 1) * 24 + posts * stripes * 6 > TAPE_VERTS {
            break;
        }
        let mut push = |pos: Vec3, c: [f32; 3], n: Vec3| {
            let mut pv = vertex(pos, [0.0; 2], c);
            pv.extra = n.to_array();
            out.push(pv);
        };
        for k in 0..=posts {
            let g = a + (b - a) * (k as f32 / posts as f32);
            for (dx, dz) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                let n = Vec3::new(dx, 0.0, dz);
                let side = Vec3::new(-dz, 0.0, dx) * POST_HALF_M;
                let (p, q) = (g + n * POST_HALF_M - side, g + n * POST_HALF_M + side);
                let up = Vec3::Y * POST_HEIGHT_M;
                for pos in [p, q, q + up, p, q + up, p + up] {
                    push(pos, POST_COLOR, n);
                }
            }
        }
        let top = |f: f32| {
            let span = f * posts as f32;
            let s = span.fract();
            let s = if span >= posts as f32 { 1.0 } else { s };
            a + (b - a) * f + Vec3::Y * (POST_HEIGHT_M - TAPE_SAG_M * 4.0 * s * (1.0 - s))
        };
        let n = posts * stripes;
        for i in 0..n {
            let (p, q) = (top(i as f32 / n as f32), top((i + 1) as f32 / n as f32));
            let c = if i % 2 == 0 { TAPE_RED } else { TAPE_WHITE };
            let down = Vec3::Y * -TAPE_HEIGHT_M;
            for pos in [p + down, q + down, q, p + down, q, p] {
                push(pos, c, Vec3::Y);
            }
        }
    }
    out
}

/// Room for the chevrons of the racing line ahead of the car, and their colours.
const LINE_VERTS: usize = 2048;
const LINE_COLOR: [f32; 3] = [0.95, 0.95, 0.95];
const BRAKE_COLOR: [f32; 3] = [1.0, 0.12, 0.08];
/// A chevron's half width, length and the thickness of its arms in metres, and how far a braking one rears up.
const CHEVRON_HALF_M: f32 = 0.45;
const CHEVRON_LEN_M: f32 = 0.7;
const CHEVRON_ARM_M: f32 = 0.28;
const CHEVRON_TILT: f32 = 0.7;

/// One chevron of the racing line: where its back edge sits, the way along the road (slope included), and how much it says brake (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chevron {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub brake: f32,
}

/// A V pointing along each chevron's way; braking turns it red and lifts its front.
fn line_mesh(chevrons: &[Chevron]) -> Vec<PropVertex> {
    let mut out = Vec::new();
    for c in chevrons.iter().take(LINE_VERTS / 12) {
        let along = Vec3::from(c.dir).normalize_or_zero();
        let side = along.cross(Vec3::Y).normalize_or_zero();
        let up = side.cross(along);
        let (sin, cos) = (c.brake * CHEVRON_TILT).sin_cos();
        let forward = along * cos + up * sin;
        let color = std::array::from_fn(|i| LINE_COLOR[i] + (BRAKE_COLOR[i] - LINE_COLOR[i]) * c.brake);
        let at = |x: f32, f: f32| Vec3::from(c.at) + side * x + forward * f;
        let (w, l, a) = (CHEVRON_HALF_M, CHEVRON_LEN_M, CHEVRON_ARM_M);
        let (tip, notch) = (at(0.0, l), at(0.0, l - a));
        for x in [-w, w] {
            let (front, back) = (at(x, a), at(x, 0.0));
            out.extend([tip, front, back, tip, back, notch].map(|pos| vertex(pos, [0.0; 2], color)));
        }
    }
    out
}

const COIN_GOLD: [f32; 3] = [0.95, 0.72, 0.15];
const COIN_RIM: [f32; 3] = [0.7, 0.5, 0.1];
/// A coin's radius and half thickness in metres, and its sides: 12 sides miss the circle by r × (1 − cos(π/12)) = 1.4 cm, under a pixel past 8 m.
const COIN_R_M: f32 = 0.35;
const COIN_HALF_M: f32 = 0.04;
const COIN_SIDES: usize = 12;
/// How fast coins turn about their upright axis, in radians a second.
const COIN_SPIN_RAD_S: f32 = 3.0;

/// A standing gold disc at each point, turned `angle` radians about the upright from facing x; no collision.
fn coin_mesh(coins: &[[f32; 3]], angle: f32, room: usize) -> Vec<PropVertex> {
    let turn = glam::Quat::from_rotation_y(angle);
    let mut out = Vec::new();
    let per = COIN_SIDES * 12;
    for c in coins.iter().take(room / per) {
        let c = Vec3::from(*c);
        let at = |i: usize| {
            let a = i as f32 / COIN_SIDES as f32 * std::f32::consts::TAU;
            Vec3::new(0.0, a.sin() * COIN_R_M, a.cos() * COIN_R_M)
        };
        let mut push = |pos: Vec3, col: [f32; 3], n: Vec3| {
            let mut pv = vertex(c + turn * pos, [0.0; 2], col);
            pv.extra = (turn * n).to_array();
            out.push(pv);
        };
        for i in 0..COIN_SIDES {
            let (p, q) = (at(i), at(i + 1));
            for (side, n) in [(COIN_HALF_M, Vec3::X), (-COIN_HALF_M, -Vec3::X)] {
                let o = Vec3::X * side;
                let tri = if side > 0.0 { [o, o + p, o + q] } else { [o, o + q, o + p] };
                for pos in tri {
                    push(pos, COIN_GOLD, n);
                }
            }
            let n = (p + q).normalize();
            let (f, b) = (Vec3::X * COIN_HALF_M, Vec3::X * -COIN_HALF_M);
            for pos in [p + b, q + b, q + f, p + b, q + f, p + f] {
                push(pos, COIN_RIM, n);
            }
        }
    }
    out
}

/// Appends the box-filtered mip chain after the base level, as Image.generate_mipmaps.
fn with_mips(name: &str, w: usize, h: usize, base: Vec<u8>) -> Texture {
    let mut all = base.clone();
    let (mut cur, mut cw, mut ch, mut levels) = (base, w, h, 0);
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        sum += cur[((y * 2 + dy).min(ch - 1) * cw + (x * 2 + dx).min(cw - 1)) * 4 + c] as u32;
                    }
                    next[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        all.extend(&next);
        (cur, cw, ch, levels) = (next, nw, nh, levels + 1);
    }
    let mut t = Texture::rgba8(name, w as i64, h as i64, all);
    t.mipmaps = levels + 1;
    t
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    eye_fog_end: [f32; 4],
    fog: [f32; 4],
    light: [f32; 4],
    headlights: [[f32; 4]; 5],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SurfaceUniform {
    mode: [f32; 4],
}

struct Draw {
    name: &'static str,
    surface: usize,
    vertices: wgpu::Buffer,
    count: u32,
    /// Each lower level's error and vertex range in `vertices`, and the range to draw this frame.
    lods: Vec<(f32, std::ops::Range<u32>)>,
    range: std::ops::Range<u32>,
    instances: wgpu::Buffer,
    instance_count: u32,
    bounds: Option<([f32; 3], f32, f32)>,
    spots: Vec<[f32; 3]>,
    crowd: bool,
    people: Vec<Vec3>,
}

pub struct Props {
    pipeline: wgpu::RenderPipeline,
    beam_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    beam: usize,
    tape: usize,
    line: usize,
    lined: Vec<Chevron>,
    taped: (Vec<[[f32; 3]; 2]>, Vec<[f32; 3]>, f32),
    frame: wgpu::Buffer,
    frame_bg: wgpu::BindGroup,
    surfaces: Vec<wgpu::BindGroup>,
    draws: Vec<Draw>,
    visible: Vec<bool>,
    arrow: Option<usize>,
    stock_first: usize,
    stock_hidden: Vec<bool>,
    seconds: Cell<f32>,
    fog: Cell<[[f32; 4]; 3]>,
    _textures: Vec<wgpu::Texture>,
}

fn buffer(device: &wgpu::Device, label: &str, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(4), usage, mapped_at_creation: false })
}

impl Props {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, source: &PropsSource) -> Result<Props, String> {
        let stages = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: stages,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("props frame"), entries: &[uniform(0)] });
        let surface_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("props surface"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let frame = buffer(device, "props frame", wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, FRAME_BYTES as u64);
        let frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("props frame"),
            layout: &frame_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = Texture::rgba8("props white", 1, 1, vec![255; 4]);
        let pictures = [
            with_mips("fence leaf", 32, 32, leaf_pixels()),
            white.clone(),
            white,
            with_mips("fence net", 16, 128, net_pixels()),
            Texture::rgba8("props white", 1, 1, vec![255; 4]),
        ];
        let modes = [[0.0, 0.0, 0.0, 0.0], [2.0, 0.0, LOG_BASE_DARK, LOG_BASE_HEIGHT_M], [1.0, 0.0, 0.0, 0.0], [0.0, 0.25, 0.0, 0.0], [3.0, 0.0, 0.0, 0.0]];
        let mut textures = Vec::new();
        let mut surfaces = Vec::new();
        let atlas_modes = source.atlases.iter().map(|_| [4.0, 0.0, 0.0, 0.0]);
        for (picture, mode) in pictures.iter().chain(&source.atlases).zip(modes.into_iter().chain(atlas_modes)) {
            let texture = upload_rgba8(device, queue, picture)?;
            let view = texture.create_view(&Default::default());
            let buf = buffer(device, "props surface", wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, 16);
            queue.write_buffer(&buf, 0, cast_slice(&[SurfaceUniform { mode }]));
            surfaces.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("props surface"),
                layout: &surface_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            }));
            textures.push(texture);
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("props"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("../shaders/headlight.wgsl"), include_str!("../shaders/props.wgsl")).into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("props"), bind_group_layouts: &[&frame_bgl, &surface_bgl], push_constant_ranges: &[] });
        let attr = |location, offset, format| wgpu::VertexAttribute { format, offset, shader_location: location };
        let f32x = |n: u32| match n {
            2 => wgpu::VertexFormat::Float32x2,
            3 => wgpu::VertexFormat::Float32x3,
            _ => wgpu::VertexFormat::Float32x4,
        };
        let vertex_attrs = [attr(0, 0, f32x(3)), attr(1, 12, f32x(2)), attr(2, 20, f32x(4)), attr(3, 36, f32x(3))];
        let instance_attrs = [attr(4, 0, f32x(4)), attr(5, 16, f32x(4)), attr(6, 32, f32x(4))];
        let make_pipeline = |entry, depth_write_enabled, blend| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("props"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Vertex, attributes: &vertex_attrs },
                    wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Instance, attributes: &instance_attrs },
                ],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled, depth_compare: wgpu::CompareFunction::Greater, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let pipeline = make_pipeline("fs", true, None);
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let beam_pipeline = make_pipeline("fs_beam", false, Some(wgpu::BlendState { color: add, alpha: add }));
        let line_pipeline = make_pipeline("fs_line", false, Some(wgpu::BlendState::ALPHA_BLENDING));

        let rows_identity: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
        let mut draws = Vec::new();
        let mut make = |vertices: &[PropVertex], surface: Surface, bounds: Option<([f32; 3], f32, f32)>, spots: Vec<[f32; 3]>, crowd: bool, coarse: &[(f32, Vec<PropVertex>)]| {
            let mut all = vertices.to_vec();
            let lods = coarse
                .iter()
                .map(|(e, v)| {
                    let from = all.len() as u32;
                    all.extend_from_slice(v);
                    (*e, from..all.len() as u32)
                })
                .collect();
            let vb = buffer(device, "props vertices", usage, std::mem::size_of_val(all.as_slice()) as u64);
            queue.write_buffer(&vb, 0, cast_slice(&all));
            let n = if crowd { 0 } else { spots.len().max(1) };
            let ib = buffer(device, "props instances", usage, if crowd { CROWD_CAPACITY } else { n } as u64 * 48);
            if spots.is_empty() {
                queue.write_buffer(&ib, 0, cast_slice(&rows_identity));
            }
            draws.push(Draw { name: "", surface: surface as usize, vertices: vb, count: vertices.len() as u32, lods, range: 0..vertices.len() as u32, instances: ib, instance_count: n as u32, bounds, spots, crowd, people: Vec::new() });
        };
        for m in &source.meshes {
            make(&m.vertices, m.surface, Some((m.center, m.radius, m.range_end)), Vec::new(), false, &m.lods);
        }
        for b in &source.beacons {
            make(&obelisk(b.tint), Surface::Plain, None, b.spots.clone(), false, &[]);
        }
        for m in &source.crowd {
            let coarse: Vec<_> = props::PART_ERRORS_M.iter().map(|&e| (e, props::big_parts(&m.iter().map(|v| v.pos).collect::<Vec<_>>(), e).iter().map(|&i| m[i as usize]).collect())).collect();
            make(m, Surface::Crowd, None, Vec::new(), true, &coarse);
        }
        let arrow = (!source.arrow.is_empty()).then_some(source.meshes.len() + source.beacons.len() + source.crowd.len());
        if arrow.is_some() {
            make(&source.arrow, Surface::Plain, None, Vec::new(), true, &[]);
        }
        let stock_first = source.meshes.len() + source.beacons.len() + source.crowd.len() + arrow.is_some() as usize;
        for m in &source.stock {
            make(&m.vertices, m.surface, Some((m.center, m.radius, m.range_end)), Vec::new(), false, &[]);
        }
        // 24 sides near, 8 once their 1.5 m × (1 − cos(π/8)) = 11 cm error is under a pixel.
        let beam = source.meshes.len() + source.beacons.len() + source.crowd.len() + arrow.is_some() as usize + source.stock.len();
        make(&tube(24), Surface::Plain, None, Vec::new(), true, &[(0.114, tube(8))]);
        let tape = beam + 1;
        make(&vec![PropVertex::default(); TAPE_VERTS], Surface::Plain, None, Vec::new(), true, &[]);
        let line = tape + 1;
        make(&vec![PropVertex::default(); LINE_VERTS], Surface::Plain, None, Vec::new(), true, &[]);
        for (d, m) in draws[stock_first..].iter_mut().zip(&source.stock) {
            if let Some(a) = m.atlas {
                d.surface = SURFACES.len() + a;
            }
        }
        for (i, d) in draws.iter_mut().enumerate() {
            d.name = match source.meshes.get(i).map(|m| m.surface) {
                Some(Surface::Bark) => "log piles",
                Some(Surface::Net) => "netting",
                Some(_) => "fences + hedges",
                None if i == beam => "nav beam",
                None if i == tape => "stage tape + coins",
                None if i == line => "racing line",
                None if Some(i) == arrow => "nav arrow",
                None if i >= stock_first => "yard cars",
                None if d.crowd => "spectators",
                None => "beacons",
            };
        }
        let n = draws.len();
        Ok(Props {
            arrow,
            stock_first,
            stock_hidden: vec![false; source.stock.len()],
            pipeline,
            beam_pipeline,
            line_pipeline,
            beam,
            tape,
            taped: (Vec::new(), Vec::new(), 0.0),
            line,
            lined: Vec::new(),
            frame,
            frame_bg,
            surfaces,
            draws,
            visible: vec![true; n],
            seconds: Cell::new(0.0),
            fog: Cell::new([[1.0, 1.0, 1.0, 0.0], [0.58, 0.62, 0.64, 1500.0], [1.5, 0.0, 0.0, 0.0]]),
            _textures: textures,
        })
    }

    /// Takes the world light, fog and clock from the shared params table (see `params.rs`).
    pub fn set_params(&self, params: &[[f32; 4]]) {
        if params.len() > 8 {
            self.fog.set([params[6], params[7], params[8]]);
            self.seconds.set(params[3][3]);
        }
    }

    /// Writes this frame's camera and fog, poses the beacons and picks the meshes in range and view.
    pub fn upload(&mut self, queue: &wgpu::Queue, camera: &Camera, headlights: [[f32; 4]; 5]) {
        let eye = Vec3::new(camera.pos_radius[0], camera.pos_radius[1], camera.pos_radius[2]);
        let (fog, seconds) = (self.fog.get(), self.seconds.get());
        let u = FrameUniform {
            view_proj: camera.view_proj,
            eye_fog_end: [eye.x, eye.y, eye.z, fog[1][3]],
            fog: [fog[1][0], fog[1][1], fog[1][2], fog[2][0]],
            light: [fog[0][0], fog[0][1], fog[0][2], 0.0],
            headlights,
        };
        queue.write_buffer(&self.frame, 0, cast_slice(&[u]));
        let (s, c) = (seconds * BEACON_SPIN).sin_cos();
        let px = camera.px_per_m();
        for d in self.draws.iter_mut().filter(|d| !d.lods.is_empty()) {
            // The nearest point of what the draw holds; a crowd model's one draw follows its nearest person.
            let near = match d.bounds {
                Some((center, radius, _)) => Vec3::from(center).distance(eye) - radius,
                None => d.people.iter().map(|p| p.distance(eye)).fold(f32::MAX, f32::min),
            };
            let level = props::level_for(d.lods.iter().map(|l| l.0), near, px);
            d.range = if level == 0 { 0..d.count } else { d.lods[level - 1].1.clone() };
        }
        for (i, (d, show)) in self.draws.iter_mut().zip(&mut self.visible).enumerate() {
            if self.stock_hidden.get(i.wrapping_sub(self.stock_first)).copied().unwrap_or(false) {
                *show = false;
                continue;
            }
            *show = match d.bounds {
                Some((center, radius, range_end)) => {
                    let c = Vec3::from(center);
                    c.distance(eye) - radius < range_end && camera.planes.iter().all(|p| p[0] * c.x + p[1] * c.y + p[2] * c.z + p[3] > -radius)
                }
                None => !d.spots.is_empty() || (d.crowd && d.instance_count > 0),
            };
            // A far level can be empty, and an empty draw still costs a draw call.
            *show &= !d.range.is_empty();
            if d.spots.is_empty() {
                continue;
            }
            let rows: Vec<f32> = d
                .spots
                .iter()
                .enumerate()
                .filter(|(_, p)| Vec3::from(**p).distance(eye) < BEACON_DRAW_M)
                .flat_map(|(i, p)| {
                    let y = p[1] + ((seconds * BEACON_BOB_HZ + i as f32 * 0.37) * TAU).sin() * BEACON_BOB_M;
                    [c, 0.0, s, p[0], 0.0, 1.0, 0.0, y, -s, 0.0, c, p[2]]
                })
                .collect();
            d.instance_count = (rows.len() / 12) as u32;
            *show = d.instance_count > 0;
            queue.write_buffer(&d.instances, 0, cast_slice(&rows));
        }
    }

    /// Poses the crowd: `rows[model]` holds one 12-float affine row set per person of that model.
    pub fn set_crowd(&mut self, queue: &wgpu::Queue, rows: &[Vec<f32>]) {
        for (d, rows) in self.draws.iter_mut().enumerate().filter(|(i, d)| d.crowd && Some(*i) != self.arrow && *i != self.beam && *i != self.tape && *i != self.line).map(|(_, d)| d).zip(rows) {
            let n = (rows.len() / 12).min(CROWD_CAPACITY);
            d.instance_count = n as u32;
            d.people = rows[..n * 12].chunks_exact(12).map(|r| Vec3::new(r[3], r[7], r[11])).collect();
            if n > 0 {
                queue.write_buffer(&d.instances, 0, cast_slice(&rows[..n * 12]));
            }
        }
    }

    /// Hides the for-sale cars marked in `hidden` (by `PropsSource::stock` order).
    pub fn set_stock_hidden(&mut self, hidden: &[bool]) {
        self.stock_hidden.clear();
        self.stock_hidden.extend_from_slice(hidden);
    }

    /// Places the sat-nav arrow (12 floats of affine rows), or hides it with `None`.
    pub fn set_arrow(&mut self, queue: &wgpu::Queue, rows: Option<[f32; 12]>) {
        let Some(d) = self.arrow.and_then(|i| self.draws.get_mut(i)) else { return };
        d.instance_count = rows.is_some() as u32;
        if let Some(r) = rows {
            queue.write_buffer(&d.instances, 0, cast_slice(&r));
        }
    }

    /// Stands the sat nav's column of light on `foot`, or hides it with `None`.
    pub fn set_beam(&mut self, queue: &wgpu::Queue, foot: Option<[f32; 3]>) {
        let d = &mut self.draws[self.beam];
        d.instance_count = foot.is_some() as u32;
        d.people = foot.iter().map(|&p| Vec3::from(p)).collect();
        if let Some([x, y, z]) = foot {
            let rows: [f32; 12] = [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, z];
            queue.write_buffer(&d.instances, 0, cast_slice(&rows));
        }
    }

    /// Stretches a tape between each pair of ground points (the junction roads a stage leaves untaken) and stands a coin at each coin point, spun by the clock `seconds`, all in one draw; empty hides them.
    pub fn set_tape(&mut self, queue: &wgpu::Queue, tapes: &[[[f32; 3]; 2]], coins: &[[f32; 3]], seconds: f32) {
        let angle = if coins.is_empty() { 0.0 } else { (seconds * COIN_SPIN_RAD_S) % std::f32::consts::TAU };
        if self.taped.0 == tapes && self.taped.1 == coins && self.taped.2 == angle {
            return;
        }
        self.taped = (tapes.to_vec(), coins.to_vec(), angle);
        let mut v = tape_mesh(tapes);
        v.extend(coin_mesh(coins, angle, TAPE_VERTS - v.len()));
        let d = &mut self.draws[self.tape];
        d.range = 0..v.len() as u32;
        d.instance_count = !v.is_empty() as u32;
        if !v.is_empty() {
            queue.write_buffer(&d.vertices, 0, cast_slice(&v));
        }
    }

    /// Lays the racing line's chevrons, in one draw; empty hides them.
    pub fn set_racing_line(&mut self, queue: &wgpu::Queue, chevrons: &[Chevron]) {
        if self.lined == chevrons {
            return;
        }
        self.lined = chevrons.to_vec();
        let v = line_mesh(chevrons);
        let d = &mut self.draws[self.line];
        d.range = 0..v.len() as u32;
        d.instance_count = !v.is_empty() as u32;
        if !v.is_empty() {
            queue.write_buffer(&d.vertices, 0, cast_slice(&v));
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame_bg, &[]);
        for (surface, bind_group) in self.surfaces.iter().enumerate() {
            pass.set_bind_group(1, bind_group, &[]);
            for (d, _) in self.draws.iter().zip(&self.visible).enumerate().filter(|(i, (d, show))| *i != self.beam && *i != self.line && **show && d.surface == surface).map(|(_, x)| x) {
                pass.set_vertex_buffer(0, d.vertices.slice(..));
                pass.set_vertex_buffer(1, d.instances.slice(..));
                pass.draw(d.range.clone(), 0..d.instance_count);
            }
        }
        // See-through, so after everything solid here, and leaving no depth.
        pass.set_bind_group(1, &self.surfaces[Surface::Plain as usize], &[]);
        for (i, pipeline) in [(self.line, &self.line_pipeline), (self.beam, &self.beam_pipeline)] {
            if self.visible[i] {
                pass.set_pipeline(pipeline);
                let d = &self.draws[i];
                pass.set_vertex_buffer(0, d.vertices.slice(..));
                pass.set_vertex_buffer(1, d.instances.slice(..));
                pass.draw(d.range.clone(), 0..d.instance_count);
            }
        }
    }

    /// A row per kind of prop, from what the last `upload` chose to draw.
    pub fn stats(&self, rows: &mut Vec<crate::stats::Row>) {
        for (d, &show) in self.draws.iter().zip(&self.visible) {
            let n = if show { d.instance_count as u64 } else { 0 };
            let level = d.lods.iter().position(|l| l.1 == d.range).map_or(0, |i| i + 1);
            let levels = if d.lods.is_empty() { 0 } else { d.lods.len() + 1 };
            crate::stats::add(rows, d.name, (level, levels), n, d.range.len() as u64 / 3 * n, show as u32);
        }
    }

    /// Draws that would be issued for the last `upload`: the cost the renderer reports.
    pub fn draw_count(&self) -> usize {
        self.visible.iter().filter(|v| **v).count()
    }
}

/// The beacon point's height over the ground: the obelisk's tip hovers `BEACON_HOVER` above it.
pub fn beacon_spot(x: f32, ground: f32, z: f32) -> [f32; 3] {
    [x, ground + BEACON_HOVER + BEACON_TIP, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obelisk_is_flat_shaded_triangles() {
        let v = obelisk([0.5, 0.5, 0.5]);
        assert_eq!(v.len(), 14 * 3);
    }

    #[test]
    fn mip_chain_ends_at_one_texel() {
        let t = with_mips("t", 16, 4, vec![255; 16 * 4 * 4]);
        assert_eq!(t.mipmaps, 5);
        assert_eq!(t.pixels.len(), (64 + 16 + 4 + 2 + 1) * 4);
    }

    #[test]
    fn a_tape_is_striped_between_its_ends_and_stays_inside_its_buffer() {
        let one = tape_mesh(&[[[0.0, 1.0, 0.0], [6.0, 1.0, 0.0]]]);
        assert!(one.iter().all(|v| v.pos[1] >= 1.0 - 1e-4), "nothing sinks below the ground");
        assert!(!one.is_empty() && one.len() % 6 == 0);
        assert!(one.iter().all(|v| v.pos[0] >= -POST_HALF_M - 1e-4 && v.pos[0] <= 6.0 + POST_HALF_M + 1e-4), "no vertex strays past an end");
        assert!(one.iter().any(|v| v.color[1] > 0.5) && one.iter().any(|v| v.color[1] < 0.5), "red and white stripes");
        let many = tape_mesh(&vec![[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]; 1000]);
        assert!(many.len() <= TAPE_VERTS, "more tapes than fit are dropped, never overflow the buffer");
        assert!(tape_mesh(&[]).is_empty());
        let coins = coin_mesh(&[[0.0, 2.0, 0.0]; 3], 1.0, TAPE_VERTS);
        assert!(!coins.is_empty() && coins.len() % 3 == 0);
        assert!(coins.iter().all(|v| (Vec3::from(v.pos) - Vec3::new(0.0, 2.0, 0.0)).length() <= COIN_R_M + COIN_HALF_M + 1e-4));
        assert!(coin_mesh(&[[0.0; 3]; 10_000], 0.0, 1000).len() <= 1000, "coins past the room are dropped");
    }

    #[test]
    fn beacons_hover_above_ground() {
        assert!(beacon_spot(0.0, 10.0, 0.0)[1] > 10.0);
    }
}

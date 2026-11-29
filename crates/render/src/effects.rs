//! Driving effects: dust blobs, tyre marks and rain streaks, rebuilt as two small vertex lists each frame (one opaque draw, one blended draw).

use crate::car::Light;
use crate::frame::{COLOR, DEPTH};
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::{Mat3, Quat, Vec3};
use std::collections::VecDeque;

pub const DUST_MAX: usize = 256;
const DUST_SIZE_M: f32 = 0.3;
const DUST_GROWTH: f32 = 4.0;
const DUST_LIFE_S: f32 = 6.0;
const DUST_SPACING_M: f32 = 0.5;
const DUST_MIN_SPEED: f32 = 10.0;
const DUST_INHERIT: f32 = 0.25;
const DUST_RISE: f32 = 0.8;
const DUST_SCATTER: f32 = 0.6;
const DUST_DRAG: f32 = 10.0;
const DUST_JITTER: f32 = 0.1;
const DUST_TARMAC_MIN_GRIP: f32 = 1.5;
const DUST_HIDE_M: f32 = 1.5;
const DUST_SHOW_M: f32 = 3.5;
const GRAVEL: [f32; 3] = [0.53, 0.49, 0.42];
const TARMAC_DUST: [f32; 3] = [0.95, 0.95, 0.93];
const ROAD_MIN: f32 = 0.05;
const TARMAC_WEIGHT_MAX: f32 = 0.5;

const MARK_MAX_POINTS: usize = 20;
const MARK_STEP_M: f32 = 0.5;
const MARK_MIN_SPEED: f32 = 2.0;
const MARK_MIN_STRENGTH: f32 = 0.03;
const MARK_GRAVEL_ALPHA: f32 = 0.5;
const MARK_TARMAC_ALPHA: f32 = 0.6;
const MARK_GRIP_LO: f32 = 0.8;
const MARK_GRIP_HI: f32 = 1.0;
const MARK_LIFT_M: f32 = 0.1;

const RAIN_BOX: Vec3 = Vec3::new(40.0, 20.0, 40.0);
const RAIN_FALL: f32 = 18.0;
const RAIN_STREAK: [f32; 2] = [0.02, 0.45];
const RAIN_COLOR: [f32; 4] = [0.7, 0.75, 0.85, 0.35];
const BLOB_VERTS: usize = 60;
const BLEND_CAP: usize = 8192;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vert {
    pub pos: [f32; 3],
    color: [f32; 4],
}

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

#[derive(Clone, Copy, Default)]
struct Puff {
    pos: Vec3,
    vel: Vec3,
    life: f32,
    max_life: f32,
    shape: Mat3,
    color: Vec3,
}

/// A fixed ring of particles: when it is full the oldest one is overwritten.
pub struct Pool {
    puffs: Vec<Puff>,
    next: usize,
}

impl Pool {
    fn new(max: usize) -> Pool {
        Pool { puffs: vec![Puff::default(); max.max(1)], next: 0 }
    }

    fn emit(&mut self, p: Puff) {
        self.puffs[self.next] = p;
        self.next = (self.next + 1) % self.puffs.len();
    }

    fn step(&mut self, dt: f32) {
        let drag = (1.0 - DUST_DRAG * dt).max(0.0);
        for p in self.puffs.iter_mut().filter(|p| p.life > 0.0) {
            p.life -= dt;
            p.vel *= drag;
            p.pos += p.vel * dt;
        }
    }

    pub fn live(&self) -> usize {
        self.puffs.iter().filter(|p| p.life > 0.0).count()
    }
}

/// Puff radius at life fraction `t`: billows quickly, then hangs.
pub fn puff_size(t: f32) -> f32 {
    let e = 1.0 - (1.0 - t) * (1.0 - t);
    DUST_SIZE_M * (1.0 + (DUST_GROWTH - 1.0) * e.clamp(0.0, 1.0))
}

#[derive(Clone, Copy)]
struct Point {
    left: Vec3,
    right: Vec3,
    connected: bool,
    alpha: f32,
}

/// One wheel's ribbon: points along the ground, each bridged to the one before unless the ribbon was broken.
#[derive(Default)]
pub struct Ribbon {
    points: VecDeque<Point>,
    last: Option<[f32; 2]>,
}

impl Ribbon {
    pub fn lay(&mut self, centre: Vec3, across: Vec3, width: f32, alpha: f32) {
        let xz = [centre.x, centre.z];
        if let Some(l) = self.last {
            if (l[0] - xz[0]).hypot(l[1] - xz[1]) < MARK_STEP_M {
                return;
            }
        }
        let half = across * (width * 0.5);
        self.points.push_back(Point { left: centre + half, right: centre - half, connected: self.last.is_some(), alpha });
        while self.points.len() > MARK_MAX_POINTS {
            self.points.pop_front();
        }
        self.last = Some(xz);
    }

    pub fn cut(&mut self) {
        self.last = None;
    }

    pub fn quads(&self) -> usize {
        self.points.iter().skip(1).filter(|p| p.connected).count()
    }
}

/// What the effects need to know about one wheel this tick.
#[derive(Clone, Copy)]
pub struct Wheel {
    pub centre: [f32; 3],
    pub radius: f32,
    pub width: f32,
    pub velocity: [f32; 3],
    pub in_contact: bool,
    pub road: f32,
    pub tarmac: f32,
    pub grip_usage: f32,
    pub gravel_force: f32,
}

pub struct Effects {
    pub dust: Pool,
    pub marks: Vec<Ribbon>,
    travel: Vec<f32>,
    rain: usize,
    time: f32,
    rng: Rng,
    blob: Vec<[Vec3; 3]>,
    pub opaque: Vec<Vert>,
    pub blend: Vec<Vert>,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A lumpy icosahedron, one triangle per face, built from a fixed seed so every run has the same shape.
fn blob() -> Vec<[Vec3; 3]> {
    let t = (1.0 + 5.0f32.sqrt()) * 0.5;
    let mut rng = Rng(0x2C1B_3C6D);
    let corners: Vec<Vec3> = [
        [-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t],
        [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0],
    ]
    .iter()
    .map(|c| Vec3::from(*c).normalize() * rng.range(0.8, 1.1))
    .collect();
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    FACES.iter().map(|f| [corners[f[0]], corners[f[1]], corners[f[2]]]).collect()
}

impl Effects {
    pub fn new() -> Effects {
        Effects {
            dust: Pool::new(DUST_MAX),
            marks: Vec::new(),
            travel: Vec::new(),
            rain: 0,
            time: 0.0,
            rng: Rng(0x9E37_79B9),
            blob: blob(),
            opaque: Vec::new(),
            blend: Vec::new(),
        }
    }

    /// Streaks of rain around the camera; 0 turns it off.
    pub fn set_rain(&mut self, count: usize) {
        self.rain = count;
    }

    /// The car was moved: the next marks must not join the old ones.
    pub fn cut_marks(&mut self) {
        self.marks.iter_mut().for_each(Ribbon::cut);
    }

    /// Advances every effect by `dt` seconds and lays this tick's marks and dust from the wheels.
    pub fn update(&mut self, dt: f32, wheels: &[Wheel], wet: bool) {
        self.time += dt;
        self.dust.step(dt);
        self.marks.resize_with(wheels.len(), Ribbon::default);
        self.travel.resize(wheels.len(), 0.0);
        for (k, w) in wheels.iter().enumerate() {
            let vel = Vec3::from(w.velocity);
            self.lay_mark(k, w, vel);
            self.emit_dust(k, w, vel, dt, wet);
        }
    }

    fn lay_mark(&mut self, k: usize, w: &Wheel, vel: Vec3) {
        let tarmac = w.tarmac > TARMAC_WEIGHT_MAX;
        let strength = if tarmac { ((w.grip_usage - MARK_GRIP_LO) / (MARK_GRIP_HI - MARK_GRIP_LO)).clamp(0.0, 1.0) } else { w.gravel_force.clamp(0.0, 1.0) };
        let flat = Vec3::new(vel.x, 0.0, vel.z);
        if flat.length() < MARK_MIN_SPEED || !w.in_contact || w.road <= ROAD_MIN || strength <= MARK_MIN_STRENGTH {
            self.marks[k].cut();
            return;
        }
        let across = Vec3::new(-flat.z, 0.0, flat.x).normalize();
        let ceiling = if tarmac { MARK_TARMAC_ALPHA } else { MARK_GRAVEL_ALPHA };
        let c = Vec3::from(w.centre);
        let centre = Vec3::new(c.x, c.y - w.radius + MARK_LIFT_M, c.z);
        self.marks[k].lay(centre, across, w.width, ceiling * strength);
    }

    fn emit_dust(&mut self, k: usize, w: &Wheel, vel: Vec3, dt: f32, wet: bool) {
        let sliding = w.grip_usage >= DUST_TARMAC_MIN_GRIP;
        let tarmac = w.tarmac > TARMAC_WEIGHT_MAX;
        let mut rate = Vec3::new(vel.x, 0.0, vel.z).length();
        if rate < DUST_MIN_SPEED {
            rate = 0.0;
        }
        if sliding {
            rate = rate.max(vel.length());
        }
        let colour = if wet || !w.in_contact || w.road < ROAD_MIN || rate <= 0.0 || (tarmac && !sliding) {
            None
        } else if tarmac {
            Some(TARMAC_DUST)
        } else {
            Some(GRAVEL)
        };
        let Some(base) = colour else {
            self.travel[k] = 0.0;
            return;
        };
        self.travel[k] += rate * dt;
        let contact = Vec3::new(w.centre[0], w.centre[1] - w.radius, w.centre[2]);
        while self.travel[k] >= DUST_SPACING_M {
            self.travel[k] -= DUST_SPACING_M;
            self.emit_puff(contact, vel, base);
        }
    }

    fn emit_puff(&mut self, contact: Vec3, car_vel: Vec3, base: [f32; 3]) {
        let r = &mut self.rng;
        let vel = car_vel * DUST_INHERIT + Vec3::new(r.range(-DUST_SCATTER, DUST_SCATTER), DUST_RISE + r.range(0.0, DUST_SCATTER), r.range(-DUST_SCATTER, DUST_SCATTER));
        let pos = contact + Vec3::new(r.range(-0.25, 0.25), DUST_SIZE_M, r.range(-0.25, 0.25));
        let life = DUST_LIFE_S * r.range(0.8, 1.2);
        let stretch = Vec3::new(r.range(0.75, 1.25), r.range(0.7, 1.0), r.range(0.75, 1.25)) * r.range(0.7, 1.3);
        let q = Quat::from_xyzw(r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(-1.0, 1.0));
        let q = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let f = 1.0 + r.range(-DUST_JITTER, DUST_JITTER);
        let color = Vec3::from(base) * f;
        self.dust.emit(Puff { pos, vel, life, max_life: life, shape: Mat3::from_quat(q) * Mat3::from_diagonal(stretch), color });
    }

    /// Rebuilds the two vertex lists for a camera at `eye`.
    pub fn build(&mut self, eye: Vec3, light: &Light) {
        self.opaque.clear();
        self.blend.clear();
        self.build_marks();
        self.build_rain(eye);
        self.build_dust(eye, light);
    }

    fn build_marks(&mut self) {
        for ribbon in &self.marks {
            let pts = &ribbon.points;
            for (a, b) in pts.iter().zip(pts.iter().skip(1)).filter(|(_, b)| b.connected) {
                let c = [0.0, 0.0, 0.0, b.alpha];
                let v = |p: Vec3| Vert { pos: p.to_array(), color: c };
                self.blend.extend([v(a.left), v(a.right), v(b.right), v(a.left), v(b.right), v(b.left)]);
            }
        }
    }

    fn build_rain(&mut self, eye: Vec3) {
        let up = Vec3::Y;
        for i in 0..self.rain.min((BLEND_CAP - self.blend.len()) / 6) {
            let mut h = Rng((i as u32 + 1).wrapping_mul(2_246_822_519));
            let base = Vec3::new(h.next(), h.next(), h.next()) * RAIN_BOX + Vec3::new(0.0, -self.time * RAIN_FALL, 0.0);
            let rel = (base - eye).rem_euclid_box(RAIN_BOX) - RAIN_BOX * 0.5;
            let p = eye + rel;
            let to_eye = Vec3::new(eye.x - p.x, 0.0, eye.z - p.z);
            let right = up.cross(to_eye).normalize_or_zero() * (RAIN_STREAK[0] * 0.5);
            let top = p + up * (RAIN_STREAK[1] * 0.5);
            let bot = p - up * (RAIN_STREAK[1] * 0.5);
            let v = |p: Vec3| Vert { pos: p.to_array(), color: RAIN_COLOR };
            self.blend.extend([v(bot - right), v(bot + right), v(top + right), v(bot - right), v(top + right), v(top - right)]);
        }
    }

    fn build_dust(&mut self, eye: Vec3, l: &Light) {
        let sun = Vec3::from(l.sun);
        let sky = Vec3::from(l.sky);
        let ground = Vec3::from(l.ground);
        let to_sun = Vec3::from(l.dir).normalize_or_zero();
        let world = Vec3::from(l.world);
        for p in self.dust.puffs.iter().filter(|p| p.life > 0.0) {
            let age = 1.0 - p.life / p.max_life;
            let scale = smoothstep(DUST_HIDE_M, DUST_SHOW_M, p.pos.distance(eye)) * puff_size(age);
            if scale <= 0.0 {
                continue;
            }
            let normal_m = p.shape.inverse().transpose();
            for tri in &self.blob {
                let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                let n = if n.dot(tri[0] + tri[1] + tri[2]) < 0.0 { -n } else { n };
                let wn = (normal_m * n).normalize_or_zero();
                let ambient = ground.lerp(sky, wn.y * 0.5 + 0.5);
                let lit = Vec3::ONE.lerp(ambient + sun * wn.dot(to_sun).max(0.0), l.amount) * world;
                let rgb = (p.color * lit).min(Vec3::ONE);
                for c in tri {
                    self.opaque.push(Vert { pos: (p.pos + p.shape * (*c * scale)).to_array(), color: [rgb.x, rgb.y, rgb.z, age] });
                }
            }
        }
    }
}

impl Default for Effects {
    fn default() -> Effects {
        Effects::new()
    }
}

trait BoxWrap {
    fn rem_euclid_box(self, b: Vec3) -> Vec3;
}

impl BoxWrap for Vec3 {
    fn rem_euclid_box(self, b: Vec3) -> Vec3 {
        Vec3::new(self.x.rem_euclid(b.x), self.y.rem_euclid(b.y), self.z.rem_euclid(b.z))
    }
}

/// Where the car's wheels are in car space, one centre and radius per quadrant of the wheel parts' vertices.
pub fn wheel_layout(source: &crate::car::CarSource) -> Vec<([f32; 3], f32, f32)> {
    let verts: Vec<[f32; 3]> = source.parts.iter().filter(|p| p.wheel).flat_map(|p| p.vertices.iter().map(|v| v.pos)).collect();
    if verts.is_empty() {
        return Vec::new();
    }
    let mid = verts.iter().fold([0.0f32; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]).map(|s| s / verts.len() as f32);
    (0..4)
        .filter_map(|q| {
            let (right, front) = (q & 1 == 1, q & 2 == 2);
            let group: Vec<&[f32; 3]> = verts.iter().filter(|v| (v[0] > mid[0]) == right && (v[2] > mid[2]) == front).collect();
            if group.is_empty() {
                return None;
            }
            let span = |i: usize| {
                let lo = group.iter().map(|v| v[i]).fold(f32::MAX, f32::min);
                let hi = group.iter().map(|v| v[i]).fold(f32::MIN, f32::max);
                (lo, hi)
            };
            let (x, y, z) = (span(0), span(1), span(2));
            Some(([(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0, (z.0 + z.1) / 2.0], (y.1 - y.0) / 2.0, x.1 - x.0))
        })
        .collect()
}

/// The GPU half: two pipelines over one vertex buffer each.
pub struct EffectsPass {
    pub fx: Effects,
    opaque_pipe: wgpu::RenderPipeline,
    blend_pipe: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    opaque_buf: wgpu::Buffer,
    blend_buf: wgpu::Buffer,
    counts: [u32; 2],
}

impl EffectsPass {
    pub fn new(device: &wgpu::Device) -> EffectsPass {
        let buffer = |label: &str, size: u64, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let stride = std::mem::size_of::<Vert>() as u64;
        let uniform = buffer("effects", 64, wgpu::BufferUsages::UNIFORM);
        let opaque_buf = buffer("effects opaque", DUST_MAX as u64 * BLOB_VERTS as u64 * stride, wgpu::BufferUsages::VERTEX);
        let blend_buf = buffer("effects blend", BLEND_CAP as u64 * stride, wgpu::BufferUsages::VERTEX);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effects"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effects"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("effects"), source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/effects.wgsl").into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("effects"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let make = |entry: &str, blend: Option<wgpu::BlendState>, depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout { array_stride: stride, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes }],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: depth_write, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview: None,
                cache: None,
            })
        };
        EffectsPass {
            fx: Effects::new(),
            opaque_pipe: make("fs_dither", None, true),
            blend_pipe: make("fs_blend", Some(wgpu::BlendState::ALPHA_BLENDING), false),
            uniform,
            bind_group,
            opaque_buf,
            blend_buf,
            counts: [0; 2],
        }
    }

    pub fn upload(&mut self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], eye: [f32; 3], light: &Light) {
        self.fx.build(Vec3::from(eye), light);
        let cap = |buf: &wgpu::Buffer| (buf.size() / std::mem::size_of::<Vert>() as u64) as usize;
        let opaque = &self.fx.opaque[..self.fx.opaque.len().min(cap(&self.opaque_buf))];
        let blend = &self.fx.blend[..self.fx.blend.len().min(cap(&self.blend_buf))];
        queue.write_buffer(&self.uniform, 0, cast_slice(view_proj));
        queue.write_buffer(&self.opaque_buf, 0, cast_slice(opaque));
        queue.write_buffer(&self.blend_buf, 0, cast_slice(blend));
        self.counts = [opaque.len() as u32, blend.len() as u32];
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.bind_group, &[]);
        if self.counts[0] > 0 {
            pass.set_pipeline(&self.opaque_pipe);
            pass.set_vertex_buffer(0, self.opaque_buf.slice(..));
            pass.draw(0..self.counts[0], 0..1);
        }
        if self.counts[1] > 0 {
            pass.set_pipeline(&self.blend_pipe);
            pass.set_vertex_buffer(0, self.blend_buf.slice(..));
            pass.draw(0..self.counts[1], 0..1);
        }
    }

    pub fn draw_calls(&self) -> usize {
        self.counts.iter().filter(|&&c| c > 0).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel(x: f32, speed: f32) -> Wheel {
        Wheel { centre: [x, 0.35, 0.0], radius: 0.35, width: 0.2, velocity: [0.0, 0.0, speed], in_contact: true, road: 1.0, tarmac: 0.0, grip_usage: 0.0, gravel_force: 1.0 }
    }

    fn puff(life: f32) -> Puff {
        Puff { life, max_life: life, shape: Mat3::IDENTITY, ..Default::default() }
    }

    #[test]
    fn full_pool_recycles_the_oldest_first() {
        let mut pool = Pool::new(3);
        for i in 1..=4 {
            pool.emit(Puff { pos: Vec3::splat(i as f32), ..puff(5.0) });
        }
        let mut xs: Vec<f32> = pool.puffs.iter().map(|p| p.pos.x).collect();
        xs.sort_by(f32::total_cmp);
        assert_eq!(xs, [2.0, 3.0, 4.0]);
        assert_eq!(pool.live(), 3);
        pool.step(10.0);
        assert_eq!(pool.live(), 0);
    }

    #[test]
    fn ribbon_spaces_points_bridges_them_and_caps_length() {
        let mut r = Ribbon::default();
        r.lay(Vec3::ZERO, Vec3::X, 0.2, 0.5);
        r.lay(Vec3::new(0.0, 0.0, 0.1), Vec3::X, 0.2, 0.5);
        assert_eq!(r.points.len(), 1);
        for i in 1..=40 {
            r.lay(Vec3::new(0.0, 0.0, i as f32), Vec3::X, 0.2, 0.5);
        }
        assert_eq!(r.points.len(), MARK_MAX_POINTS);
        assert_eq!(r.quads(), MARK_MAX_POINTS - 1);
    }

    #[test]
    fn a_cut_leaves_a_gap_instead_of_a_bridge() {
        let mut r = Ribbon::default();
        r.lay(Vec3::ZERO, Vec3::X, 0.2, 0.5);
        r.lay(Vec3::new(0.0, 0.0, 1.0), Vec3::X, 0.2, 0.5);
        r.cut();
        r.lay(Vec3::new(0.0, 0.0, 50.0), Vec3::X, 0.2, 0.5);
        r.lay(Vec3::new(0.0, 0.0, 51.0), Vec3::X, 0.2, 0.5);
        assert_eq!(r.points.len(), 4);
        assert_eq!(r.quads(), 2);
    }

    #[test]
    fn driving_on_gravel_lays_marks_and_dust_but_standing_still_does_not() {
        let mut fx = Effects::new();
        for step in 0..60 {
            let z = step as f32 * 0.4;
            let mut w = wheel(0.0, 20.0);
            w.centre[2] = z;
            fx.update(0.02, &[w], false);
        }
        assert!(fx.marks[0].quads() > 0 && fx.dust.live() > 0);
        let mut still = Effects::new();
        for _ in 0..60 {
            still.update(0.02, &[wheel(0.0, 0.0)], false);
        }
        assert_eq!((still.marks[0].quads(), still.dust.live()), (0, 0));
    }

    #[test]
    fn grass_and_wet_roads_raise_no_dust_and_gentle_tarmac_leaves_no_mark() {
        let mut fx = Effects::new();
        let mut grass = wheel(0.0, 20.0);
        grass.road = 0.0;
        let mut tarmac = wheel(2.0, 20.0);
        tarmac.tarmac = 1.0;
        for step in 0..30 {
            grass.centre[2] = step as f32;
            tarmac.centre[2] = step as f32;
            fx.update(0.05, &[grass, tarmac], false);
        }
        assert_eq!((fx.marks[0].quads(), fx.marks[1].quads(), fx.dust.live()), (0, 0, 0));
        let mut wet = Effects::new();
        let mut w = wheel(0.0, 20.0);
        for step in 0..30 {
            w.centre[2] = step as f32;
            wet.update(0.05, &[w], true);
        }
        assert_eq!(wet.dust.live(), 0);
    }

    #[test]
    fn dust_is_hidden_next_to_the_camera_and_blobs_are_whole_icosahedra() {
        let mut fx = Effects::new();
        fx.dust.emit(Puff { pos: Vec3::new(0.0, 0.0, -10.0), ..puff(5.0) });
        fx.build(Vec3::ZERO, &Light::default());
        assert_eq!(fx.opaque.len(), BLOB_VERTS);
        fx.build(Vec3::new(0.0, 0.0, -10.0), &Light::default());
        assert!(fx.opaque.is_empty());
    }

    #[test]
    fn rain_streaks_stay_in_a_box_around_the_camera() {
        let mut fx = Effects::new();
        fx.set_rain(50);
        fx.build(Vec3::new(100.0, 5.0, -30.0), &Light::default());
        assert_eq!(fx.blend.len(), 300);
        assert!(fx.blend.iter().all(|v| (v.pos[0] - 100.0).abs() <= 21.0 && (v.pos[2] + 30.0).abs() <= 21.0));
    }

    #[test]
    fn wheel_layout_finds_four_wheels_from_wheel_parts() {
        use crate::batches::Vertex;
        let v = |x: f32, y: f32, z: f32| Vertex { pos: [x, y, z], u: 0.0, normal: [0.0, 1.0, 0.0], v: 0.0, color: [1.0; 4] };
        let mut vertices = Vec::new();
        for (x, z) in [(-1.0, -1.5), (1.0, -1.5), (-1.0, 1.5), (1.0, 1.5)] {
            vertices.extend([v(x - 0.1, 0.0, z - 0.3), v(x + 0.1, 0.7, z + 0.3)]);
        }
        let source = crate::car::CarSource { parts: vec![crate::car::CarPart { vertices, indices: vec![], texture: None, color: [1.0; 4], wheel: true }] };
        let layout = wheel_layout(&source);
        assert_eq!(layout.len(), 4);
        assert!(layout.iter().all(|(c, r, w)| (c[1] - 0.35).abs() < 1e-5 && (r - 0.35).abs() < 1e-5 && (w - 0.2).abs() < 1e-5));
    }
}

//! Driving effects drawn from the pure emitters in `emitters.rs`: dust and smoke blobs, debris, tyre marks, exhaust flames and weather, rebuilt as two vertex lists each frame (one opaque draw, one blended draw).

use crate::car::{Light, BodyBox};
use crate::cull::Camera;
use crate::emitters::{flame_frame, puff_size, CarIn, Dust, EngineSmoke, Flames, Marks, Params, WheelDebris, WheelIn};
use crate::frame::{COLOR, DEPTH};
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::{Mat3, Vec3, Vec4};

const BLOB_VERTS: usize = 60;
const BLOB_REACH: f32 = 1.1;
const MAX_GHOSTS: usize = 8;
const GHOST_DUST_SHARE: usize = 4;
const GHOST_SMOKE_SHARE: usize = 2;
const BLEND_CAP: usize = 65536;
const DUST_CAP: usize = 768;
const OPAQUE_CAP: usize = (DUST_CAP + MAX_GHOSTS * (DUST_CAP / GHOST_DUST_SHARE)) * BLOB_VERTS + 256 * 6;
const FLAME_GRID: usize = 12;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vert {
    pub pos: [f32; 3],
    color: [f32; 4],
}

struct Hash(u32);

impl Hash {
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

#[derive(Clone, Debug)]
struct Particle {
    start: Vec3,
    dir: Vec3,
    speed: f32,
}

#[derive(Clone, Debug)]
pub struct Weather {
    particles: Vec<Particle>,
    size: [f32; 2],
    color: [f32; 4],
    streak: bool,
}

const WEATHER_BOX: Vec3 = Vec3::new(40.0, 20.0, 40.0);

fn scatter(count: usize, dir: Vec3, spread_deg: f32, (slowest, fastest): (f32, f32)) -> Vec<Particle> {
    let spread = spread_deg.to_radians().sin() * 0.5;
    (1..=count.max(1) as u32)
        .map(|i| {
            let mut h = Hash(i.wrapping_mul(2_246_822_519));
            let speed = h.range(slowest, fastest);
            let dir = (dir + Vec3::new(h.range(-1.0, 1.0), h.range(-1.0, 1.0), h.range(-1.0, 1.0)) * spread).normalize();
            Particle { start: Vec3::new(h.next(), h.next(), h.next()) * WEATHER_BOX, dir, speed }
        })
        .collect()
}

impl Weather {
    pub fn spawn(kind: &str, count: usize, wind_deg: Option<f32>, speed: f32) -> Option<Weather> {
        let wind = wind_deg.map_or(Vec3::ZERO, |deg| Vec3::new(deg.to_radians().cos(), 0.0, deg.to_radians().sin()));
        Some(match kind {
            "rain" => Weather { particles: scatter(count, (Vec3::NEG_Y + wind * 0.25).normalize(), 2.0, (18.0, 18.0 * 1.15)), size: [0.02, 0.45], color: [0.85, 0.87, 0.92, 0.5], streak: true },
            "snow" => {
                let s = if speed > 0.0 { speed } else { 2.4 };
                Weather { particles: scatter(count, (Vec3::NEG_Y + wind * 0.55).normalize(), 25.0, (s * 0.7, s * 1.3)), size: [0.07, 0.07], color: [0.97, 0.98, 1.0, 0.85], streak: false }
            }
            "sand" => {
                let s = if speed > 0.0 { speed } else { 10.0 };
                Weather { particles: scatter(count, wind, 8.0, (s, s * 1.15)), size: [0.12, 0.12], color: [0.62, 0.5, 0.32, 0.35], streak: false }
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct OtherCar {
    pub id: String,
    pub wheels: Vec<WheelIn>,
    pub car: CarIn,
    pub pipes: Vec<Vec4>,
    pub smoke_local: Vec3,
}

pub struct GhostFx {
    pub id: String,
    pub dust: Dust,
    pub smoke: EngineSmoke,
    pub flames: Flames,
    pub pipes: Vec<Vec4>,
    pub smoke_local: Vec3,
    car_pose: (Mat3, Vec3),
}

pub struct Effects {
    pub params: Params,
    pub dust: Dust,
    pub marks: Marks,
    pub debris: WheelDebris,
    pub smoke: Option<EngineSmoke>,
    pub flames: Option<Flames>,
    pub pipes: Vec<Vec4>,
    pub smoke_local: Vec3,
    pub ghosts: Vec<GhostFx>,
    pub no_dust: Vec<BodyBox>,
    pub nearest_ghost_m: Option<f32>,
    pub ghost_opaque: usize,
    pub ghost_blend: usize,
    pub weather: Option<Weather>,
    pub weather_drawn: usize,
    pub weather_id: String,
    seed: i64,
    time: f32,
    car_pose: Option<(Mat3, Vec3)>,
    frames: [Vec<Vec<[u8; 4]>>; 2],
    blob: Vec<Facet>,
    pub opaque: Vec<Vert>,
    pub blend: Vec<Vert>,
    pub blend_behind_ghosts: usize,
}

fn ghost_params(p: &Params) -> Params {
    let mut g = p.clone();
    g.dust_max = (p.dust_max / GHOST_DUST_SHARE).max(16);
    g.smoke_max = (p.smoke_max / GHOST_SMOKE_SHARE).max(12);
    g
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

type Facet = ([Vec3; 3], [Vec3; 3]);

fn blob() -> Vec<Facet> {
    let t = (1.0 + 5.0f32.sqrt()) * 0.5;
    let mut rng = Hash(0x2C1B_3C6D);
    let corners: Vec<Vec3> = [
        [-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t],
        [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0],
    ]
    .iter()
    .map(|c| Vec3::from(*c).normalize() * rng.range(0.8, BLOB_REACH))
    .collect();
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    FACES
        .iter()
        .map(|f| {
            let tri = [corners[f[0]], corners[f[1]], corners[f[2]]];
            (tri, tri.map(|c| c.normalize_or_zero()))
        })
        .collect()
}

impl Effects {
    pub fn new() -> Effects {
        Effects::with(Params::defaults(), 0)
    }

    pub fn with(params: Params, seed: i64) -> Effects {
        let smoke_local = Vec3::from(params.smoke_local);
        Effects {
            dust: Dust::new(&params, seed),
            marks: Marks::default(),
            debris: WheelDebris::new(&params, seed),
            smoke: None,
            flames: None,
            pipes: Vec::new(),
            smoke_local,
            ghosts: Vec::new(),
            no_dust: Vec::new(),
            nearest_ghost_m: None,
            ghost_opaque: 0,
            ghost_blend: 0,
            weather: None,
            weather_drawn: 0,
            weather_id: String::new(),
            seed,
            time: 0.0,
            car_pose: None,
            frames: Default::default(),
            blob: blob(),
            opaque: Vec::new(),
            blend: Vec::new(),
            blend_behind_ghosts: 0,
            params,
        }
    }

    pub fn set_weather(&mut self, weather: Option<Weather>) {
        self.weather = weather;
    }

    pub fn tick(&mut self, dt: f64, wheels: &[WheelIn], car: &CarIn, wet: bool) {
        self.time += dt as f32;
        self.params.wet = wet;
        self.car_pose = Some((car.basis, car.origin));
        let p = &self.params;
        self.dust.tick(p, dt, wheels);
        self.marks.tick(p, car, wheels);
        self.debris.tick(p, dt, wheels);
        let seed = self.seed;
        let smoke = self.smoke.get_or_insert_with(|| EngineSmoke::new(p, seed, car.misfires));
        smoke.tick(p, dt, car, self.smoke_local);
        let pipes = &self.pipes;
        let flames = self.flames.get_or_insert_with(|| Flames::new(seed, pipes.clone(), car.limiter_cuts));
        flames.pipes.clone_from(pipes);
        flames.tick(p, dt, car);
    }

    pub fn tick_others(&mut self, dt: f64, cars: &[OtherCar], wet: bool) {
        self.params.wet = wet;
        self.ghosts.retain(|g| cars.iter().any(|c| c.id == g.id));
        let seed_base = self.seed;
        for car in cars {
            let idx = match self.ghosts.iter().position(|g| g.id == car.id) {
                Some(i) => i,
                None => {
                    let seed = seed_base ^ (gdcompat::fnv1a32(&car.id) as i64).rotate_left(17);
                    let gp = ghost_params(&self.params);
                    self.ghosts.push(GhostFx {
                        id: car.id.clone(),
                        dust: Dust::new(&gp, seed),
                        smoke: EngineSmoke::new(&gp, seed, car.car.misfires),
                        flames: Flames::new(seed, car.pipes.clone(), car.car.limiter_cuts),
                        pipes: car.pipes.clone(),
                        smoke_local: car.smoke_local,
                        car_pose: (car.car.basis, car.car.origin),
                    });
                    self.ghosts.len() - 1
                }
            };
            let g = &mut self.ghosts[idx];
            g.pipes.clone_from(&car.pipes);
            g.smoke_local = car.smoke_local;
            g.car_pose = (car.car.basis, car.car.origin);
            let p = &self.params;
            g.dust.tick(p, dt, &car.wheels);
            g.smoke.tick(p, dt, &car.car, g.smoke_local);
            let pipes = g.pipes.clone();
            g.flames.pipes.clone_from(&pipes);
            g.flames.tick(p, dt, &car.car);
        }
    }

    pub fn retain_others(&mut self, ids: &[String]) {
        self.ghosts.retain(|g| ids.iter().any(|id| *id == g.id));
    }

    pub fn flash(&self, world_light: [f32; 3]) -> [[f32; 4]; 2] {
        let (Some(flames), Some((basis, origin)), p) = (&self.flames, self.car_pose, &self.params) else { return Default::default() };
        if flames.flash <= 0.0 || flames.pipes.is_empty() {
            return Default::default();
        }
        let middle = flames.pipes.iter().map(|p| p.truncate()).sum::<Vec3>() / flames.pipes.len() as f32;
        let color = if flames.nitrous { p.flash_nitrous } else { p.flash_color };
        let strength = p.flash_strength * flames.flash as f32;
        let [r, g, b] = [0, 1, 2].map(|i| color[i] * strength * (1.0 - world_light[i]).max(0.0));
        [(basis * middle + origin).extend(p.flash_range).to_array(), [r, g, b, 0.0]]
    }

    pub fn build(&mut self, camera: &Camera, light: &Light) {
        let eye = camera.eye();
        self.opaque.clear();
        self.blend.clear();
        self.ghost_opaque = 0;
        self.ghost_blend = 0;
        self.build_marks();
        let marks = self.blend.len();
        self.build_weather(camera, light);
        self.weather_drawn = (self.blend.len() - marks) / 6;
        let lit = |f: &Flames| f.lit && !f.pipes.is_empty();
        let need_frames = self.flames.as_ref().is_some_and(lit) || self.ghosts.iter().any(|g| lit(&g.flames));
        if need_frames && self.frames[0].is_empty() {
            self.frames = [false, true].map(|nitrous| (0..self.params.flame_frames).map(|i| flame_frame(&self.params, i, nitrous)).collect());
        }
        push_dust(&mut self.opaque, &self.params, &self.dust, &self.blob, camera, light, &self.no_dust);
        self.build_debris(eye, light);
        if let Some(smoke) = &self.smoke {
            push_smoke(&mut self.blend, &self.params, smoke, &self.blob, light);
        }
        if let (Some(flames), Some(pose)) = (&self.flames, self.car_pose) {
            push_flames(&mut self.blend, &self.params, &self.frames, flames, pose);
        }
        for g in &self.ghosts {
            let o = self.opaque.len();
            push_dust(&mut self.opaque, &self.params, &g.dust, &self.blob, camera, light, &self.no_dust);
            let b = self.blend.len();
            push_smoke(&mut self.blend, &self.params, &g.smoke, &self.blob, light);
            push_flames(&mut self.blend, &self.params, &self.frames, &g.flames, g.car_pose);
            self.ghost_opaque += self.opaque.len() - o;
            self.ghost_blend += self.blend.len() - b;
        }
        self.split_blend_at_ghost(eye, marks);
    }

    fn split_blend_at_ghost(&mut self, eye: Vec3, marks: usize) {
        self.blend_behind_ghosts = self.blend.len();
        let Some(ghost_m) = self.nearest_ghost_m else { return };
        let (behind, before): (Vec<&[Vert]>, Vec<&[Vert]>) = self.blend[marks..].chunks_exact(3).partition(|t| eye.distance(t[0].pos.into()) > ghost_m);
        self.blend_behind_ghosts = marks + behind.len() * 3;
        let sorted = [behind.concat(), before.concat()].concat();
        self.blend.truncate(marks);
        self.blend.extend(sorted);
    }

    fn build_marks(&mut self) {
        for ribbon in &self.marks.ribbons {
            let pts = &ribbon.points;
            for (a, b) in pts.iter().zip(pts.iter().skip(1)).filter(|(_, b)| b.connected) {
                let c = [0.0, 0.0, 0.0, b.alpha];
                let v = |p: Vec3| Vert { pos: p.to_array(), color: c };
                self.blend.extend([v(a.left), v(a.right), v(b.right), v(a.left), v(b.right), v(b.left)]);
            }
        }
    }

    fn build_weather(&mut self, camera: &Camera, l: &Light) {
        let Some(w) = &self.weather else { return };
        let eye = camera.eye();
        let reach = w.size[0].hypot(w.size[1]) * 0.5;
        let a = w.color[3];
        let ambient = Vec3::from(l.ground).lerp(Vec3::from(l.sky), 0.5) + Vec3::from(l.sun) * 0.5;
        let rgb = Vec3::from_slice(&w.color[..3]) * Vec3::ONE.lerp(ambient, l.amount) * Vec3::from(l.world) * a;
        let color = [rgb.x, rgb.y, rgb.z, a];
        let room = BLEND_CAP.saturating_sub(self.blend.len()) / 6;
        for Particle { start, dir, speed } in w.particles.iter().take(room) {
            let from_eye = wrap(*start + *dir * *speed * self.time - eye, WEATHER_BOX) - WEATHER_BOX * 0.5;
            let p = eye + from_eye;
            if !camera.sees(p, reach) {
                continue;
            }
            let (right, up) = if w.streak {
                (dir.cross(eye - p).normalize_or_zero() * (w.size[0] * 0.5), *dir * (w.size[1] * 0.5))
            } else {
                let to_eye = Vec3::new(eye.x - p.x, 0.0, eye.z - p.z);
                (Vec3::Y.cross(to_eye).normalize_or_zero() * (w.size[0] * 0.5), Vec3::Y * (w.size[1] * 0.5))
            };
            let v = |q: Vec3| Vert { pos: q.to_array(), color };
            self.blend.extend([v(p - up - right), v(p - up + right), v(p + up + right), v(p - up - right), v(p + up + right), v(p + up - right)]);
        }
    }

    fn build_debris(&mut self, eye: Vec3, l: &Light) {
        let world = Vec3::from(l.world);
        let right_of = |p: Vec3| Vec3::Y.cross(eye - p).normalize_or_zero();
        for d in self.debris.pool.items.iter().filter(|d| d.life > 0.0) {
            let right = right_of(d.pos);
            let up = right.cross((eye - d.pos).normalize_or_zero());
            let (c, s) = (d.roll.cos(), d.roll.sin());
            let col0 = (right * c + up * s) * d.half[0];
            let col1 = (up * c - right * s) * d.half[1];
            let color = (Vec3::from_slice(&d.color[..3]) * world).extend(0.0).to_array();
            let v = |q: Vec3| Vert { pos: q.to_array(), color };
            let (a, b, e, f) = (d.pos - col0 - col1, d.pos + col0 - col1, d.pos + col0 + col1, d.pos - col0 + col1);
            self.opaque.extend([v(a), v(b), v(e), v(a), v(e), v(f)]);
        }
    }

}

fn push_dust(opaque: &mut Vec<Vert>, p: &Params, dust: &Dust, blob: &[Facet], camera: &Camera, l: &Light, no_dust: &[BodyBox]) {
    let eye = camera.eye();
    let (sun, sky, ground) = (Vec3::from(l.sun), Vec3::from(l.sky), Vec3::from(l.ground));
    let to_sun = Vec3::from(l.dir).normalize_or_zero();
    let world = Vec3::from(l.world);
    for (slot, puff) in dust.pool.items.iter().enumerate().filter(|(_, q)| q.life > 0.0) {
        let dissolve = dust.dissolve(slot, p);
        let stretch = BLOB_REACH * puff.shape.x_axis.length().max(puff.shape.y_axis.length()).max(puff.shape.z_axis.length());
        let room = no_dust.iter().map(|b| b.distance(puff.pos)).fold(f32::INFINITY, f32::min);
        let scale = (smoothstep(p.dust_hide_m, p.dust_show_m, puff.pos.distance(eye)) * puff_size(p, puff.age())).min(room / stretch);
        let reach = stretch * scale;
        if scale <= 0.0 || !camera.sees(puff.pos, reach) {
            continue;
        }
        let normal_m = puff.shape.inverse().transpose();
        for &(tri, normals) in blob {
            for (c, n) in tri.into_iter().zip(normals) {
                let wn = (normal_m * n).normalize_or_zero();
                let ambient = ground.lerp(sky, wn.y * 0.5 + 0.5);
                let lit = Vec3::ONE.lerp(ambient + sun * wn.dot(to_sun).max(0.0), l.amount) * world;
                let rgb = (puff.color * lit).min(Vec3::ONE);
                opaque.push(Vert { pos: (puff.pos + puff.shape * (c * scale)).to_array(), color: [rgb.x, rgb.y, rgb.z, dissolve] });
            }
        }
    }
}

fn push_smoke(blend: &mut Vec<Vert>, p: &Params, smoke: &EngineSmoke, blob: &[Facet], l: &Light) {
    let (rgb, size) = (Vec3::from_slice(&p.smoke_color[..3]) * Vec3::from(l.world), p.smoke_size);
    for s in smoke.pool.items.iter().filter(|s| s.life > 0.0) {
        let (a, r) = (s.alpha(p), size * s.scale(p));
        if a <= 0.0 {
            continue;
        }
        let color = (rgb * a).extend(a).to_array();
        for (tri, _) in blob {
            for c in tri {
                blend.push(Vert { pos: (s.pos + *c * r).to_array(), color });
            }
        }
    }
}

fn push_flames(blend: &mut Vec<Vert>, p: &Params, frames: &[Vec<Vec<[u8; 4]>>; 2], flames: &Flames, car: (Mat3, Vec3)) {
    let frames = &frames[flames.nitrous as usize];
    if !flames.lit || flames.pipes.is_empty() || frames.is_empty() {
        return;
    }
    let texels = &frames[flames.frame % frames.len()];
    let size = p.flame_texture_px;
    let (len, width, tint) = (p.flame_length, p.flame_width, p.flame_tint);
    let g = FLAME_GRID;
    for pipe in &flames.pipes {
        let yaw = pipe.w.to_radians();
        let axis = car.0 * Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let root = car.0 * pipe.truncate() + car.1;
        let across = [car.0 * Vec3::new(yaw.cos(), 0.0, -yaw.sin()), car.0 * Vec3::Y];
        for side in across {
            let at = |i: usize, j: usize| -> Vert {
                let (u, v) = (i as f32 / g as f32, j as f32 / g as f32);
                let t = texels[((j * (size - 1)) / g) * size + (i * (size - 1)) / g];
                let a = t[3] as f32 / 255.0 * tint[3];
                let rgb = [t[0] as f32 / 255.0 * tint[0] * a, t[1] as f32 / 255.0 * tint[1] * a, t[2] as f32 / 255.0 * tint[2] * a, 0.0];
                let pos = root + axis * ((1.0 - v) * len) + side * ((u - 0.5) * width);
                Vert { pos: pos.to_array(), color: rgb }
            };
            for j in 0..g {
                for i in 0..g {
                    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                    blend.extend([a, b, c, a, c, d]);
                }
            }
        }
    }
}

fn wrap(v: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(v.x.rem_euclid(b.x), v.y.rem_euclid(b.y), v.z.rem_euclid(b.z))
}

impl Default for Effects {
    fn default() -> Effects {
        Effects::new()
    }
}

pub fn wheel_layout(source: &crate::car::CarSource) -> Vec<([f32; 3], f32, f32)> {
    source.wheels.iter().map(|w| (w.hub, w.radius, w.width)).collect()
}

pub struct EffectsPass {
    pub fx: Effects,
    opaque_pipe: wgpu::RenderPipeline,
    blend_pipe: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    opaque_buf: wgpu::Buffer,
    blend_buf: wgpu::Buffer,
    counts: [u32; 2],
    blend_split: u32,
}

impl EffectsPass {
    pub fn new(device: &wgpu::Device) -> EffectsPass {
        let buffer = |label: &str, size: u64, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let stride = std::mem::size_of::<Vert>() as u64;
        let uniform = buffer("effects", 64 + std::mem::size_of::<crate::material::LightRows>() as u64, wgpu::BufferUsages::UNIFORM);
        let opaque_buf = buffer("effects opaque", OPAQUE_CAP as u64 * stride, wgpu::BufferUsages::VERTEX);
        let blend_buf = buffer("effects blend", BLEND_CAP as u64 * stride, wgpu::BufferUsages::VERTEX);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effects"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effects"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("effects"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("../shaders/headlight.wgsl"), include_str!("../shaders/effects.wgsl")).into()) });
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
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: depth_write, depth_compare: wgpu::CompareFunction::GreaterEqual, stencil: Default::default(), bias: Default::default() }),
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
            blend_pipe: make("fs_blend", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), false),
            uniform,
            bind_group,
            opaque_buf,
            blend_buf,
            counts: [0; 2],
            blend_split: 0,
        }
    }

    pub fn upload(&mut self, queue: &wgpu::Queue, camera: &Camera, light: &Light, headlights: &crate::material::LightRows) {
        self.fx.build(camera, light);
        let cap = |buf: &wgpu::Buffer| (buf.size() / std::mem::size_of::<Vert>() as u64) as usize;
        let opaque = &self.fx.opaque[..self.fx.opaque.len().min(cap(&self.opaque_buf))];
        let blend = &self.fx.blend[..self.fx.blend.len().min(cap(&self.blend_buf))];
        queue.write_buffer(&self.uniform, 0, cast_slice(&camera.view_proj));
        queue.write_buffer(&self.uniform, 64, cast_slice(headlights));
        queue.write_buffer(&self.opaque_buf, 0, cast_slice(opaque));
        queue.write_buffer(&self.blend_buf, 0, cast_slice(blend));
        self.counts = [opaque.len() as u32, blend.len() as u32];
        self.blend_split = self.counts[1].min(self.fx.blend_behind_ghosts as u32);
    }

    pub fn warm(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.bind_group, &[]);
        for (pipeline, vertices) in [(&self.opaque_pipe, &self.opaque_buf), (&self.blend_pipe, &self.blend_buf)] {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..3, 0..1);
        }
    }

    pub fn draw_behind_ghosts(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.bind_group, &[]);
        if self.counts[0] > 0 {
            pass.set_pipeline(&self.opaque_pipe);
            pass.set_vertex_buffer(0, self.opaque_buf.slice(..));
            pass.draw(0..self.counts[0], 0..1);
        }
        self.draw_blend(pass, 0..self.blend_split);
    }

    pub fn draw_before_ghosts(&self, pass: &mut wgpu::RenderPass<'_>) {
        self.draw_blend(pass, self.blend_split..self.counts[1]);
    }

    fn draw_blend(&self, pass: &mut wgpu::RenderPass<'_>, vertices: std::ops::Range<u32>) {
        if !vertices.is_empty() {
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.blend_pipe);
            pass.set_vertex_buffer(0, self.blend_buf.slice(..));
            pass.draw(vertices, 0..1);
        }
    }

    pub fn stats(&self, rows: &mut Vec<crate::stats::Row>) {
        let drops = self.fx.weather_drawn as u64;
        crate::stats::add(rows, "weather particles", (0, 0), drops, drops * 2, 0);
        let (ghost_o, ghost_b) = (self.fx.ghost_opaque as u64 / 3, self.fx.ghost_blend as u64 / 3);
        let blend_draws = (self.blend_split > 0) as u32 + (self.counts[1] > self.blend_split) as u32;
        for (name, verts, draws) in [("fx solid", self.counts[0], (self.counts[0] > 0) as u32), ("fx blended", self.counts[1], blend_draws)] {
            let own = if name == "fx blended" { drops * 2 + ghost_b } else { ghost_o };
            let tris = (verts as u64 / 3).saturating_sub(own);
            crate::stats::add(rows, name, (0, 0), (verts > 0) as u64, tris, draws);
        }
        if ghost_o + ghost_b > 0 {
            crate::stats::add(rows, "ghost effects", (0, 0), self.fx.ghosts.len() as u64, ghost_o + ghost_b, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emitters::Puff;

    fn seeing_all(eye: Vec3) -> Camera {
        Camera { planes: [[0.0; 4]; 6], pos_radius: eye.extend(0.0).to_array(), view_proj: Default::default(), info: [0; 4] }
    }

    fn wheel(speed: f32) -> WheelIn {
        WheelIn { contact: true, radius: 0.35, pos: Vec3::new(0.0, 0.35, 0.0), vel: Vec3::Z * speed, forward: Vec3::Z, omega: speed as f64 / 0.35, grip_usage: 0.0, long_grip_usage: 0.0, force_n: Params::defaults().mark_gravel_full_force, driven: false, front: false, road_weight: 1.0, tarmac_weight: 0.0, ice_weight: 0.0, snowy: false }
    }

    fn roll(fx: &mut Effects, w: WheelIn, wet: bool) {
        fx.tick(1.0 / 60.0, &[w], &CarIn { vel: w.vel, ..CarIn::at_rest(w.pos) }, wet);
    }

    #[test]
    fn driving_on_gravel_lays_marks_and_dust_but_standing_still_does_not() {
        let mut fx = Effects::new();
        for t in 0..120 {
            let mut w = wheel(20.0);
            w.pos.z = t as f32 / 3.0;
            roll(&mut fx, w, false);
        }
        assert!(fx.dust.live() > 0);
        assert!(fx.marks.ribbons[0].quads() > 0);
        let mut still = Effects::new();
        for _ in 0..120 {
            roll(&mut still, wheel(0.0), false);
        }
        assert_eq!(still.dust.live(), 0);
        assert!(still.marks.ribbons.iter().all(|r| r.quads() == 0));
    }

    #[test]
    fn the_opaque_buffer_holds_the_dust_of_a_full_lobby() {
        let p = Params::defaults();
        let puffs = p.dust_max + MAX_GHOSTS * ghost_params(&p).dust_max;
        let needed = puffs * BLOB_VERTS + p.debris_max * 6;
        assert!(needed <= OPAQUE_CAP, "{needed} vertices do not fit in {OPAQUE_CAP}");
    }

    #[test]
    fn a_trail_longer_than_the_pool_dissolves_at_its_end_instead_of_popping() {
        let mut p = Params::defaults();
        (p.dust_max, p.dust_spacing, p.dust_lifetime, p.dust_min_speed) = (64, 0.5, 1000.0, 1.0);
        let fresh = 1.0 - p.dust_start_opacity as f32;
        let mut fx = Effects::with(p, 0);
        let mut drive = |ticks: std::ops::Range<usize>| {
            for t in ticks {
                let mut w = wheel(30.0);
                w.pos.z = t as f32 * 0.5;
                roll(&mut fx, w, false);
            }
            fx.build(&seeing_all(Vec3::new(0.0, 500.0, 0.0)), &Light::default());
            let mut trail: Vec<(f32, f32)> = fx.opaque.chunks(BLOB_VERTS).map(|puff| (puff[0].pos[2], puff[0].color[3])).collect();
            trail.sort_by(|a, b| a.0.total_cmp(&b.0));
            trail
        };
        let short = drive(0..20);
        assert!(short.iter().all(|(_, gone)| (gone - fresh).abs() < 0.05), "a trail with room to grow stays at its starting opacity: {short:?}");
        let full = drive(20..200);
        assert_eq!(full.len(), 64);
        assert!(full[0].1 > 0.9, "the puff about to be reused has dissolved: {:?}", full[0]);
        assert!(full[32..].iter().all(|(_, gone)| (gone - fresh).abs() < 0.05), "the newer half stays at its starting opacity: {full:?}");
    }

    #[test]
    fn dust_out_of_view_is_left_out_and_dust_at_the_edge_of_the_view_is_not() {
        let mut p = Params::defaults();
        (p.dust_max, p.dust_spacing, p.dust_lifetime, p.dust_min_speed) = (256, 0.2, 1000.0, 1.0);
        let mut fx = Effects::with(p, 0);
        for t in 0..100 {
            let mut w = wheel(30.0);
            w.pos.z = t as f32 * 0.5;
            roll(&mut fx, w, false);
        }
        let eye = Vec3::new(0.0, 5.0, 25.0);
        let puffs = |fx: &Effects| fx.opaque.chunks(BLOB_VERTS).map(|c| c.iter().map(|v| v.pos).collect::<Vec<_>>()).collect::<Vec<_>>();
        fx.build(&seeing_all(eye), &Light::default());
        let all = puffs(&fx);
        let mut ahead = seeing_all(eye);
        ahead.planes[0] = [0.0, 0.0, 1.0, -eye.z];
        fx.build(&ahead, &Light::default());
        let drawn = puffs(&fx);
        let in_view = |puff: &&Vec<[f32; 3]>| puff.iter().any(|v| v[2] > eye.z);
        assert!(all.iter().filter(in_view).all(|puff| drawn.contains(puff)), "every puff with a corner in view is drawn");
        assert!(drawn.len() < all.len() * 3 / 4, "{} of {} puffs drawn with half the trail behind the camera", drawn.len(), all.len());
    }

    #[test]
    fn dust_stays_out_of_the_body_it_is_under_and_keeps_its_size_clear_of_it() {
        let mut fx = Effects::new();
        let puff = |x: f32| Puff { pos: Vec3::new(x, 0.3, 0.0), vel: Vec3::ZERO, life: 0.5, max_life: 1.0, shape: Mat3::from_diagonal(Vec3::new(1.2, 0.9, 0.8)), color: Vec3::ONE };
        fx.dust.pool.emit(puff(0.0));
        fx.dust.pool.emit(puff(20.0));
        let mut drawn = |no_dust: Vec<BodyBox>| {
            fx.no_dust = no_dust;
            fx.build(&seeing_all(Vec3::new(0.0, 500.0, 0.0)), &Light::default());
            fx.opaque.chunks(BLOB_VERTS).map(|c| c.iter().map(|v| Vec3::from(v.pos)).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let at = |x: f32| BodyBox::new(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0], [Vec3::new(-0.8, 0.6, -1.7), Vec3::new(0.8, 1.7, 1.7)]);
        let top = |puff: &[Vec3]| puff.iter().map(|v| v.y).fold(f32::MIN, f32::max);
        let open = drawn(vec![]);
        assert!(top(&open[0]) > 0.6, "with no car above, the puff is taller than the bed floor");
        let under = drawn(vec![at(100.0), at(0.0)]);
        assert!(top(&under[0]) <= 0.6 && top(&under[0]) > 0.4, "dust under a car stops at its floor: {}", top(&under[0]));
        assert_eq!(under[1], open[1], "dust away from the cars is untouched");
        assert_eq!(drawn(vec![BodyBox::new(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -0.5, 0.0], [Vec3::new(-0.8, 0.6, -1.7), Vec3::new(0.8, 1.7, 1.7)])]).len(), 1, "dust inside a body is not drawn");
    }

    #[test]
    fn wet_roads_raise_no_dust() {
        let mut fx = Effects::new();
        for _ in 0..120 {
            roll(&mut fx, wheel(20.0), true);
        }
        assert_eq!(fx.dust.live(), 0);
    }

    #[test]
    fn icy_ground_raises_no_dust_but_snowy_gravel_does() {
        let wheel = |ice_weight| WheelIn { contact: true, radius: 0.35, pos: Vec3::new(0.0, 0.35, 0.0), vel: Vec3::new(0.0, 0.0, 20.0), forward: Vec3::new(0.0, 0.0, -1.0), omega: -20.0 / 0.35, grip_usage: 0.0, long_grip_usage: 0.0, force_n: 0.0, driven: true, front: true, road_weight: 1.0, tarmac_weight: 0.0, ice_weight, snowy: true };
        let live = |ice| {
            let mut fx = Effects::new();
            let car = CarIn { basis: Mat3::IDENTITY, origin: Vec3::ZERO, vel: Vec3::new(0.0, 0.0, -20.0), misfires: 0, limiter_cuts: 0, nitrous: false };
            let a = OtherCar { id: "a".into(), wheels: vec![wheel(ice)], car, pipes: Vec::new(), smoke_local: Vec3::new(0.0, 0.4, -1.2) };
            for _ in 0..40 {
                fx.tick_others(1.0 / 60.0, &[a.clone()], false);
            }
            fx.ghosts[0].dust.live()
        };
        assert!(live(0.0) > 0);
        assert_eq!(live(1.0), 0);
    }

    #[test]
    fn ghost_cars_keep_their_own_dust_smoke_and_flames() {
        let mut fx = Effects::new();
        let wheel = WheelIn { contact: true, radius: 0.35, pos: Vec3::new(0.0, 0.35, 0.0), vel: Vec3::new(0.0, 0.0, 20.0), forward: Vec3::new(0.0, 0.0, -1.0), omega: -20.0 / 0.35, grip_usage: 0.0, long_grip_usage: 0.0, force_n: 0.0, driven: true, front: true, road_weight: 1.0, tarmac_weight: 0.0, ice_weight: 0.0, snowy: false };
        let car = |limiter, misfires| CarIn { basis: Mat3::IDENTITY, origin: Vec3::ZERO, vel: Vec3::new(0.0, 0.0, -20.0), misfires, limiter_cuts: limiter, nitrous: false };
        let pipes = vec![Vec4::new(0.35, 0.28, 2.5, 0.0)];
        let mut a = OtherCar { id: "a".into(), wheels: vec![wheel], car: car(0, 0), pipes: pipes.clone(), smoke_local: Vec3::new(0.0, 0.4, -1.2) };
        let b = OtherCar { id: "b".into(), wheels: vec![wheel], car: car(0, 0), pipes: pipes.clone(), smoke_local: Vec3::new(0.0, 0.4, -1.2) };
        for _ in 0..40 {
            fx.tick_others(1.0 / 60.0, &[a.clone(), b.clone()], false);
        }
        assert_eq!(fx.dust.live(), 0, "the player car is untouched");
        assert_eq!(fx.ghosts.len(), 2);
        assert!(fx.ghosts.iter().all(|g| g.dust.live() > 0), "each ghost raises its own dust");
        a.car.misfires = 1;
        a.car.limiter_cuts = 1;
        fx.tick_others(1.0 / 60.0, &[a.clone()], false);
        assert_eq!(fx.ghosts.len(), 1, "a car that leaves drops its effect state");
        let g = &fx.ghosts[0];
        assert!(g.smoke.live() > 0, "a misfire puffs engine smoke");
        assert!(g.flames.lit, "a limiter cut lights the exhaust flame");
        fx.build(&seeing_all(Vec3::new(0.0, 2.0, 4.0)), &Light::default());
        assert!(fx.ghost_opaque > 0 && fx.ghost_blend > 0, "ghost particles join the shared vertex lists");
    }

    fn flaming(nitrous: bool) -> Effects {
        let mut fx = Effects::new();
        let p = &mut fx.params;
        (p.flames_enabled, p.flame_frames, p.flame_pop_seconds, p.flame_tint) = (true, 2, 0.05, [1.0; 4]);
        (p.flame_hot, p.flame_cool) = ([1.0, 0.5, 0.0, 1.0], [1.0, 0.5, 0.0, 1.0]);
        (p.flame_nitrous_hot, p.flame_nitrous_cool) = ([0.0, 0.5, 1.0, 1.0], [0.0, 0.5, 1.0, 1.0]);
        (p.flash_color, p.flash_nitrous) = ([1.0, 0.5, 0.0, 1.0], [0.0, 0.5, 1.0, 1.0]);
        (p.flash_strength, p.flash_range, p.flash_seconds) = (0.5, 6.0, 0.1);
        fx.pipes = vec![Vec4::new(-0.5, 0.3, 2.0, 0.0), Vec4::new(0.5, 0.3, 2.0, 0.0)];
        let mut car = CarIn::at_rest(Vec3::new(10.0, 0.0, 0.0));
        fx.tick(0.01, &[], &car, false);
        (car.nitrous, car.limiter_cuts) = (nitrous, !nitrous as i64);
        fx.tick(0.01, &[], &car, false);
        fx
    }

    #[test]
    fn a_flame_lights_the_world_from_between_its_pipes_only_as_far_as_the_weather_is_dark() {
        let fx = flaming(false);
        assert_eq!(fx.flash([0.0; 3]), [[10.0, 0.3, 2.0, 6.0], [0.5, 0.25, 0.0, 0.0]]);
        assert_eq!(fx.flash([0.5; 3])[1], [0.25, 0.125, 0.0, 0.0]);
        assert_eq!(fx.flash([1.0; 3])[1], [0.0; 4], "no flash in full day");
    }

    #[test]
    fn a_nitrous_flame_and_its_light_are_blue_and_a_backfires_are_not() {
        for nitrous in [false, true] {
            let mut fx = flaming(nitrous);
            fx.build(&seeing_all(Vec3::new(10.0, 2.0, 8.0)), &Light::default());
            let sum = fx.blend.iter().fold([0.0; 3], |s, v| [s[0] + v.color[0], s[1] + v.color[1], s[2] + v.color[2]]);
            let light = fx.flash([0.0; 3])[1];
            assert_eq!(sum[2] > sum[0], nitrous, "flame {sum:?}");
            assert_eq!(light[2] > light[0], nitrous, "light {light:?}");
        }
    }

    #[test]
    fn a_rolling_cars_dust_drifts_the_same_whatever_its_wheel_size() {
        let drift = |radius: f64| {
            let speed = 20.0;
            let forward = Vec3::Z;
            let wheel = WheelIn { contact: true, radius, pos: Vec3::new(0.0, radius as f32, 0.0), vel: forward * speed, forward, omega: speed as f64 / radius, grip_usage: 0.0, long_grip_usage: 0.0, force_n: 0.0, driven: false, front: false, road_weight: 1.0, tarmac_weight: 0.0, ice_weight: 0.0, snowy: false };
            let car = OtherCar { id: "a".into(), wheels: vec![wheel], car: CarIn::at_rest(Vec3::ZERO), pipes: Vec::new(), smoke_local: Vec3::ZERO };
            let mut fx = Effects::new();
            for _ in 0..10 {
                fx.tick_others(1.0 / 60.0, &[car.clone()], false);
            }
            let puff = fx.ghosts[0].dust.pool.items.iter().find(|p| p.life > 0.0).copied().expect("a rolling car raises dust");
            (puff.pos, puff.vel)
        };
        let (small, large) = (drift(0.25), drift(0.45));
        assert!(small.0.distance(large.0) < 1e-3, "dust starts at the ground: {small:?} {large:?}");
        assert!(small.1.distance(large.1) < 1e-3, "a rolling tyre throws no dust: {small:?} {large:?}");
    }

    #[test]
    fn engine_smoke_and_flung_grass_darken_with_the_world_light() {
        let mut fx = Effects::new();
        fx.params.smoke_color = [0.4, 0.4, 0.4, 0.5];
        let mut smoke = EngineSmoke::new(&fx.params, 0, 0);
        smoke.pool.emit(crate::emitters::Smoke { pos: Vec3::ZERO, vel: Vec3::ZERO, life: 1.0, max_life: 1.0 });
        fx.smoke = Some(smoke);
        fx.debris.pool.emit(crate::emitters::Debris { pos: Vec3::ZERO, vel: Vec3::ZERO, life: 1.0, roll: 0.0, half: [0.1; 2], color: [0.2, 0.6, 0.1, 1.0] });
        let mut colors = |world: f32| {
            fx.build(&seeing_all(Vec3::new(0.0, 2.0, 10.0)), &Light { world: [world; 3], ..Light::default() });
            [fx.blend[0].color, fx.opaque[0].color]
        };
        let (day, night) = (colors(1.0), colors(0.25));
        for (name, day, night) in [("smoke", day[0], night[0]), ("grass", day[1], night[1])] {
            assert!(day[1] > 0.0, "{name} has a colour by day");
            assert!((night[1] - day[1] * 0.25).abs() < 1e-6, "{name} glows in the dark: {night:?} against {day:?}");
            assert_eq!(night[3], day[3], "{name} is as solid at night as by day");
        }
    }

    #[test]
    fn weather_wraps_into_a_box_around_the_camera() {
        let mut fx = Effects::new();
        fx.set_weather(Weather::spawn("snow", 50, Some(90.0), 2.4));
        fx.build(&seeing_all(Vec3::new(100.0, 5.0, -40.0)), &Light::default());
        let eye = Vec3::new(100.0, 5.0, -40.0);
        assert!(!fx.blend.is_empty());
        assert!(fx.blend.iter().all(|v| (Vec3::from(v.pos) - eye).abs().max_element() < 21.0));
    }

    #[test]
    fn weather_out_of_view_is_left_out_and_weather_at_the_edge_of_the_view_is_not() {
        for kind in ["rain", "snow", "sand"] {
            let mut fx = Effects::new();
            fx.set_weather(Weather::spawn(kind, 2000, Some(90.0), 0.0));
            let eye = Vec3::new(100.0, 5.0, -40.0);
            let mut drawn = |camera: &Camera| {
                fx.build(camera, &Light::default());
                assert_eq!(fx.weather_drawn, fx.blend.len() / 6);
                fx.blend.chunks(6).map(|quad| quad.iter().map(|v| v.pos).collect::<Vec<_>>()).collect::<Vec<_>>()
            };
            let all = drawn(&seeing_all(eye));
            assert_eq!(all.len(), 2000);
            let mut ahead = seeing_all(eye);
            ahead.planes[0] = [0.0, 0.0, 1.0, -eye.z];
            let seen = drawn(&ahead);
            let in_view = |quad: &&Vec<[f32; 3]>| quad.iter().any(|v| v[2] > eye.z);
            assert!(all.iter().filter(in_view).all(|quad| seen.contains(quad)), "{kind}: every particle with a corner in view is drawn");
            assert!(seen.len() < all.len() * 3 / 5, "{kind}: {} of {} drawn with half of them behind the camera", seen.len(), all.len());
        }
    }

    #[test]
    fn rain_streaks_lean_the_way_the_wind_blows_and_hang_straight_without_wind() {
        let lean = |wind_deg: Option<f32>| {
            let mut fx = Effects::new();
            fx.set_weather(Weather::spawn("rain", 200, wind_deg, 0.0));
            fx.build(&seeing_all(Vec3::ZERO), &Light::default());
            let streaks = fx.blend.chunks(6).map(|q| (Vec3::from(q[2].pos) - Vec3::from(q[1].pos)).normalize());
            streaks.sum::<Vec3>() / 200.0
        };
        let (calm, east, south) = (lean(None), lean(Some(0.0)), lean(Some(90.0)));
        assert!(calm.y < -0.99 && calm.x.abs() < 0.01 && calm.z.abs() < 0.01, "{calm:?}");
        assert!(east.x > 0.1 && east.z.abs() < 0.01 && east.y < -0.5, "{east:?}");
        assert!(south.z > 0.1 && south.x.abs() < 0.01 && south.y < -0.5, "{south:?}");
    }
}

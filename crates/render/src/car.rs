//! The player's car: body and wheels baked from `car.tscn.tapn` into a few merged parts, plus the soft ground shadow under it.

use crate::batches::Vertex;
use crate::crumple::{split, Body};
use crate::frame::{COLOR, DEPTH};
use crate::texture::upload_rgba8;
use assets::scene::Scene;
use assets::texture::Texture;
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::cell::{Cell, Ref, RefCell};
use std::sync::Arc;

pub struct CarPart {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub texture: Option<Texture>,
    pub color: [f32; 4],
    pub wheel: bool,
    pub wheel_index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelMount {
    pub hub: [f32; 3],
    pub radius: f32,
    pub width: f32,
    pub front: bool,
    pub room: f32,
}

impl WheelMount {
    pub fn held_in_arch(&self, hub_y: f32, moved_y: f32) -> f32 {
        let rest = self.hub[1] + moved_y;
        let slowing = ARCH_EASE_M.min(self.room);
        let past = hub_y - rest - (self.room - slowing);
        if past <= 0.0 || self.room.is_infinite() {
            return hub_y;
        }
        let eased = if slowing > 0.0 { slowing * (1.0 - (-past / slowing).exp()) } else { 0.0 };
        rest + self.room - slowing + eased
    }
}

pub type RigPiece = [[f32; 4]; 3];
pub type PoseRig = dyn Fn(&mut [WheelPose], &[Vec3]) -> Vec<RigPiece> + Send + Sync;

#[derive(Clone)]
pub struct Rig {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub pose: Arc<PoseRig>,
}

const ARCH_EASE_M: f32 = 0.04;
pub const MAX_RIG_PIECES: usize = 192;
const PLAYERS_CAR_ALPHA: f32 = 0.0;

#[derive(Default)]
pub struct CarSource {
    pub parts: Vec<CarPart>,
    pub wheels: Vec<WheelMount>,
    pub rig: Option<Rig>,
}

impl CarSource {
    pub fn points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.parts.iter().flat_map(move |p| {
            let hub = self.wheels.get(p.wheel_index).filter(|_| p.wheel).map_or(Vec3::ZERO, |w| Vec3::from(w.hub));
            p.vertices.iter().map(move |v| Vec3::from(v.pos) + hub)
        })
    }

    fn lowest(&self) -> f32 {
        self.points().map(|p| p.y).reduce(f32::min).unwrap_or(0.0)
    }

    pub fn space_above_wheels(&self) -> Option<[Vec3; 2]> {
        let wheel_top = self.wheels.iter().map(|w| w.hub[1] + w.radius).reduce(f32::max)?;
        let mut body = self.parts.iter().filter(|p| !p.wheel).flat_map(|p| &p.vertices).map(|v| Vec3::from(v.pos));
        let first = body.next()?;
        let (lo, hi) = body.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
        (hi.y > wheel_top).then(|| [lo.with_y(lo.y.max(wheel_top)), hi])
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BodyBox {
    from_world: Mat4,
    bounds: [Vec3; 2],
}

impl BodyBox {
    pub fn new(pose: &[f32; 12], bounds: [Vec3; 2]) -> BodyBox {
        BodyBox { from_world: pose_matrix(pose).inverse(), bounds }
    }

    pub fn distance(&self, point: Vec3) -> f32 {
        let p = self.from_world.transform_point3(point);
        p.distance(p.clamp(self.bounds[0], self.bounds[1]))
    }

    pub fn unit_rows(&self) -> [[f32; 4]; 3] {
        let (centre, half) = ((self.bounds[0] + self.bounds[1]) / 2.0, (self.bounds[1] - self.bounds[0]) / 2.0);
        std::array::from_fn(|i| ((self.from_world.row(i) - Vec4::W * centre[i]) / half[i].max(1e-3)).to_array())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelSpec {
    pub track: f32,
    pub wheelbase: f32,
    pub radius: f32,
    pub width_front: f32,
    pub width_rear: f32,
    pub drop_front: f32,
    pub drop_rear: f32,
}

fn rotate(m: &[f64], v: [f32; 3]) -> [f32; 3] {
    let v = [v[0] as f64, v[1] as f64, v[2] as f64];
    let c = |i: usize| m[i] * v[0] + m[3 + i] * v[1] + m[6 + i] * v[2];
    [c(0) as f32, c(1) as f32, c(2) as f32]
}

fn color_of(material: &serde_json::Value) -> [f32; 4] {
    let key = if material["class"] == "ShaderMaterial" { "shader_parameter/albedo_color" } else { "albedo_color" };
    let mut out = [1.0; 4];
    if let Some(a) = material[key].as_array() {
        for (o, v) in out.iter_mut().zip(a) {
            *o = v.as_f64().unwrap_or(1.0) as f32;
        }
    }
    out
}

fn texture_of(material: &serde_json::Value) -> Option<String> {
    let key = if material["class"] == "ShaderMaterial" { "shader_parameter/albedo_texture" } else { "albedo_texture" };
    material[key].as_str().and_then(|s| s.strip_prefix("res://")).map(String::from)
}

pub fn from_scene(scene: &Scene, body: &str, spec: &WheelSpec, wheel_texture: Option<&str>, mut load: impl FnMut(&str) -> Option<Texture>) -> Result<CarSource, String> {
    let prefix = format!("{body}/");
    let mut keys: Vec<(Option<String>, [u32; 4], Option<usize>)> = Vec::new();
    let mut wheels: Vec<WheelMount> = Vec::new();
    let mut parts: Vec<CarPart> = Vec::new();
    if !scene.nodes.iter().any(|n| n.path == body || n.path.starts_with(&prefix)) {
        return Err(format!("car scene has no body node {body}"));
    }
    for node in &scene.nodes {
        let wheel = node.path.starts_with("Wheel") && node.path.ends_with("/Tire");
        let wing = node.path.rsplit('/').next().is_some_and(|n| n.contains("_aero"));
        if !(wheel || node.path == body || node.path.starts_with(&prefix)) || node.mesh < 0 || wing {
            continue;
        }
        if node.transform.len() < 12 {
            return Err(format!("car scene node {} has no full transform", node.path));
        }
        let m = node.mesh as usize;
        let wheel_index = wheel.then(|| {
            let (front, right) = (node.transform[11] < 0.0, node.transform[9] > 0.0);
            let (width, drop) = if front { (spec.width_front, spec.drop_front) } else { (spec.width_rear, spec.drop_rear) };
            let hub = [if right { 0.5 } else { -0.5 } * spec.track, node.transform[10] as f32 + drop, if front { -0.5 } else { 0.5 } * spec.wheelbase];
            let mount = WheelMount { hub, radius: spec.radius, width, front, room: f32::INFINITY };
            wheels.iter().position(|w| *w == mount).unwrap_or_else(|| {
                wheels.push(mount);
                wheels.len() - 1
            })
        });
        for (s, surface) in scene.meshes[m].iter().enumerate() {
            let material = &scene.materials[node.materials.get(s).copied().unwrap_or(surface.material).max(0) as usize];
            let mut tex = texture_of(material);
            if wheel {
                tex = wheel_texture.map(String::from);
            }
            let color = color_of(material);
            let key = (tex.clone(), color.map(f32::to_bits), wheel_index);
            let at = match keys.iter().position(|k| *k == key) {
                Some(i) => i,
                None => {
                    keys.push(key);
                    parts.push(CarPart { vertices: vec![], indices: vec![], texture: tex.as_deref().and_then(&mut load), color, wheel, wheel_index: wheel_index.unwrap_or(0) });
                    parts.len() - 1
                }
            };
            let pos = scene.floats(m, s, "vertex")?;
            let normal = scene.floats(m, s, "normal").unwrap_or_default();
            let uv = scene.floats(m, s, "uv").unwrap_or_default();
            let vcolor = scene.floats(m, s, "color").unwrap_or_default();
            let part = &mut parts[at];
            let base = part.vertices.len() as u32;
            let (rs, hs) = match wheel_index {
                Some(w) => {
                    let (radial, height) = tyre_size(&pos);
                    (spec.radius / radial, wheels[w].width / height)
                }
                None => (1.0, 1.0),
            };
            for i in 0..pos.len() / 3 {
                let n = if normal.len() >= pos.len() { [normal[i * 3], normal[i * 3 + 1], normal[i * 3 + 2]] } else { [0.0, 1.0, 0.0] };
                let (sx, sy, sz) = if wheel { (rs, hs, rs) } else { (1.0, 1.0, 1.0) };
                let p = rotate(&node.transform, [pos[i * 3] * sx, pos[i * 3 + 1] * sy, pos[i * 3 + 2] * sz]);
                let o: &[f64] = if wheel { &[0.0; 3] } else { &node.transform[9..12] };
                let w = rotate(&node.transform, n);
                let len = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt().max(1e-6);
                let rgb = if vcolor.len() >= (i + 1) * 4 { [vcolor[i * 4], vcolor[i * 4 + 1], vcolor[i * 4 + 2]] } else { [1.0; 3] };
                part.vertices.push(Vertex {
                    pos: [p[0] + o[0] as f32, p[1] + o[1] as f32, p[2] + o[2] as f32],
                    u: uv.get(i * 2).copied().unwrap_or(0.0),
                    normal: [w[0] / len, w[1] / len, w[2] / len],
                    v: uv.get(i * 2 + 1).copied().unwrap_or(0.0),
                    color: [rgb[0], rgb[1], rgb[2], if wheel { n[1] } else { 1.0 }],
                });
            }
            part.indices.extend(scene.indices(m, s)?.iter().map(|&i| base + i as u32));
        }
    }
    Ok(CarSource { parts, wheels, rig: None })
}

const CELL: usize = 256;

fn base_rgba(t: &Texture) -> Vec<u8> {
    let (w, h) = (t.width.max(0) as usize, t.height.max(0) as usize);
    let rgb = t.pixels.len() < w * h * 4;
    if rgb {
        t.pixels.chunks_exact(3).take(w * h).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
    } else {
        t.pixels[..w * h * 4].to_vec()
    }
}

pub fn stock_model(car: &CarSource) -> (Texture, Vec<crate::props::PropVertex>) {
    let usable = |t: &Texture| t.width > 0 && t.height > 0 && t.pixels.len() >= (t.width * t.height * 3) as usize;
    let mut bodies: Vec<&Texture> = Vec::new();
    for t in car.parts.iter().filter(|p| !p.wheel).filter_map(|p| p.texture.as_ref()).filter(|t| usable(t)) {
        if !bodies.iter().any(|b| b.source == t.source) {
            bodies.push(t);
        }
    }
    let wheel_tex = car.parts.iter().filter(|p| p.wheel).find_map(|p| p.texture.as_ref()).filter(|t| usable(t));
    let w = bodies.first().map_or(CELL * 2, |t| t.width as usize).max(CELL * 2);
    let h = bodies.first().map_or(CELL, |t| t.height as usize);
    let total = h * bodies.len().max(1) + CELL;
    let mut px = vec![255u8; w * total * 4];
    for (n, t) in bodies.iter().enumerate() {
        let src = base_rgba(t);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x * t.width as usize / w, y * t.height as usize / h);
                let at = ((n * h + y) * w + x) * 4;
                px[at..at + 4].copy_from_slice(&src[(sy * t.width as usize + sx) * 4..][..4]);
            }
        }
    }
    if let Some(t) = wheel_tex {
        let src = base_rgba(t);
        for y in 0..CELL {
            for x in 0..CELL {
                let (sx, sy) = (x * t.width as usize / CELL, y * t.height as usize / CELL);
                let at = ((h * bodies.len().max(1) + y) * w + x) * 4;
                px[at..at + 4].copy_from_slice(&src[(sy * t.width as usize + sx) * 4..][..4]);
            }
        }
    }
    let (wf, hf, base) = (w as f32, total as f32, (h * bodies.len().max(1)) as f32);
    let white = [(CELL as f32 * 1.5) / wf, (base + CELL as f32 * 0.5) / hf];
    let mut out = Vec::new();
    for p in &car.parts {
        let hub = car.wheels.get(p.wheel_index).filter(|_| p.wheel).map_or(Mat4::IDENTITY, |m| wheel_matrix(&WheelPose { hub: m.hub, steer: 0.0, spin: 0.0, lean: 0.0 }));
        let slot = p.texture.as_ref().and_then(|t| bodies.iter().position(|b| b.source == t.source));
        for &i in &p.indices {
            let v = &p.vertices[i as usize];
            let pos = hub.transform_point3(Vec3::from(v.pos)).to_array();
            let n = Vec3::from(v.normal);
            let (uv, color) = if p.wheel {
                if v.color[3].abs() > 0.8 {
                    let (cu, cv) = (((v.u - 0.5) * 2.0).rem_euclid(1.0).clamp(0.02, 0.98), (v.v * 2.0).rem_euclid(1.0).clamp(0.02, 0.98));
                    ([cu * CELL as f32 / wf, (base + cv * CELL as f32) / hf], [1.0, 1.0, 1.0, 1.0])
                } else {
                    (white, [p.color[0], p.color[1], p.color[2], 1.0])
                }
            } else if let Some(n) = slot {
                let wrap = |t: f32| if (0.0..=1.0).contains(&t) { t } else { t.rem_euclid(1.0) };
                ([wrap(v.u), (n as f32 + wrap(v.v)) * h as f32 / hf], [p.color[0] * v.color[0], p.color[1] * v.color[1], p.color[2] * v.color[2], 1.0])
            } else {
                (white, [p.color[0] * v.color[0], p.color[1] * v.color[1], p.color[2] * v.color[2], 1.0])
            };
            out.push(crate::props::PropVertex { pos, uv, color, extra: hub.transform_vector3(n).to_array() });
        }
    }
    (Texture::rgba8("stock car", w as i64, total as i64, px), out)
}

fn tyre_size(pos: &[f32]) -> (f32, f32) {
    let radial = pos.chunks_exact(3).map(|v| v[0].hypot(v[2])).fold(0.0f32, f32::max).max(1e-6);
    let (lo, hi) = pos.chunks_exact(3).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v[1]), a.1.max(v[1])));
    (radial, (hi - lo).max(1e-6))
}

#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub dir: [f32; 3],
    pub sun: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub amount: f32,
    pub world: [f32; 3],
}

impl Default for Light {
    fn default() -> Light {
        static LIGHT: std::sync::OnceLock<Light> = std::sync::OnceLock::new();
        *LIGHT.get_or_init(|| Light::from_config(&config::Config::defaults()))
    }
}

impl Light {
    pub fn from_config(c: &config::Config) -> Light {
        let triple = |name: &str| {
            let list = c.get(name).and_then(|v| v.as_list()).unwrap_or(&[]);
            [0, 1, 2].map(|i| list.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32)
        };
        Light { dir: triple("sun_direction"), sun: triple("sun_color"), sky: triple("sky_color"), ground: triple("ground_color"), amount: c.f64("car_light_amount") as f32, world: [1.0; 3] }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LampLook {
    pub head_color: [f32; 3],
    pub tail_color: [f32; 3],
    pub size: f32,
    pub core_radius: f32,
    pub halo: f32,
    pub streak: f32,
    pub depth_bias: f32,
    pub glow_strength: f32,
    pub glow_range: f32,
    pub glare: crate::glare::GlareLook,
}

impl Default for LampLook {
    fn default() -> LampLook {
        static LOOK: std::sync::OnceLock<LampLook> = std::sync::OnceLock::new();
        *LOOK.get_or_init(|| LampLook::from_config(&config::Config::defaults()))
    }
}

impl LampLook {
    pub fn from_config(c: &config::Config) -> LampLook {
        let rgb = |name: &str| {
            let list = c.get(name).and_then(|v| v.as_list()).unwrap_or(&[]);
            [0, 1, 2].map(|i| list.get(i).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32)
        };
        LampLook {
            head_color: rgb("lamp_head_color"),
            tail_color: rgb("lamp_tail_color"),
            size: c.f64("lamp_size_m") as f32,
            core_radius: c.f64("lamp_core_radius") as f32,
            halo: c.f64("lamp_halo") as f32,
            streak: c.f64("lamp_streak") as f32,
            depth_bias: c.f64("lamp_depth_bias_m") as f32,
            glow_strength: c.f64("lamp_brake_glow_strength") as f32,
            glow_range: c.f64("lamp_brake_glow_range_m") as f32,
            glare: crate::glare::GlareLook::from_config(c),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Lamps {
    pub head: Vec<[f32; 4]>,
    pub tail: Vec<[f32; 4]>,
    pub head_level: f32,
    pub tail_level: f32,
    pub brake: f32,
    pub look: LampLook,
}

const MAX_LAMPS: usize = 16;

impl Lamps {
    fn instances(&self) -> Vec<[[f32; 4]; 3]> {
        let l = &self.look;
        let one = |kind: &[[f32; 4]], color: [f32; 3], facing: f32, level: f32| -> Vec<[[f32; 4]; 3]> {
            kind.iter().filter(|p| level * p[3] > 0.0).map(|p| [[p[0], p[1], p[2], l.size], [color[0], color[1], color[2], facing], [level * p[3], 0.0, 0.0, 0.0]]).collect()
        };
        let mut out = one(&self.head, l.head_color, -1.0, self.head_level);
        out.extend(one(&self.tail, l.tail_color, 1.0, self.tail_level));
        out.truncate(MAX_LAMPS);
        out
    }

    fn brake_glow(&self, pose: &[f32; 12], world_light: [f32; 3]) -> [[f32; 4]; 3] {
        let lit: Vec<&[f32; 4]> = self.tail.iter().filter(|p| p[3] > 0.0).collect();
        let (Some(left), Some(right)) = (lit.iter().min_by(|a, b| a[0].total_cmp(&b[0])), lit.iter().max_by(|a, b| a[0].total_cmp(&b[0]))) else { return Default::default() };
        let strength = self.look.glow_strength * self.brake.clamp(0.0, 1.0) * lit.iter().map(|p| p[3]).sum::<f32>() / self.tail.len() as f32;
        if strength <= 0.0 {
            return Default::default();
        }
        let model = pose_matrix(pose);
        let [a, b] = [left, right].map(|p| model.transform_point3(Vec3::new(p[0], p[1], p[2])));
        let color = [0, 1, 2].map(|i| self.look.tail_color[i] * strength * (1.0 - world_light[i]).max(0.0));
        [pad(((a + b) * 0.5).to_array(), self.look.glow_range), pad(((b - a) * 0.5).to_array(), 0.0), pad(color, 0.0)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    pub apex: [f32; 3],
    pub dir: [f32; 3],
    pub right: [f32; 3],
    pub separation: f32,
    pub color: [f32; 3],
    pub range: f32,
    pub cos_inner: f32,
    pub cos_outer: f32,
    pub amount: f32,
    pub sides: [f32; 2],
}

impl Cone {
    pub fn new(c: &config::Config, pose: &[f32; 12], car_width: f32, amount: f32) -> Option<Cone> {
        if amount <= 0.0 {
            return None;
        }
        let vec3 = |name: &str| {
            let list = c.get(name).and_then(|v| v.as_list()).unwrap_or(&[]);
            [0, 1, 2].map(|i| list.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32)
        };
        let (x, y, z) = (Vec3::new(pose[0], pose[1], pose[2]), Vec3::new(pose[3], pose[4], pose[5]), Vec3::new(pose[6], pose[7], pose[8]));
        let forward = -z.normalize();
        let off = vec3("headlight_offset_m");
        let apex = Vec3::new(pose[9], pose[10], pose[11]) + x * off[0] + y * off[1] + forward * off[2];
        let right = x.normalize();
        let dir = glam::Quat::from_axis_angle(right, -c.f64("headlight_pitch_deg").to_radians() as f32) * forward;
        let inner = c.f64("headlight_inner_deg");
        let outer = c.f64("headlight_outer_deg").max(inner + 0.5);
        Some(Cone {
            apex: apex.to_array(),
            dir: dir.to_array(),
            right: right.to_array(),
            separation: car_width.max(0.0) * c.f64("headlight_separation_frac") as f32,
            color: vec3("headlight_color"),
            range: (c.f64("headlight_range_m") as f32).max(0.001),
            cos_inner: inner.to_radians().cos() as f32,
            cos_outer: outer.to_radians().cos() as f32,
            amount,
            sides: [1.0; 2],
        })
    }
}

const SHADOW_CELLS: [usize; 2] = [8, 16];
const SHADOW_POINTS: usize = (SHADOW_CELLS[0] + 1) * (SHADOW_CELLS[1] + 1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub origin: [f32; 3],
    pub x_axis: [f32; 3],
    pub z_axis: [f32; 3],
    pub heights: [f32; SHADOW_POINTS],
    pub footprint: [f32; 2],
    pub soft: f32,
    pub alpha: f32,
}

const SHADOW_LIFT_M: f32 = 0.04;

impl Shadow {
    pub fn drape(pose: &[f32; 12], footprint: [f32; 2], soft: f32, alpha: f32, fade_height: f32, height_at: impl Fn(f32, f32) -> f32) -> Option<Shadow> {
        let car = Vec3::new(pose[9], pose[10], pose[11]);
        let fade = 1.0 - (car.y - height_at(car.x, car.z)).abs() / fade_height;
        if footprint[0] <= 0.0 || footprint[1] <= 0.0 || fade.is_nan() || fade <= 0.0 {
            return None;
        }
        let back = Vec3::new(pose[6], 0.0, pose[8]);
        let z = if back.length_squared() < 1e-6 { Vec3::Z } else { back.normalize() };
        let x = Vec3::Y.cross(z);
        let (x_axis, z_axis) = (x * (footprint[0] + 2.0 * soft), z * (footprint[1] + 2.0 * soft));
        let [nx, nz] = SHADOW_CELLS;
        let heights = std::array::from_fn(|i| {
            let (u, v) = ((i % (nx + 1)) as f32 / nx as f32 - 0.5, (i / (nx + 1)) as f32 / nz as f32 - 0.5);
            let p = car + x_axis * u + z_axis * v;
            height_at(p.x, p.z) + SHADOW_LIFT_M
        });
        Some(Shadow { origin: car.to_array(), x_axis: x_axis.to_array(), z_axis: z_axis.to_array(), heights, footprint, soft, alpha: alpha * fade })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_dir: [f32; 4],
    sun: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
    world_light: [f32; 4],
    headlights: crate::material::LightRows,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PartUniform {
    color: [f32; 4],
    flags: [f32; 4],
    local: [[f32; 4]; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelPose {
    pub hub: [f32; 3],
    pub steer: f32,
    pub lean: f32,
    pub spin: f32,
}

pub fn wheel_matrix(p: &WheelPose) -> Mat4 {
    Mat4::from_translation(Vec3::from(p.hub)) * Mat4::from_rotation_y(p.steer) * Mat4::from_rotation_z(p.lean) * Mat4::from_rotation_x(p.spin)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FlareUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    eye: [f32; 4],
    look: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowUniform {
    view_proj: [[f32; 4]; 4],
    origin: [f32; 4],
    x_axis: [f32; 4],
    z_axis: [f32; 4],
    shape: [f32; 4],
    heights: [[f32; 4]; SHADOW_POINTS.div_ceil(4)],
}

fn pad(c: [f32; 3], w: f32) -> [f32; 4] {
    [c[0], c[1], c[2], w]
}

pub fn pose_matrix(pose: &[f32; 12]) -> Mat4 {
    let col = |i: usize, w: f32| Vec4::new(pose[i], pose[i + 1], pose[i + 2], w);
    Mat4::from_cols(col(0, 0.0), col(3, 0.0), col(6, 0.0), col(9, 1.0))
}

struct Drawn {
    first_index: u32,
    index_count: u32,
    bind_group: wgpu::BindGroup,
    color: [f32; 4],
    wheel: Option<usize>,
    rig: bool,
}

struct Rigged {
    pose: Arc<PoseRig>,
    moved: Vec<Vec3>,
    shown: RefCell<Shown>,
}

#[derive(Default)]
struct Shown {
    wheels: Vec<WheelPose>,
    settled: Vec<WheelPose>,
    pieces: Vec<RigPiece>,
}

pub struct CarPipes {
    frame_bgl: wgpu::BindGroupLayout,
    part_bgl: wgpu::BindGroupLayout,
    shadow_bgl: wgpu::BindGroupLayout,
    flare_bgl: wgpu::BindGroupLayout,
    solid: [wgpu::RenderPipeline; 1],
    ghost: [wgpu::RenderPipeline; 2],
    shadow: wgpu::RenderPipeline,
    flare: wgpu::RenderPipeline,
}

pub struct Car {
    pub pose: [f32; 12],
    pub light: Light,
    pub shadow: Option<Shadow>,
    pub visible: bool,
    pub body_hidden: bool,
    pub wheels_hidden: bool,
    pub wheels: Vec<WheelPose>,
    pub lamps: Lamps,
    pub width: f32,
    pub cone: Option<Cone>,
    ghost: Option<f32>,
    pub min_y: f32,
    space_above_wheels: Option<[Vec3; 2]>,
    alpha: f32,
    pub label: Option<&'static str>,
    pipes: Arc<CarPipes>,
    flare_bg: wgpu::BindGroup,
    flare_instances: wgpu::Buffer,
    flare_count: Cell<u32>,
    uniforms: wgpu::Buffer,
    slots: Slots,
    frame_bg: wgpu::BindGroup,
    shadow_bg: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<Drawn>,
    bodies: Vec<(usize, Body)>,
    dented: bool,
    rigged: Option<Rigged>,
    _textures: Vec<wgpu::Texture>,
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

#[derive(Clone, Copy)]
struct Slots {
    shadow: usize,
    flare: usize,
    parts: usize,
    part: usize,
}

impl Slots {
    fn new(align: usize) -> Slots {
        use std::mem::size_of;
        let shadow = size_of::<FrameUniform>().next_multiple_of(align);
        let flare = shadow + size_of::<ShadowUniform>().next_multiple_of(align);
        let parts = flare + size_of::<FlareUniform>().next_multiple_of(align);
        Slots { shadow, flare, parts, part: size_of::<PartUniform>().next_multiple_of(align) }
    }

    fn part(&self, i: usize) -> usize {
        self.parts + i * self.part
    }

    fn pieces(&self, parts: usize) -> usize {
        self.part(parts)
    }
}

fn put<T: Pod>(bytes: &mut [u8], at: usize, value: &T) {
    let value = bytemuck::bytes_of(value);
    bytes[at..at + value.len()].copy_from_slice(value);
}

impl CarPipes {
    pub fn new(device: &wgpu::Device) -> Arc<CarPipes> {
        let vs_fs = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("car frame"), entries: &[uniform_entry(0, vs_fs)] });
        let part_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("car part"),
            entries: &[
                uniform_entry(0, vs_fs),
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
                uniform_entry(3, wgpu::ShaderStages::VERTEX),
            ],
        });
        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("car shadow"), entries: &[uniform_entry(0, vs_fs)] });
        let module = |label: &str, src: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let lit = module("car", concat!(include_str!("../shaders/headlight.wgsl"), include_str!("../shaders/ps1_models_lit.wgsl")));
        let shade = module("car shadow", include_str!("../shaders/car_shadow.wgsl"));
        let attrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
        ];
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("car"), bind_group_layouts: groups, push_constant_ranges: &[] })
        };
        let depth = |write| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: write,
                depth_compare: wgpu::CompareFunction::Greater,
                stencil: Default::default(),
                bias: if write { Default::default() } else { wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 } },
            })
        };
        let body_pipeline = |depth_stencil, blend, write_mask| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car"),
            layout: Some(&layout(&[&frame_bgl, &part_bgl])),
            vertex: wgpu::VertexState {
                module: &lit,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &lit,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask })],
            }),
            multiview: None,
            cache: None,
        });
        let nearest = depth(false).map(|d| wgpu::DepthStencilState { depth_compare: wgpu::CompareFunction::GreaterEqual, bias: Default::default(), ..d });
        let see_through = Some(wgpu::BlendState::ALPHA_BLENDING);
        let solid = [body_pipeline(depth(true), None, wgpu::ColorWrites::ALL)];
        let ghost = [body_pipeline(depth(true), see_through, wgpu::ColorWrites::empty()), body_pipeline(nearest, see_through, wgpu::ColorWrites::ALL)];
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car shadow"),
            layout: Some(&layout(&[&shadow_bgl])),
            vertex: wgpu::VertexState { module: &shade, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(false),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shade,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let lamp_module = module("car lamps", include_str!("../shaders/car_lamps.wgsl"));
        let flare_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("car flare"), entries: &[uniform_entry(0, vs_fs)] });
        let flare_attrs = [
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
        ];
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let flare = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("car flare"),
            layout: Some(&layout(&[&flare_bgl])),
            vertex: wgpu::VertexState {
                module: &lamp_module,
                entry_point: Some("flare_vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Instance, attributes: &flare_attrs }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth(false),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &lamp_module,
                entry_point: Some("flare_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: Some(additive), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        Arc::new(CarPipes { frame_bgl, part_bgl, shadow_bgl, flare_bgl, solid, ghost, shadow, flare })
    }
}

impl Car {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Arc<CarPipes>, source: &CarSource) -> Result<Car, String> {
        Car::build(device, queue, pipes, source, None, 1.0, false)
    }

    pub fn players(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Arc<CarPipes>, source: &CarSource, bends: bool) -> Result<Car, String> {
        Car::build(device, queue, pipes, source, None, PLAYERS_CAR_ALPHA, bends)
    }

    pub fn ghost(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Arc<CarPipes>, source: &CarSource, alpha: f32, bends: bool) -> Result<Car, String> {
        Car::build(device, queue, pipes, source, Some(alpha), alpha, bends)
    }

    fn build(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Arc<CarPipes>, source: &CarSource, ghost: Option<f32>, alpha: f32, bends: bool) -> Result<Car, String> {
        if source.rig.iter().flat_map(|r| &r.vertices).any(|v| v.v >= MAX_RIG_PIECES as f32) {
            return Err(format!("a car's suspension has more than {MAX_RIG_PIECES} pieces"));
        }
        let slots = Slots::new(device.limits().min_uniform_buffer_offset_alignment as usize);
        let part_count = source.parts.len() + source.rig.is_some() as usize;
        let pieces_size = MAX_RIG_PIECES * std::mem::size_of::<RigPiece>();
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("car uniforms"),
            size: (slots.pieces(part_count) + pieces_size) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bound = |binding: u32, at: usize, size: usize| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uniforms, offset: at as u64, size: wgpu::BufferSize::new(size as u64) }) };
        let uniform = |at: usize, size: usize| bound(0, at, size);
        let group = |label, layout, entry| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &[entry] });
        let frame_bg = group("car frame", &pipes.frame_bgl, uniform(0, std::mem::size_of::<FrameUniform>()));
        let shadow_bg = group("car shadow", &pipes.shadow_bgl, uniform(slots.shadow, std::mem::size_of::<ShadowUniform>()));
        let flare_bg = group("car flare", &pipes.flare_bgl, uniform(slots.flare, std::mem::size_of::<FlareUniform>()));

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = upload_rgba8(device, queue, &Texture::rgba8("white", 1, 1, vec![255; 4]))?;
        let mut textures = vec![white];
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut parts = Vec::new();
        let mut bodies = Vec::new();
        let rig_part = source.rig.as_ref().map(|r| CarPart { vertices: r.vertices.clone(), indices: r.indices.clone(), texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 });
        for (n, p) in source.parts.iter().chain(&rig_part).enumerate() {
            let rig = n == source.parts.len();
            let slot = match &p.texture {
                Some(t) => {
                    textures.push(upload_rgba8(device, queue, t)?);
                    textures.len() - 1
                }
                None => 0,
            };
            let view = textures[slot].create_view(&Default::default());
            let wheel = p.wheel.then_some(p.wheel_index);
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("car part"),
                layout: &pipes.part_bgl,
                entries: &[
                    uniform(slots.part(n), std::mem::size_of::<PartUniform>()),
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                    bound(3, slots.pieces(part_count), pieces_size),
                ],
            });
            let base = vertices.len() as u32;
            let first_index = indices.len() as u32;
            if bends && !p.wheel && !rig {
                let body = split(p.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|k| p.vertices[t[k] as usize])));
                indices.extend(base..base + body.len() as u32);
                vertices.extend_from_slice(&body);
                bodies.push((base as usize, Body::new(body)));
            } else {
                vertices.extend_from_slice(&p.vertices);
                indices.extend(p.indices.iter().map(|i| base + i));
            }
            parts.push(Drawn { first_index, index_count: indices.len() as u32 - first_index, bind_group, color: p.color, wheel, rig });
        }
        let buffer = |label: &str, usage, bytes: &[u8]| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, bytes);
            b
        };
        let vertex_buffer = buffer("car vertices", wgpu::BufferUsages::VERTEX, cast_slice(&vertices));
        let index_buffer = buffer("car indices", wgpu::BufferUsages::INDEX, cast_slice(&indices));

        let flare_instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("car flares"),
            size: (MAX_LAMPS * std::mem::size_of::<[[f32; 4]; 3]>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Car {
            ghost,
            min_y: source.lowest(),
            space_above_wheels: source.space_above_wheels(),
            alpha,
            label: None,
            wheels_hidden: false,
            lamps: Lamps::default(),
            width: 0.0,
            cone: None,
            pipes: pipes.clone(),
            flare_bg,
            flare_instances,
            flare_count: Cell::new(0),
            pose: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            light: Light::default(),
            shadow: None,
            visible: true,
            body_hidden: false,
            uniforms,
            slots,
            frame_bg,
            shadow_bg,
            vertices: vertex_buffer,
            indices: index_buffer,
            parts,
            wheels: source.wheels.iter().map(|m| WheelPose { hub: m.hub, steer: 0.0, spin: 0.0, lean: 0.0 }).collect(),
            bodies,
            dented: false,
            rigged: source.rig.as_ref().map(|r| Rigged { pose: r.pose.clone(), moved: vec![Vec3::ZERO; source.wheels.len()], shown: Default::default() }),
            _textures: textures,
        })
    }

    pub fn body_box(&self) -> Option<BodyBox> {
        self.space_above_wheels.map(|bounds| BodyBox::new(&self.pose, bounds))
    }

    pub fn set_dents(&mut self, queue: &wgpu::Queue, wheels: &[(WheelMount, Vec3)], push: Option<&dyn Fn(Vec3) -> Vec3>) {
        if push.is_none() && !self.dented {
            return;
        }
        self.dented = push.is_some();
        if let Some(rig) = &mut self.rigged {
            for (i, moved) in rig.moved.iter_mut().enumerate() {
                *moved = push.and(wheels.get(i)).map_or(Vec3::ZERO, |w| w.1);
            }
            rig.shown.take();
        }
        for (first_vertex, body) in &self.bodies {
            let at = (first_vertex * std::mem::size_of::<Vertex>()) as u64;
            match push {
                Some(push) => queue.write_buffer(&self.vertices, at, cast_slice(&body.dent(wheels, push))),
                None => queue.write_buffer(&self.vertices, at, cast_slice(body.rest())),
            }
        }
    }

    pub fn upload(&self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], eye: [f32; 3], headlights: &crate::material::LightRows) {
        let l = &self.light;
        let mut headlights = *headlights;
        if self.cone.is_some() {
            headlights[0][3] = 0.0;
        }
        let u = FrameUniform {
            view_proj: *view_proj,
            model: pose_matrix(&self.pose).to_cols_array_2d(),
            light_dir: pad(l.dir, l.amount),
            sun: pad(l.sun, 0.0),
            sky: pad(l.sky, 0.0),
            ground: pad(l.ground, 0.0),
            world_light: pad(l.world, 0.0),
            headlights,
        };
        let posed = self.pose_rig();
        let (wheels, pieces) = posed.as_ref().map_or((&self.wheels[..], &[][..]), |p| (&p.settled, &p.pieces));
        let pieces: &[u8] = cast_slice(pieces);
        let pieces_at = self.slots.pieces(self.parts.len());
        let mut bytes = vec![0; pieces_at + pieces.len()];
        bytes[pieces_at..].copy_from_slice(pieces);
        put(&mut bytes, 0, &u);
        for (i, d) in self.parts.iter().enumerate() {
            let local = d.wheel.and_then(|w| wheels.get(w)).map_or(Mat4::IDENTITY, wheel_matrix);
            put(&mut bytes, self.slots.part(i), &PartUniform { color: d.color, flags: [d.wheel.is_some() as u32 as f32, self.alpha, d.rig as u32 as f32, 0.0], local: local.to_cols_array_2d() });
        }
        if let Some(s) = &self.shadow {
            let u = ShadowUniform {
                view_proj: *view_proj,
                origin: pad(s.origin, 0.0),
                x_axis: pad(s.x_axis, 0.0),
                z_axis: pad(s.z_axis, 0.0),
                shape: [s.footprint[0], s.footprint[1], s.soft, s.alpha],
                heights: std::array::from_fn(|i| std::array::from_fn(|k| s.heights.get(i * 4 + k).copied().unwrap_or(0.0))),
            };
            put(&mut bytes, self.slots.shadow, &u);
        }
        let flares = self.lamps.instances();
        self.flare_count.set(flares.len() as u32);
        if !flares.is_empty() {
            let look = &self.lamps.look;
            let u = FlareUniform {
                view_proj: *view_proj,
                model: pose_matrix(&self.pose).to_cols_array_2d(),
                eye: pad(eye, 0.0),
                look: [look.core_radius, look.halo, look.streak, look.depth_bias],
            };
            put(&mut bytes, self.slots.flare, &u);
            queue.write_buffer(&self.flare_instances, 0, cast_slice(&flares));
        }
        queue.write_buffer(&self.uniforms, 0, &bytes);
    }

    fn pose_rig(&self) -> Option<Ref<'_, Shown>> {
        let rig = self.rigged.as_ref()?;
        if rig.shown.borrow().wheels != self.wheels {
            let mut settled = self.wheels.clone();
            let pieces = (rig.pose)(&mut settled, &rig.moved);
            *rig.shown.borrow_mut() = Shown { wheels: self.wheels.clone(), settled, pieces };
        }
        Some(rig.shown.borrow())
    }

    pub fn headlights(&self, flash: [[f32; 4]; 2]) -> crate::material::LightRows {
        let [apex, dir, right, color, extra] = self.cone.filter(|_| self.visible).map_or_else(Default::default, |c| [pad(c.apex, c.amount), pad(c.dir, c.range), pad(c.right, c.separation), pad(c.color, c.cos_inner), [c.cos_outer, c.sides[0], c.sides[1], 0.0]]);
        let brake = if self.visible { self.lamps.brake_glow(&self.pose, self.light.world) } else { Default::default() };
        [apex, dir, right, color, extra, flash[0], flash[1], brake[0], brake[1], brake[2]]
    }

    pub fn stats(&self, rows: &mut Vec<crate::stats::Row>) {
        use crate::stats::add;
        for p in self.parts.iter().filter(|p| self.shows(p)) {
            let name = self.label.unwrap_or(match (self.ghost.is_some(), p.wheel.is_some(), p.rig) {
                (true, ..) => "ghost car",
                (_, _, true) => "car suspension",
                (_, true, _) => "car wheels",
                _ => "car body",
            });
            let passes = self.body_pipes().len() as u32;
            add(rows, name, (0, 0), 1, p.index_count as u64 / 3 * passes as u64, passes);
        }
        if self.shadow.is_some() {
            add(rows, "car shadow", (0, 0), 1, (SHADOW_CELLS[0] * SHADOW_CELLS[1] * 2) as u64, 1);
        }
        let flares = self.flare_count.get() as u64;
        add(rows, "lamp flares", (0, 0), flares, flares * 2, (flares > 0) as u32);
    }

    fn body_pipes(&self) -> &[wgpu::RenderPipeline] {
        if self.ghost.is_some() { &self.pipes.ghost } else { &self.pipes.solid }
    }

    fn shows(&self, p: &Drawn) -> bool {
        if p.wheel.is_some() { !self.wheels_hidden } else { !self.body_hidden }
    }

    pub fn warm(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(p) = self.parts.first() {
            pass.set_bind_group(0, &self.frame_bg, &[]);
            pass.set_bind_group(1, &p.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for pipeline in self.pipes.solid.iter().chain(&self.pipes.ghost) {
                pass.set_pipeline(pipeline);
                pass.draw_indexed(p.first_index..p.first_index + p.index_count.min(3), 0, 0..1);
            }
        }
        pass.set_pipeline(&self.pipes.shadow);
        pass.set_bind_group(0, &self.shadow_bg, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.pipes.flare);
        pass.set_bind_group(0, &self.flare_bg, &[]);
        pass.set_vertex_buffer(0, self.flare_instances.slice(..));
        pass.draw(0..3, 0..1);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if !self.visible {
            return;
        }
        for pipeline in self.body_pipes() {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.frame_bg, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for p in self.parts.iter().filter(|p| self.shows(p)) {
                pass.set_bind_group(1, &p.bind_group, &[]);
                pass.draw_indexed(p.first_index..p.first_index + p.index_count, 0, 0..1);
            }
        }
        if self.shadow.is_some() {
            pass.set_pipeline(&self.pipes.shadow);
            pass.set_bind_group(0, &self.shadow_bg, &[]);
            pass.draw(0..(SHADOW_CELLS[0] * SHADOW_CELLS[1] * 6) as u32, 0..1);
        }
    }

    pub fn draw_flares(&self, pass: &mut wgpu::RenderPass<'_>) {
        let flares = self.flare_count.get();
        if self.visible && flares > 0 {
            pass.set_pipeline(&self.pipes.flare);
            pass.set_bind_group(0, &self.flare_bg, &[]);
            pass.set_vertex_buffer(0, self.flare_instances.slice(..));
            pass.draw(0..6, 0..flares);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0];

    #[test]
    fn a_wheel_moves_freely_low_in_its_arch_then_slows_and_never_passes_the_top() {
        let mount = WheelMount { hub: [0.7, -0.2, 1.2], radius: 0.3, width: 0.2, front: false, room: 0.12 };
        let rise = |up: f32| mount.held_in_arch(-0.2 + up, 0.0) + 0.2;
        for up in [-0.2, 0.0, 0.05] {
            assert!((rise(up) - up).abs() < 1e-6, "{up}");
        }
        let steps: Vec<f32> = (0..60).map(|i| rise(i as f32 * 0.005)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.00501));
        assert!(steps[59] < 0.12001 && steps[59] > 0.11, "{}", steps[59]);
        assert!((mount.held_in_arch(0.3, 0.05) - mount.held_in_arch(0.25, 0.0) - 0.05).abs() < 1e-6, "a crushed corner takes its arch along");
        assert_eq!(WheelMount { room: 0.0, ..mount }.held_in_arch(0.3, 0.0), -0.2);
        assert_eq!(WheelMount { room: f32::INFINITY, ..mount }.held_in_arch(0.3, 0.0), 0.3);
    }

    #[test]
    fn a_cars_uniforms_share_one_buffer_without_touching_each_other() {
        use std::mem::size_of;
        for align in [64, 256] {
            let s = Slots::new(align);
            let ends = [size_of::<FrameUniform>(), s.shadow + size_of::<ShadowUniform>(), s.flare + size_of::<FlareUniform>(), s.part(0) + size_of::<PartUniform>(), s.part(1) + size_of::<PartUniform>()];
            let starts = [s.shadow, s.flare, s.part(0), s.part(1), s.pieces(2)];
            assert!(starts.iter().zip(ends).all(|(start, end)| start % align == 0 && *start >= end), "{starts:?} {ends:?}");
        }
    }

    #[test]
    fn stock_model_samples_the_atlas_and_keeps_normals() {
        let tex = Texture::rgba8("body", 4, 4, vec![200; 64]);
        let v = |x: f32, u: f32| Vertex { pos: [x, 0.0, 0.0], u, normal: [0.0, 1.0, 0.0], v: 0.5, color: [1.0; 4] };
        let part = CarPart { vertices: vec![v(0.0, 0.0), v(1.0, 1.0), v(2.0, 0.5)], indices: vec![0, 1, 2], texture: Some(tex), color: [0.5, 0.5, 0.5, 1.0], wheel: false, wheel_index: 0 };
        let (atlas, tris) = stock_model(&CarSource { parts: vec![part], ..Default::default() });
        assert_eq!(tris.len(), 3);
        assert_eq!(atlas.pixels.len() as i64, atlas.width * atlas.height * 4);
        assert!(tris.iter().all(|t| t.uv.iter().all(|c| (0.0..=1.0).contains(c)) && t.extra == [0.0, 1.0, 0.0] && t.color[0] == 0.5));
    }

    #[test]
    fn the_lowest_point_of_a_car_is_the_bottom_of_its_hung_tyres() {
        let part = |y: f32, wheel: bool| CarPart { vertices: vec![Vertex { pos: [0.0, y, 0.0], ..Default::default() }], indices: vec![], texture: None, color: [1.0; 4], wheel, wheel_index: 0 };
        let mount = WheelMount { hub: [0.7, -0.25, -1.2], radius: 0.3, width: 0.2, front: true, room: f32::INFINITY };
        let car = CarSource { parts: vec![part(-0.4, false), part(-0.3, true)], wheels: vec![mount], rig: None };
        assert!((car.lowest() + 0.55).abs() < 1e-6, "{}", car.lowest());
        assert_eq!(CarSource::default().lowest(), 0.0);
    }

    #[test]
    fn dust_is_kept_out_of_the_body_from_the_wheel_tops_up() {
        let part = |ys: [f32; 2], wheel: bool| CarPart { vertices: ys.map(|y| Vertex { pos: [y, y, 2.0 * y], ..Default::default() }).to_vec(), indices: vec![], texture: None, color: [1.0; 4], wheel, wheel_index: 0 };
        let mount = WheelMount { hub: [0.7, -0.25, -1.2], radius: 0.5, width: 0.2, front: true, room: f32::INFINITY };
        let car = |top: f32| CarSource { parts: vec![part([-0.5, top], false), part([-9.0, 9.0], true)], wheels: vec![mount], rig: None };
        assert_eq!(car(1.0).space_above_wheels(), Some([Vec3::new(-0.5, 0.25, -1.0), Vec3::new(1.0, 1.0, 2.0)]));
        assert_eq!(car(0.2).space_above_wheels(), None, "a body below its wheel tops has no such space");
        let sideways = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 10.0, 0.0, 0.0];
        let space = BodyBox::new(&sideways, [Vec3::new(-1.0, 0.25, -2.0), Vec3::new(1.0, 1.0, 2.0)]);
        assert!(space.distance(Vec3::new(11.9, 0.5, 0.0)) < 1e-5, "the box turns and moves with the car");
        assert!((space.distance(Vec3::new(13.0, 0.5, 0.0)) - 1.0).abs() < 1e-5);
        assert!((space.distance(Vec3::new(10.0, 0.0, 0.0)) - 0.25).abs() < 1e-5);
    }

    #[test]
    fn shadow_lies_under_the_car_and_fades_with_height() {
        let drape = |ground: f32, width: f32| Shadow::drape(&IDENTITY, [width, 4.0], 0.3, 0.5, 6.0, |_, _| ground);
        let s = drape(0.0, 1.8).unwrap();
        assert!(s.heights.iter().all(|h| (h - SHADOW_LIFT_M).abs() < 1e-6));
        assert!((s.x_axis[0].abs() - 2.4).abs() < 1e-5 && (s.z_axis[2].abs() - 4.6).abs() < 1e-5);
        let higher = drape(-4.0, 1.8).unwrap();
        assert!(higher.alpha > 0.0 && higher.alpha < s.alpha);
        assert!(drape(-6.0, 1.8).is_none());
        assert!(drape(0.0, 0.0).is_none());
    }

    #[test]
    fn a_zero_fade_height_draws_no_shadow_instead_of_a_nan_one() {
        assert!(Shadow::drape(&IDENTITY, [1.8, 4.0], 0.3, 0.5, 0.0, |_, _| 0.0).is_none());
    }

    #[test]
    fn a_car_with_no_length_draws_no_shadow() {
        assert!(Shadow::drape(&IDENTITY, [1.8, 0.0], 0.3, 0.5, 6.0, |_, _| 0.0).is_none());
    }

    #[test]
    fn a_bank_beside_the_car_does_not_lift_the_shadow_off_the_ground_elsewhere() {
        let bank = |x: f32, _z: f32| if x > 0.95 { 2.0 } else { 0.0 };
        let s = Shadow::drape(&IDENTITY, [1.8, 4.0], 0.3, 0.5, 6.0, bank).unwrap();
        let across = SHADOW_CELLS[0] + 1;
        for (i, h) in s.heights.iter().enumerate() {
            let x = s.origin[0] + s.x_axis[0] * ((i % across) as f32 / SHADOW_CELLS[0] as f32 - 0.5);
            assert!((h - SHADOW_LIFT_M - bank(x, 0.0)).abs() < 1e-5);
        }
        assert!(s.heights.iter().any(|h| *h < 1.0) && s.heights.iter().any(|h| *h > 1.0));
    }

    #[test]
    fn shadow_follows_the_car_heading() {
        let yawed = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.0];
        let s = Shadow::drape(&yawed, [2.0, 4.0], 0.0, 1.0, 6.0, |_, _| 0.0).unwrap();
        assert!(s.z_axis[0].abs() > 3.9 && s.z_axis[2].abs() < 1e-5);
    }

    #[test]
    fn only_glowing_lamps_are_drawn_and_tail_lamps_face_backwards() {
        let mut l = Lamps { head: vec![[-0.5, 0.2, -1.7, 1.0], [0.5, 0.2, -1.7, 1.0]], tail: vec![[0.0, 0.2, 1.8, 1.0]], ..Default::default() };
        assert!(l.instances().is_empty());
        l.tail_level = 0.5;
        let on = l.instances();
        assert_eq!((on.len(), on[0][1][3], on[0][2][0]), (1, 1.0, 0.5));
        l.head_level = 1.0;
        let on = l.instances();
        assert_eq!((on.len(), on[0][1][3], on[2][1][3]), (3, -1.0, 1.0));
        l.head[0][3] = 0.0;
        assert_eq!(l.instances().len(), 2);
    }

    #[test]
    fn braking_at_night_glows_red_between_the_working_tail_lamps() {
        let mut look = LampLook::default();
        (look.tail_color, look.glow_strength, look.glow_range) = ([1.0, 0.5, 0.0], 0.5, 3.0);
        let pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0];
        let mut l = Lamps { tail: vec![[-0.5, 0.2, 1.8, 1.0], [0.5, 0.2, 1.8, 1.0]], tail_level: 0.35, look, ..Default::default() };
        assert_eq!(l.brake_glow(&pose, [0.0; 3]), [[0.0; 4]; 3], "running lamps alone cast nothing");
        l.brake = 1.0;
        assert_eq!(l.brake_glow(&pose, [0.0; 3]), [[10.0, 0.2, 1.8, 3.0], [0.5, 0.0, 0.0, 0.0], [0.5, 0.25, 0.0, 0.0]]);
        assert_eq!(l.brake_glow(&pose, [1.0; 3])[2], [0.0; 4], "nothing in full day");
        l.tail[0][3] = 0.0;
        assert_eq!(l.brake_glow(&pose, [0.0; 3]), [[10.5, 0.2, 1.8, 3.0], [0.0; 4], [0.25, 0.125, 0.0, 0.0]], "only the working lamp glows");
        l.tail[1][3] = 0.0;
        assert_eq!(l.brake_glow(&pose, [0.0; 3]), [[0.0; 4]; 3]);
    }

    #[test]
    fn cone_sits_ahead_of_the_car_aimed_down_and_is_off_without_strength() {
        let c = config::Config::defaults();
        assert!(Cone::new(&c, &IDENTITY, 1.8, 0.0).is_none());
        let cone = Cone::new(&c, &IDENTITY, 1.8, 1.0).unwrap();
        assert!(cone.apex[2] < 0.0 && cone.dir[2] < 0.0 && cone.dir[1] < 0.0);
        assert!((Vec3::from(cone.dir).length() - 1.0).abs() < 1e-5);
        assert!(cone.cos_outer < cone.cos_inner && cone.separation > 0.0);
    }

    #[test]
    fn pose_matrix_puts_the_origin_last() {
        let m = pose_matrix(&[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 3.0, 4.0, 5.0]);
        assert_eq!(m.transform_point3(Vec3::ZERO), Vec3::new(3.0, 4.0, 5.0));
        assert_eq!(m.transform_vector3(Vec3::X), Vec3::Z);
    }

    #[test]
    fn rotate_uses_basis_columns() {
        let m = [0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(rotate(&m, [1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn default_light_is_the_authored_car_light() {
        let c = config::Config::defaults();
        let l = Light::default();
        assert_eq!(l.amount, c.f64("car_light_amount") as f32);
        assert_eq!(l.dir[2], c.get("sun_direction").and_then(|v| v.as_list()).unwrap()[2].as_f64().unwrap() as f32);
    }

    #[test]
    fn wheel_matrix_lean_tips_the_top_the_way_lean_says_and_leaves_the_hub_alone() {
        let hub = [0.7, 0.3, -1.2];
        let m = wheel_matrix(&WheelPose { hub, lean: 0.2, steer: 0.3, spin: 1.0 });
        assert!((m.transform_point3(Vec3::ZERO) - Vec3::from(hub)).length() < 1e-6);
        let top = wheel_matrix(&WheelPose { lean: 0.2, ..WheelPose::default() }).transform_point3(Vec3::Y);
        assert!(top.x < -0.15 && top.y > 0.9, "a positive lean tips the top towards -x ({top:?})");
    }

    #[test]
    fn wheel_matrix_steers_about_y_and_spins_about_the_axle() {
        let m = wheel_matrix(&WheelPose { hub: [1.0, 2.0, 3.0], steer: std::f32::consts::FRAC_PI_2, spin: 0.0, lean: 0.0 });
        assert!((m.transform_point3(Vec3::new(1.0, 0.0, 0.0)) - Vec3::new(1.0, 2.0, 2.0)).length() < 1e-5);
        let m = wheel_matrix(&WheelPose { hub: [0.0; 3], steer: 0.0, lean: 0.0, spin: std::f32::consts::FRAC_PI_2 });
        assert!((m.transform_point3(Vec3::X) - Vec3::X).length() < 1e-5);
        assert!((m.transform_point3(Vec3::Y) - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn tyre_size_reads_radius_and_height_of_an_upright_cylinder() {
        let (r, h) = tyre_size(&[0.3, 0.1, 0.0, 0.0, -0.1, 0.3, -0.2, 0.0, 0.0]);
        assert!((r - 0.3).abs() < 1e-6 && (h - 0.2).abs() < 1e-6);
    }
}
